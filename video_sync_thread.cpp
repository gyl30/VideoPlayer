#include "log.h"
#include "video_sync_thread.h"

video_sync_thread::video_sync_thread(safe_queue<std::shared_ptr<media_frame>> *frame_queue,
                                     safe_queue<std::shared_ptr<media_packet>> *packet_queue,
                                     AVRational tb,
                                     av_clock *clk,
                                     QObject *parent)
    : QThread(parent), clock_(clk), time_base_(tb), frame_queue_(frame_queue), packet_queue_(packet_queue)
{
    LOG_INFO("video sync thread created");
}

void video_sync_thread::stop()
{
    LOG_INFO("video sync thread stop requested");
    this->requestInterruption();
}

void video_sync_thread::paused(bool p)
{
    LOG_INFO("video sync thread paused state {}", p);
    paused_.store(p);
}

bool video_sync_thread::finished() const
{
    return finished_serial_.load() == packet_queue_->serial();
}

void video_sync_thread::run()
{
    LOG_INFO("video sync thread run loop started");
    std::shared_ptr<media_frame> frame;
    // 已有画面输出的序号；与包队列不一致说明跳转后的首帧还没显示，暂停时也要放行这一帧。
    int shown_serial = -1;

    while (!isInterruptionRequested())
    {
        if (paused_.load() && shown_serial == packet_queue_->serial())
        {
            msleep(10);
            continue;
        }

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

        if (!frame->flush() && frame->serial() != packet_queue_->serial())
        {
            continue;
        }

        if (frame->flush())
        {
            LOG_INFO("video sync thread received flush");
            finished_serial_.store(-1);
            continue;
        }

        if (frame->eof())
        {
            finished_serial_.store(frame->serial());
            shown_serial = frame->serial();
            continue;
        }

        auto *decoded_frame = frame->raw();
        const int64_t timestamp = frame->timestamp();
        const double pts = timestamp == AV_NOPTS_VALUE ? clock_->get() : static_cast<double>(timestamp) * av_q2d(time_base_);
        bool discard_frame = false;
        bool preview_frame = false;

        while (!isInterruptionRequested())
        {
            if (frame->serial() != packet_queue_->serial())
            {
                discard_frame = true;
                break;
            }

            if (paused_.load())
            {
                if (shown_serial != frame->serial())
                {
                    preview_frame = true;
                    break;
                }
                msleep(10);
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
            if (diff > 0.01)
            {
                auto sleep_ms = static_cast<uint64_t>((diff / playback_rate) * 1000.0);
                if (sleep_ms > 50)
                {
                    sleep_ms = 50;
                }
                msleep(sleep_ms);
            }
            else
            {
                break;
            }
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
                LOG_WARN("dropping video frame pts {:.3f} diff {:.3f}", pts, final_diff);
                continue;
            }
        }

        shown_serial = frame->serial();

        auto display_frame = scaler_.to_display_frame(decoded_frame);
        if (display_frame == nullptr)
        {
            LOG_ERROR("video sync frame conversion failed");
            continue;
        }
        emit frame_ready(std::move(display_frame));
    }
    LOG_INFO("video sync thread run loop finished");
}
