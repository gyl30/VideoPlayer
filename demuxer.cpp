#include <algorithm>
#include <cmath>
#include <thread>
#include "demuxer.h"
#include "seek_preview.h"
#include "log.h"

extern "C"
{
#include <libavutil/display.h>
}

namespace
{
constexpr int64_t k_max_keyframe_distance = 32LL * AV_TIME_BASE;

const int32_t *display_matrix(const AVStream *stream)
{
    constexpr size_t matrix_size = 9 * sizeof(int32_t);
#if LIBAVCODEC_VERSION_INT >= AV_VERSION_INT(60, 31, 102)
    const AVPacketSideData *side_data =
        av_packet_side_data_get(stream->codecpar->coded_side_data, stream->codecpar->nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX);
    const uint8_t *data = side_data != nullptr ? side_data->data : nullptr;
    const size_t size = side_data != nullptr ? side_data->size : 0;
#else
#if LIBAVFORMAT_VERSION_MAJOR >= 59
    size_t size = 0;
#else
    int size = 0;
#endif
    const uint8_t *data = av_stream_get_side_data(stream, AV_PKT_DATA_DISPLAYMATRIX, &size);
#endif
    return data != nullptr && static_cast<size_t>(size) >= matrix_size ? reinterpret_cast<const int32_t *>(data) : nullptr;
}
}  // namespace

demuxer::~demuxer()
{
    LOG_INFO("demuxer destroying");

    stop();
    if (fmt_ctx_ != nullptr)
    {
        avformat_close_input(&fmt_ctx_);
    }
}

void demuxer::stop()
{
    // 先中断 FFmpeg 读写，再唤醒片尾等待。
    abort_.store(true);
    const std::lock_guard<std::mutex> lock(seek_mutex_);
    if (preview_)
    {
        preview_->resume();
    }
    seek_changed_.notify_one();
}

int demuxer::interrupt_cb(void *ctx)
{
    auto *self = static_cast<demuxer *>(ctx);
    if (self->abort_.load())
    {
        return 1;
    }
    return 0;
}

void demuxer::disable_audio()
{
    audio_index_ = -1;
    audio_queue_ = nullptr;
}

void demuxer::set_initial_audio(int stream_index)
{
    audio_index_ = stream_index;
    requested_audio_index_.store(stream_index);
    audio_time_base_ = time_base(stream_index);
}

void demuxer::select_audio(int stream_index) { requested_audio_index_.store(stream_index); }

void demuxer::set_seek_cb(std::function<void(bool, double, int)> cb) { seek_cb_ = std::move(cb); }

void demuxer::set_subtitle_cb(std::function<void(AVPacket *)> cb) { subtitle_cb_ = std::move(cb); }

[[nodiscard]] AVCodecParameters *demuxer::codec_par(int stream_index) const
{
    if (stream_index < 0 || stream_index >= static_cast<int>(fmt_ctx_->nb_streams))
    {
        return nullptr;
    }
    return fmt_ctx_->streams[stream_index]->codecpar;
}

[[nodiscard]] AVRational demuxer::time_base(int stream_index) const
{
    if (stream_index < 0 || stream_index >= static_cast<int>(fmt_ctx_->nb_streams))
    {
        return AVRational{0, 1};
    }
    return fmt_ctx_->streams[stream_index]->time_base;
}

[[nodiscard]] int demuxer::video_index() const { return video_index_; }

[[nodiscard]] int demuxer::audio_index() const { return audio_index_; }

int demuxer::stream_count() const { return static_cast<int>(fmt_ctx_->nb_streams); }

const AVStream *demuxer::stream(int stream_index) const { return fmt_ctx_->streams[stream_index]; }

bool demuxer::is_attached_picture(int stream_index) const
{
    if (stream_index < 0 || stream_index >= static_cast<int>(fmt_ctx_->nb_streams))
    {
        return false;
    }
    return (fmt_ctx_->streams[stream_index]->disposition & AV_DISPOSITION_ATTACHED_PIC) != 0;
}

QList<media_chapter> demuxer::chapters() const
{
    QList<media_chapter> result;
    for (unsigned int index = 0; fmt_ctx_ != nullptr && index < fmt_ctx_->nb_chapters; ++index)
    {
        const AVChapter *chapter = fmt_ctx_->chapters[index];
        const double start = (static_cast<double>(chapter->start) * av_q2d(chapter->time_base)) - (static_cast<double>(start_time_) / AV_TIME_BASE);
        if (!(start < k_max_media_seconds) || (duration() > 0.0 && start >= duration()))
        {
            continue;
        }
        const AVDictionaryEntry *title = av_dict_get(chapter->metadata, "title", nullptr, 0);
        result.append({std::max(start, 0.0), title != nullptr ? QString::fromUtf8(title->value).simplified() : QString()});
    }
    std::stable_sort(result.begin(), result.end(), [](const media_chapter &left, const media_chapter &right) { return left.start < right.start; });
    for (qsizetype index = 0; index < result.size(); ++index)
    {
        if (result[index].title.isEmpty())
        {
            result[index].title = QString("章节 %1").arg(index + 1);
        }
    }
    return result;
}

[[nodiscard]] double demuxer::duration() const
{
    if (fmt_ctx_ == nullptr || fmt_ctx_->duration == AV_NOPTS_VALUE)
    {
        return 0.0;
    }
    const double seconds = static_cast<double>(fmt_ctx_->duration) / AV_TIME_BASE;
    // 损坏的时长按未知处理。
    return seconds >= 0.0 && seconds <= k_max_media_seconds ? seconds : 0.0;
}

QString demuxer::format_name() const
{
    if (fmt_ctx_ == nullptr || fmt_ctx_->iformat == nullptr || fmt_ctx_->iformat->name == nullptr)
    {
        return {};
    }

    return QString::fromUtf8(fmt_ctx_->iformat->name);
}

[[nodiscard]] bool demuxer::eof_reached() const { return eof_reached_.load(); }

AVRational demuxer::frame_rate(int stream_index) const
{
    if (fmt_ctx_ == nullptr || stream_index < 0 || stream_index >= static_cast<int>(fmt_ctx_->nb_streams))
    {
        return AVRational{0, 1};
    }

    const AVStream *stream = fmt_ctx_->streams[stream_index];
    if (stream == nullptr)
    {
        return AVRational{0, 1};
    }

    if (stream->avg_frame_rate.num > 0 && stream->avg_frame_rate.den > 0)
    {
        return stream->avg_frame_rate;
    }
    if (stream->r_frame_rate.num > 0 && stream->r_frame_rate.den > 0)
    {
        return stream->r_frame_rate;
    }

    return AVRational{0, 1};
}

int demuxer::rotation(int stream_index) const
{
    if (fmt_ctx_ == nullptr || stream_index < 0 || stream_index >= static_cast<int>(fmt_ctx_->nb_streams))
    {
        return 0;
    }

    const int32_t *matrix = display_matrix(fmt_ctx_->streams[stream_index]);
    const double counterclockwise = matrix != nullptr ? av_display_rotation_get(matrix) : 0.0;
    if (std::isnan(counterclockwise))
    {
        return 0;
    }
    const int quarter_turns = static_cast<int>(std::lround(-counterclockwise / 90.0));
    return (quarter_turns + 4) % 4 * 90;
}

AVRational demuxer::sample_aspect_ratio(int stream_index) const
{
    if (fmt_ctx_ == nullptr || stream_index < 0 || stream_index >= static_cast<int>(fmt_ctx_->nb_streams))
    {
        return AVRational{0, 1};
    }
    return fmt_ctx_->streams[stream_index]->sample_aspect_ratio;
}

void demuxer::seek(double seconds, std::shared_ptr<seek_preview> preview)
{
    std::lock_guard<std::mutex> lock(seek_mutex_);
    LOG_INFO("demuxer seek requested to {}", seconds);
    eof_reached_.store(false);
    if (preview_)
    {
        preview_->resume();
    }
    preview_ = std::move(preview);
    seek_req_.store(seconds);
    seek_changed_.notify_one();
    for (auto *queue : {video_queue_, audio_queue_})
    {
        if (queue != nullptr)
        {
            queue->begin_seek();
        }
    }
}

bool demuxer::open(const std::string &url, safe_queue<std::shared_ptr<media_packet>> *v_q, safe_queue<std::shared_ptr<media_packet>> *a_q)
{
    LOG_INFO("demuxer opening url {}", url);
    url_ = url;
    video_queue_ = v_q;
    audio_queue_ = a_q;
    if (abort_.load())
    {
        return false;
    }

    fmt_ctx_ = avformat_alloc_context();
    if (fmt_ctx_ == nullptr)
    {
        LOG_ERROR("demuxer avformat alloc context failed");
        return false;
    }

    fmt_ctx_->interrupt_callback.callback = interrupt_cb;
    fmt_ctx_->interrupt_callback.opaque = this;

    if (avformat_open_input(&fmt_ctx_, url_.c_str(), nullptr, nullptr) != 0)
    {
        LOG_ERROR("demuxer avformat open input failed for {}", url);
        return false;
    }
    if (avformat_find_stream_info(fmt_ctx_, nullptr) < 0)
    {
        LOG_ERROR("demuxer avformat find stream info failed");
        return false;
    }

    start_time_ = fmt_ctx_->start_time != AV_NOPTS_VALUE ? fmt_ctx_->start_time : 0;
    video_index_ = av_find_best_stream(fmt_ctx_, AVMEDIA_TYPE_VIDEO, -1, -1, nullptr, 0);
    set_initial_audio(av_find_best_stream(fmt_ctx_, AVMEDIA_TYPE_AUDIO, -1, -1, nullptr, 0));

    LOG_INFO("demuxer open success video index {} audio index {}", video_index_, audio_index_.load());
    return true;
}

void demuxer::remove_start_offset(AVPacket *packet) const
{
    const int64_t offset = av_rescale_q(start_time_, AV_TIME_BASE_Q, time_base(packet->stream_index));
    if (packet->pts != AV_NOPTS_VALUE)
    {
        packet->pts -= offset;
    }
    if (packet->dts != AV_NOPTS_VALUE)
    {
        packet->dts -= offset;
    }
}

void demuxer::shift_audio(AVPacket *packet) const
{
    const int64_t shift = av_rescale_q(static_cast<int64_t>(audio_shift_ * AV_TIME_BASE), AV_TIME_BASE_Q, audio_time_base_);
    if (packet->pts != AV_NOPTS_VALUE)
    {
        packet->pts += shift;
    }
    if (packet->dts != AV_NOPTS_VALUE)
    {
        packet->dts += shift;
    }
}

int demuxer::seek_file(int64_t position)
{
    return avformat_seek_file(fmt_ctx_, -1, INT64_MIN, position, INT64_MAX, AVSEEK_FLAG_BACKWARD);
}

// MPEG-TS 等没有索引的格式只按时间定位，可能落在两个关键帧之间，
// 目标处的画面就无法解码，所以要确认落点有关键帧，没有则逐步向前找。
int demuxer::seek_to_keyframe(int64_t target)
{
    probed_packets_.clear();
    const bool has_video = video_queue_ != nullptr && video_index_ >= 0 && !is_attached_picture(video_index_);

    // 起点再提前 1 秒：首个关键帧的 dts 可能早于 start_time_，按起点定位会越过它。
    const int64_t earliest = start_time_ - AV_TIME_BASE;
    int64_t limit = target;
    for (int64_t distance = 0; distance <= k_max_keyframe_distance; distance = std::max<int64_t>(AV_TIME_BASE, distance * 2))
    {
        const int64_t position = std::max(earliest, target - distance);
        const int ret = seek_file(position);
        if (abort_.load() || seek_req_.load() >= 0.0 || !has_video || (ret < 0 && distance == 0))
        {
            return ret;
        }
        if (ret < 0)
        {
            break;
        }
        if (position == earliest || probe_keyframe(target, limit))
        {
            return ret;
        }
        limit = position;
    }

    if (abort_.load() || seek_req_.load() >= 0.0)
    {
        return AVERROR_EXIT;
    }
    LOG_WARN("demuxer found no keyframe before {}", target);
    return seek_file(target);
}

// 从当前位置读到首个关键帧，读过的包留给 run 继续使用；越过 limit 仍没有则返回 false。
bool demuxer::probe_keyframe(int64_t target, int64_t limit)
{
    while (!abort_.load() && seek_req_.load() < 0.0)
    {
        auto pkt = std::make_shared<media_packet>();
        if (av_read_frame(fmt_ctx_, pkt->raw()) < 0)
        {
            break;
        }
        probed_packets_.push_back(pkt);

        const AVPacket *raw = pkt->raw();
        const AVRational stream_time_base = time_base(raw->stream_index);
        const int64_t pts = raw->pts != AV_NOPTS_VALUE ? raw->pts : raw->dts;
        const int64_t dts = raw->dts != AV_NOPTS_VALUE ? raw->dts : raw->pts;
        if (raw->stream_index == video_index_ && (raw->flags & AV_PKT_FLAG_KEY) != 0 &&
            (pts == AV_NOPTS_VALUE || av_compare_ts(pts, stream_time_base, target, AV_TIME_BASE_Q) <= 0))
        {
            return true;
        }
        if (dts != AV_NOPTS_VALUE && av_compare_ts(dts, stream_time_base, limit, AV_TIME_BASE_Q) > 0)
        {
            break;
        }
    }
    probed_packets_.clear();
    return false;
}

bool demuxer::push_audio(const std::shared_ptr<media_packet> &pkt)
{
    if (video_queue_ == nullptr || video_index_ < 0)
    {
        return audio_queue_->push(pkt);
    }
    // 多线程解码要攒够若干帧才输出，低帧率时这些帧横跨十几秒；
    // 若此时堵在已满的音频队列上，视频等不到后续包，画面会一直落后。
    while (audio_queue_->full() && !abort_.load() && seek_req_.load() < 0.0)
    {
        if (video_queue_->empty() && audio_queue_->size() < k_max_audio_backlog)
        {
            return audio_queue_->push(pkt, true);
        }
        std::this_thread::sleep_for(std::chrono::milliseconds(5));
    }
    return audio_queue_->push(pkt);
}

void demuxer::run()
{
    if (fmt_ctx_ == nullptr)
    {
        LOG_WARN("demuxer run called with null context");
        return;
    }

    LOG_INFO("demuxer loop started");

    // 包沿用读取位置所属的序号；新跳转执行前读到的包不能冒用新序号。
    int video_serial = video_queue_ != nullptr ? video_queue_->serial() : 0;
    int audio_serial = audio_queue_ != nullptr ? audio_queue_->serial() : 0;

    while (!abort_.load())
    {
        {
            // 请求发布和队列恢复必须互斥，避免旧跳转的清空包使用新序号。
            std::unique_lock<std::mutex> lock(seek_mutex_);
            const double target = seek_req_.exchange(-1.0);
            if (target >= 0.0)
            {
                audio_shift_ = audio_delay_.load();
                double audio_target = target;
                const bool browsing = video_queue_ && preview_ && preview_->browsing();
                if (browsing)
                {
                    // 视频先接收新序号的预览。音频等实际定位后再恢复。
                    auto frames = preview_;
                    auto flush = media_packet::create_flush(target, audio_shift_, frames);
                    flush->set_serial(video_queue_->serial());
                    video_queue_->finish_seek(std::move(flush));
                    lock.unlock();
                    audio_target = frames->wait_for_playback().value_or(target);
                    lock.lock();
                    if (abort_.load() || seek_req_.load() >= 0.0)
                    {
                        continue;
                    }
                    preview_.reset();
                }
                LOG_INFO("demuxer performing seek to {}", target);
                // 声音推后时，目标处要听到的是更早的声音，须从那里读起。
                const auto seek_target = start_time_ + static_cast<int64_t>((target - std::max(audio_shift_, 0.0)) * AV_TIME_BASE);
                // 只有读取线程访问文件。定位期间允许界面替换目标，旧结果不得恢复新队列。
                lock.unlock();
                const int ret = seek_to_keyframe(seek_target);
                lock.lock();
                if (seek_req_.load() >= 0.0)
                {
                    continue;
                }
                if (abort_.load())
                {
                    break;
                }
                if (ret < 0)
                {
                    LOG_ERROR("demuxer seek failed code {}", ret);
                }

                if (const int requested = requested_audio_index_.load(); audio_queue_ != nullptr && requested != audio_index_)
                {
                    LOG_INFO("demuxer switching audio stream {} to {}", audio_index_.load(), requested);
                    audio_index_ = requested;
                    audio_switched_ = true;
                }

                for (auto *queue : {video_queue_, audio_queue_})
                {
                    if (queue == nullptr || (browsing && queue == video_queue_ && ret >= 0))
                    {
                        continue;
                    }
                    const double start = queue == audio_queue_ ? audio_target : target;
                    auto pkt = media_packet::create_flush(ret >= 0 ? std::optional<double>(start) : std::nullopt, audio_shift_,
                                                          queue == video_queue_ && ret >= 0 ? std::move(preview_) : nullptr);
                    pkt->set_serial(queue->serial());
                    // 连续跳转会清掉尚未处理的清空包，所以换过流之后每次都附带解码参数。
                    if (queue == audio_queue_ && audio_switched_ && !pkt->set_stream(stream(audio_index_)))
                    {
                        LOG_ERROR("demuxer copy audio parameters failed");
                    }
                    if (browsing && queue == video_queue_)
                    {
                        queue->push(std::move(pkt), true);
                        continue;
                    }
                    queue->finish_seek(std::move(pkt));
                }

                video_serial = video_queue_ != nullptr ? video_queue_->serial() : 0;
                audio_serial = audio_queue_ != nullptr ? audio_queue_->serial() : 0;

                eof_reached_.store(false);
                lock.unlock();
                if (seek_cb_)
                {
                    seek_cb_(ret >= 0, target, video_serial);
                }
                continue;
            }
        }

        auto pkt = std::make_shared<media_packet>();
        int ret = 0;
        if (!probed_packets_.empty())
        {
            pkt = std::move(probed_packets_.front());
            probed_packets_.pop_front();
        }
        else
        {
            ret = av_read_frame(fmt_ctx_, pkt->raw());
        }
        if (ret < 0)
        {
            if (abort_.load())
            {
                LOG_INFO("demuxer aborted during read frame");
                break;
            }
            if (ret == AVERROR(EAGAIN))
            {
                std::this_thread::sleep_for(std::chrono::milliseconds(10));
                continue;
            }
            if (ret != AVERROR_EOF)
            {
                LOG_ERROR("demuxer read frame failed code {}", ret);
            }
            eof_reached_.store(true);
            if (video_queue_ != nullptr)
            {
                video_queue_->push(nullptr);
            }
            if (audio_queue_ != nullptr)
            {
                audio_queue_->push(nullptr);
            }
            std::unique_lock<std::mutex> lock(seek_mutex_);
            seek_changed_.wait(lock, [this] { return abort_.load() || seek_req_.load() >= 0.0; });
            continue;
        }

        remove_start_offset(pkt->raw());
        if (pkt->raw()->stream_index == video_index_ && video_queue_ != nullptr)
        {
            pkt->set_serial(video_serial);
            if (!video_queue_->push(pkt))
            {
                if (seek_req_.load() >= 0.0)
                {
                    continue;
                }
                LOG_INFO("demuxer video queue push failed");
                break;
            }
        }
        else if (pkt->raw()->stream_index == audio_index_ && audio_queue_ != nullptr)
        {
            pkt->set_serial(audio_serial);
            av_packet_rescale_ts(pkt->raw(), time_base(audio_index_), audio_time_base_);
            shift_audio(pkt->raw());
            if (!push_audio(pkt))
            {
                if (seek_req_.load() >= 0.0)
                {
                    continue;
                }
                LOG_INFO("demuxer audio queue push failed");
                break;
            }
        }
        else if (subtitle_cb_ && codec_par(pkt->raw()->stream_index)->codec_type == AVMEDIA_TYPE_SUBTITLE)
        {
            subtitle_cb_(pkt->raw());
        }
    }

    LOG_INFO("demuxer loop ending");
}
