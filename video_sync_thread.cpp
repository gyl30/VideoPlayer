#include <algorithm>
#include <chrono>
#include "log.h"
#include "video_sync_thread.h"

namespace
{
frame_history::entry snapshot(std::shared_ptr<media_frame> frame, double position, double start)
{
    if (frame->raw()->format == AV_PIX_FMT_CUDA)
    {
        // 历史画面不能长期占用硬解帧池，传输只在逐帧操作时由同步线程执行。
        auto copy = std::make_shared<media_frame>();
        if (av_hwframe_transfer_data(copy->raw(), frame->raw(), 0) < 0 || av_frame_copy_props(copy->raw(), frame->raw()) < 0)
        {
            return {};
        }
        copy->set_serial(frame->serial());
        frame = std::move(copy);
    }
    const size_t bytes = video_budget::host_size(frame);
    return {std::move(frame), position, start, bytes};
}

int64_t frame_duration(const AVFrame *frame)
{
#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(57, 30, 100)
    return frame->duration;
#else
    return frame->pkt_duration;
#endif
}
}    // namespace

video_sync_thread::video_sync_thread(safe_queue<std::shared_ptr<media_frame>> *frame_queue,
                                     safe_queue<std::shared_ptr<media_packet>> *packet_queue,
                                     AVRational tb,
                                     av_clock *clk,
                                     clock_source source,
                                     QObject *parent)
    : QThread(parent), clock_(clk), source_(source), time_base_(tb), frame_queue_(frame_queue), packet_queue_(packet_queue)
{
    LOG_INFO("video sync thread created");
}

void video_sync_thread::stop()
{
    requestInterruption();
    clock_changed();
}

void video_sync_thread::clock_changed()
{
    const std::lock_guard<std::mutex> lock(control_);
    changed_.notify_one();
}

void video_sync_thread::paused(bool p)
{
    const std::lock_guard<std::mutex> lock(control_);
    pending_steps_ = 0;
    paused_ = p;
    if (!p)
    {
        history_.clear();
    }
    changed_.notify_one();
}

bool video_sync_thread::rewound() const
{
    const std::lock_guard<std::mutex> lock(control_);
    return history_.rewound() && shown_serial_ == packet_queue_->serial();
}

std::shared_ptr<media_frame> video_sync_thread::replay_step(bool forward)
{
    const std::lock_guard<std::mutex> lock(control_);
    if (!paused_ || pending_steps_ || pending_seek_pts_ != AV_NOPTS_VALUE || shown_serial_ != packet_queue_->serial())
    {
        return {};
    }
    const auto *item = history_.step(forward, shown_serial_);
    if (!item)
    {
        return {};
    }
    clock_->set(item->position, shown_serial_);
    shown_start_ = item->start;
    output_frames_.fetch_add(1, std::memory_order_relaxed);
    return item->frame;
}

void video_sync_thread::step()
{
    const std::lock_guard<std::mutex> lock(control_);
    ++pending_steps_;
    changed_.notify_one();
}

std::optional<double> video_sync_thread::shown_frame_start() const
{
    const std::lock_guard<std::mutex> lock(control_);
    return shown_serial_ == packet_queue_->serial() && pending_seek_pts_ == AV_NOPTS_VALUE ? std::optional<double>(shown_start_) : std::nullopt;
}

std::optional<int64_t> video_sync_thread::try_seek_buffered(double target)
{
    std::unique_lock<std::mutex> lock(control_);
    const int serial = packet_queue_->serial();
    if (!paused_ || pending_steps_ != 0 || pending_seek_pts_ != AV_NOPTS_VALUE || shown_serial_ != serial)
    {
        return std::nullopt;
    }
    // 续播时会重新定位到当前时钟，让主解码器和音频跟上回退后的画面。
    const double current = clock_->get();
    if (target == current)
    {
        return std::nullopt;
    }
    const int64_t pts = av_rescale_q(static_cast<int64_t>(target * AV_TIME_BASE), AV_TIME_BASE_Q, time_base_);
    if (const auto *item = history_.seek(pts, serial))
    {
        clock_->set(target, serial);
        shown_start_ = item->start;
        auto frame = item->frame;
        lock.unlock();
        output_frames_.fetch_add(1, std::memory_order_relaxed);
        emit frame_ready(std::move(frame));
        return pts;
    }
    if (target < current || !frame_queue_->any_of([serial, pts](const auto &frame)
                                                  { return frame != nullptr && frame->serial() == serial && frame->timestamp() == pts; }))
    {
        return std::nullopt;
    }
    clock_->set(target, serial);
    pending_seek_pts_ = pts;
    changed_.notify_one();
    return pts;
}

bool video_sync_thread::finished() const
{
    return finished_serial_.load() == packet_queue_->serial();
}

// 时间戳断裂时接着上一帧继续，与声音的处理一致，否则画面会一直等待或全部过期。
double video_sync_thread::frame_position(const media_frame &frame)
{
    if (frame.timestamp() == AV_NOPTS_VALUE)
    {
        return clock_->get();
    }

    const double timestamp = static_cast<double>(frame.timestamp()) * av_q2d(time_base_);
    // 幻灯片式视频会声明很长的帧时长，这样的间隔不是断裂。
    const double max_gap = std::max(k_max_gap_seconds, last_duration_ + k_max_overlap_seconds);
    const auto continuous = [max_gap](double from, double to) { return to - from >= -k_max_overlap_seconds && to - from <= max_gap; };
    double position = timestamp;
    if (timeline_valid_ && !continuous(last_position_, timestamp))
    {
        const double interval = timestamp - last_timestamp_;
        position = last_position_ + (interval >= 0.0 && interval <= max_gap ? interval : last_interval_);
    }

    last_interval_ = timeline_valid_ ? std::max(0.0, position - last_position_) : 0.0;
    last_timestamp_ = timestamp;
    last_position_ = position;
    last_duration_ = static_cast<double>(frame_duration(frame.raw())) * av_q2d(time_base_);
    timeline_valid_ = true;
    return position;
}

void video_sync_thread::run()
{
    LOG_INFO("video sync thread run loop started");
    std::shared_ptr<media_frame> frame;
    std::weak_ptr<media_frame> previous;
    double previous_position = 0.0;

    while (!isInterruptionRequested())
    {
        std::unique_lock<std::mutex> lock(control_);
        changed_.wait(lock, [this]()
                      {
                          return isInterruptionRequested() || !paused_ || pending_steps_ != 0 || pending_seek_pts_ != AV_NOPTS_VALUE ||
                                 shown_serial_ != packet_queue_->serial();
                      });
        if (isInterruptionRequested())
        {
            break;
        }
        lock.unlock();
        if (!frame_queue_->pop(frame))
        {
            LOG_INFO("video sync thread queue popped false exiting");
            break;
        }
        if (frame == nullptr)
        {
            LOG_INFO("video sync thread received null frame exiting");
            break;
        }

        lock.lock();
        if (!frame->flush() && frame->serial() != packet_queue_->serial())
        {
            continue;
        }

        if (frame->flush())
        {
            LOG_INFO("video sync thread received flush");
            finished_serial_.store(-1);
            pending_steps_ = 0;
            pending_seek_pts_ = AV_NOPTS_VALUE;
            history_.clear();
            previous.reset();
            timeline_valid_ = false;
            continue;
        }

        if (frame->eof())
        {
            finished_serial_.store(frame->serial());
            shown_serial_ = frame->serial();
            pending_steps_ = 0;
            continue;
        }

        auto *decoded_frame = frame->raw();
        const double pts = frame_position(*frame);
        bool discard_frame = false;
        bool preview_frame = false;
        bool stepping = false;

        while (!isInterruptionRequested())
        {
            if (frame->serial() != packet_queue_->serial())
            {
                discard_frame = true;
                break;
            }

            if (pending_seek_pts_ != AV_NOPTS_VALUE)
            {
                discard_frame = frame->timestamp() != pending_seek_pts_;
                preview_frame = true;
                break;
            }

            if (paused_)
            {
                if (shown_serial_ != frame->serial())
                {
                    preview_frame = true;
                    break;
                }
                if (pending_steps_ > 0)
                {
                    stepping = true;
                    clock_->set(pts, frame->serial());
                    preview_frame = true;
                    break;
                }
                changed_.wait(lock);
                continue;
            }

            if (clock_->serial() != frame->serial())
            {
                LOG_WARN("serial mismatch (clock: {}, frame: {}), forcing clock sync to video pts {:.3f}", clock_->serial(), frame->serial(), pts);
                clock_->set(pts, frame->serial());
                break;
            }

            const double master_clock = clock_->get();
            const double diff = pts - master_clock;
            const double playback_rate = clock_->rate();

            LOG_TRACE("video pts {:.3f} raw pts {} master clock {:.3f} diff {:.3f}", pts, decoded_frame->pts, master_clock, diff);
            if (diff <= 0.0005)
            {
                break;
            }
            const double max_wait = source_ == clock_source::audio ? 0.05 : 1.0;
            const auto delay = std::chrono::duration<double>(std::min(max_wait, diff / playback_rate));
            changed_.wait_for(lock, delay);
        }

        if (isInterruptionRequested())
        {
            break;
        }
        if (discard_frame || frame->serial() != packet_queue_->serial())
        {
            continue;
        }

        const double final_diff = pts - clock_->get();
        if (!preview_frame && final_diff < -0.2)
        {
            if (!frame_queue_->empty())
            {
                late_frames_.fetch_add(1, std::memory_order_relaxed);
                LOG_WARN("dropping video frame pts {:.3f} diff {:.3f}", pts, final_diff);
                continue;
            }
        }

        const double start = pts - static_cast<double>(frame->start_offset()) * av_q2d(time_base_);
        const double previous_start = shown_start_;
        auto first = stepping && history_.empty() ? previous.lock() : nullptr;
        lock.unlock();

        auto display_frame = scaler_.to_display_frame(decoded_frame);
        if (display_frame == nullptr)
        {
            LOG_ERROR("video sync frame conversion failed");
            continue;
        }
        if (deinterlace_.load())
        {
            display_frame = deinterlacer_.process(std::move(display_frame));
        }
        display_frame->set_serial(frame->serial());
        auto prior = first ? snapshot(std::move(first), previous_position, previous_start) : frame_history::entry{};
        auto current = stepping ? snapshot(display_frame, pts, start) : frame_history::entry{};
        lock.lock();
        if (frame->serial() != packet_queue_->serial())
        {
            continue;
        }
        if (stepping && paused_ && pending_steps_ > 0)
        {
            --pending_steps_;
            const auto limit = video_budget::history_limit(frame_queue_->queued_bytes(), current.bytes);
            if (prior.frame)
            {
                history_.append(std::move(prior), limit);
            }
            history_.append(std::move(current), limit);
        }
        else
        {
            history_.clear();
        }
        previous = display_frame;
        previous_position = pts;
        shown_start_ = start;
        shown_serial_ = frame->serial();
        pending_seek_pts_ = AV_NOPTS_VALUE;
        lock.unlock();
        output_frames_.fetch_add(1, std::memory_order_relaxed);
        emit frame_ready(std::move(display_frame));
    }
    LOG_INFO("video sync thread run loop finished");
}
