#include <QTransform>
#include <algorithm>
#include <chrono>
#include <cmath>
#include <utility>
#include "deinterlacer.h"
#include "frame_image.h"
#include "playback_profile.h"
#include "scoped_exit.h"
#include "thumbnail_reader.h"

namespace
{
constexpr int k_decoder_threads = 4;
constexpr auto k_decoder_idle = std::chrono::milliseconds(400);
// 没有索引的文件可能落在离关键帧很远处，不值得为小图一直读下去。
constexpr int k_max_skipped_packets = 2000;

int get_preview_buffer(AVCodecContext *context, AVFrame *frame, int flags)
{
    int width = frame->width;
    int height = frame->height;
    if (frame->format != AV_PIX_FMT_YUV420P || width <= 0 || height <= 0 || width > 4096 || height > 2304)
    {
        return avcodec_default_get_buffer2(context, frame, flags);
    }

    int alignment[AV_NUM_DATA_POINTERS]{};
    avcodec_align_dimensions2(context, &width, &height, alignment);
    for (int plane = 0; plane < 3; ++plane)
    {
        if (alignment[plane] > 0 && image_buffer_pool::alignment % alignment[plane])
        {
            return avcodec_default_get_buffer2(context, frame, flags);
        }
    }
    // 4:2:0 的色度行宽减半后也要对齐，保持亮度步长恰为色度的两倍。
    width = FFALIGN(width, 2 * image_buffer_pool::alignment);
    auto &buffers = *static_cast<image_buffer_pool *>(context->opaque);
    return buffers.acquire(frame, AV_PIX_FMT_YUV420P, width, height) ? 0 : AVERROR(ENOMEM);
}

bool can_continue(AVStream *stream, int64_t previous, int64_t target)
{
    if (previous == AV_NOPTS_VALUE || target <= previous)
    {
        return false;
    }
    const int64_t distance = av_sat_sub64(target, previous);
    if (av_compare_ts(distance, stream->time_base, 1, AVRational{1, 2}) <= 0)
    {
        return true;
    }
    // 较远的目标只有在索引确认仍需从同一关键帧开始时才值得接着解码。
    const int key = av_index_search_timestamp(stream, previous, AVSEEK_FLAG_BACKWARD);
    return key >= 0 && key == av_index_search_timestamp(stream, target, AVSEEK_FLAG_BACKWARD);
}
}    // namespace

thumbnail_reader::~thumbnail_reader()
{
    {
        const std::lock_guard<std::mutex> lock(mutex_);
        stopped_.store(true);
    }
    cancel_exact();
    condition_.notify_all();
    if (thread_.joinable())
    {
        thread_.join();
    }
    release_decoder();
    avformat_close_input(&format_);
}

void thumbnail_reader::request(double seconds) { submit(thumbnail_, seconds); }

void thumbnail_reader::request_exact(double seconds, std::shared_ptr<seek_preview> preview)
{
    if (preview)
    {
        submit(exact_, seconds, std::move(preview));
    }
}

void thumbnail_reader::cancel_exact()
{
    const std::lock_guard<std::mutex> lock(mutex_);
    if (preview_)
    {
        preview_->close();
        preview_.reset();
    }
    exact_.pending.reset();
    ++exact_.serial;
    condition_.notify_one();
}

void thumbnail_reader::submit(request_slot &slot, double seconds, std::shared_ptr<seek_preview> preview)
{
    {
        const std::lock_guard<std::mutex> lock(mutex_);
        if (preview)
        {
            if (preview_)
            {
                preview_->close();
            }
            preview_ = std::move(preview);
        }
        slot.pending = seconds;
        ++slot.serial;
    }
    condition_.notify_all();
    if (!thread_.joinable())
    {
        thread_ = std::thread([this]() { run(); });
    }
}

void thumbnail_reader::release_decoder()
{
    avcodec_free_context(&codec_);
    exact_buffers_.reset();
    exact_pts_ = AV_NOPTS_VALUE;
}

void thumbnail_reader::run()
{
    if (!open())
    {
        LOG_WARN("thumbnail reader cannot open {}", source_.path);
        return;
    }
    while (true)
    {
        std::unique_lock<std::mutex> lock(mutex_);
        const auto requested = [this]() { return stopped_.load() || thumbnail_.pending || exact_.pending; };
        if (codec_ && !condition_.wait_for(lock, k_decoder_idle, requested))
        {
            lock.unlock();
            release_decoder();
            continue;
        }
        condition_.wait(lock, requested);
        if (stopped_.load())
        {
            return;
        }
        active_ = exact_.pending ? &exact_ : &thumbnail_;
        const double seconds = *active_->pending;
        active_->pending.reset();
        processing_ = active_->serial.load();
        if (active_ == &exact_)
        {
            auto preview = preview_;
            lock.unlock();
            read_exact(seconds, *preview);
            preview->resume();
            if (exact_pts_ == AV_NOPTS_VALUE)
            {
                release_decoder();
            }
            continue;
        }
        lock.unlock();
        if (exact_pts_ != AV_NOPTS_VALUE)
        {
            release_decoder();
        }
        const QImage image = read(seconds);
        if (!image.isNull() && !superseded())
        {
            QMetaObject::invokeMethod(this, [this, request = processing_, image]()
            {
                if (request == thumbnail_.serial.load())
                {
                    emit ready(image);
                }
            });
        }
    }
}

bool thumbnail_reader::supports_exact(const AVCodecParameters *par)
{
    return par && par->codec_id == AV_CODEC_ID_H264 && par->format == AV_PIX_FMT_YUV420P && par->width > 0 && par->width <= 4096 &&
           par->height > 0 && par->height <= 2160 && par->width * par->height >= 3840 * 2160;
}

void thumbnail_reader::read_exact(double seconds, seek_preview &preview)
{
    const playback_profile timer;
    AVStream *stream = format_->streams[source_.stream_index];
    const auto *par = stream->codecpar;
    if (!supports_exact(par) || !(seconds >= 0.0 && seconds <= k_max_media_seconds))
    {
        return;
    }
    const int64_t offset = format_->start_time == AV_NOPTS_VALUE ? 0 : av_rescale_q(format_->start_time, AV_TIME_BASE_Q, stream->time_base);
    const int64_t target = av_rescale_q(static_cast<int64_t>(seconds * AV_TIME_BASE), AV_TIME_BASE_Q, stream->time_base);
    if (target < 0 || offset > INT64_MAX - target)
    {
        return;
    }

    const int64_t target_pts = offset + target;
    const bool resume = can_continue(stream, std::exchange(exact_pts_, AV_NOPTS_VALUE), target_pts);
    if (!resume)
    {
        preview.resume();
        // 随机跳转只丢弃旧的参考关系，保留已归还的画面缓冲。
        avcodec_free_context(&codec_);
        if (av_seek_frame(format_, source_.stream_index, target_pts, AVSEEK_FLAG_BACKWARD) < 0)
        {
            return;
        }
        const AVCodec *codec = avcodec_find_decoder(par->codec_id);
        codec_ = codec ? avcodec_alloc_context3(codec) : nullptr;
        if (!codec_ || avcodec_parameters_to_context(codec_, par) < 0)
        {
            return;
        }
        codec_->thread_count = k_decoder_threads;
        codec_->max_pixels = 4096 * 2304;
        codec_->err_recognition = AV_EF_EXPLODE;
        if (codec->capabilities & AV_CODEC_CAP_DR1)
        {
            codec_->opaque = &exact_buffers_;
            codec_->get_buffer2 = get_preview_buffer;
#if FF_API_THREAD_SAFE_CALLBACKS
            QT_WARNING_PUSH
            QT_WARNING_DISABLE_DEPRECATED
            codec_->thread_safe_callbacks = 1;
            QT_WARNING_POP
#endif
        }
    }

    media_packet input;
    media_frame frame;
    AVPacket *packet = input.raw();
    AVFrame *raw = frame.raw();
    constexpr int k_max_preroll_packets = 128;
    constexpr int k_max_preview_packets = 180;
    int video_packets = 0;
    int preroll_frames = 0;
    int64_t last = AV_NOPTS_VALUE;
    for (int count = 0; raw && packet && count < k_max_skipped_packets && !superseded() && !preview.closed(); ++count)
    {
        av_packet_unref(packet);
        const int result = av_read_frame(format_, packet);
        if (result >= 0)
        {
            if (packet->stream_index != source_.stream_index || (!resume && video_packets == 0 && !(packet->flags & AV_PKT_FLAG_KEY)))
            {
                continue;
            }
            if (++video_packets > (last == AV_NOPTS_VALUE ? k_max_preroll_packets : k_max_preview_packets) || (packet->flags & AV_PKT_FLAG_CORRUPT))
            {
                return;
            }
            if (!resume && video_packets == 1 && avcodec_open2(codec_, codec_->codec, nullptr) < 0)
            {
                return;
            }
            codec_->skip_frame = packet->pts != AV_NOPTS_VALUE && packet->pts < target_pts ? AVDISCARD_NONREF : AVDISCARD_DEFAULT;
        }
        else if (result != AVERROR_EOF || (!resume && video_packets == 0))
        {
            return;
        }
        // 复用读头时可能已经送过排空包，解码器中仍有尚未取出的延迟帧。
        const int sent = avcodec_send_packet(codec_, result == AVERROR_EOF ? nullptr : packet);
        if (sent < 0 && !(resume && result == AVERROR_EOF && sent == AVERROR_EOF))
        {
            return;
        }
        while (!superseded())
        {
            const int status = avcodec_receive_frame(codec_, raw);
            if (status == AVERROR(EAGAIN))
            {
                break;
            }
            if (status < 0 || raw->pts == AV_NOPTS_VALUE || raw->decode_error_flags != 0 ||
                (raw->flags & AV_FRAME_FLAG_CORRUPT) || raw->format != AV_PIX_FMT_YUV420P || deinterlacer::is_interlaced(raw))
            {
                return;
            }
            if (last == AV_NOPTS_VALUE && raw->pts < target_pts)
            {
                ++preroll_frames;
                continue;
            }
            if ((last == AV_NOPTS_VALUE && raw->pts != target_pts) || raw->pts <= last)
            {
                return;
            }
            if (last == AV_NOPTS_VALUE)
            {
                timer.record("exact_decode");
                if (playback_profile::enabled())
                {
                    LOG_INFO("preview preroll packets={} frames={} continued={}", video_packets, preroll_frames, resume);
                }
                if (resume)
                {
                    timer.record("exact_continue");
                }
            }
            last = raw->pts;
            frame.set_timestamp(av_sat_sub64(last, offset));
            if (!preview.publish(scaler_.to_display_frame(raw)) || !preview.wait_consumed())
            {
                exact_pts_ = last;
                return;
            }
        }
    }
    exact_pts_ = last;
}

bool thumbnail_reader::open()
{
    format_ = avformat_alloc_context();
    if (format_ == nullptr)
    {
        return false;
    }
    format_->interrupt_callback.callback = [](void *self) { return static_cast<thumbnail_reader *>(self)->stopped_.load() ? 1 : 0; };
    format_->interrupt_callback.opaque = this;
    if (avformat_open_input(&format_, source_.path.c_str(), nullptr, nullptr) < 0 || avformat_find_stream_info(format_, nullptr) < 0 ||
        source_.stream_index < 0 || source_.stream_index >= static_cast<int>(format_->nb_streams))
    {
        return false;
    }
    for (int index = 0; index < static_cast<int>(format_->nb_streams); ++index)
    {
        format_->streams[index]->discard = index == source_.stream_index ? AVDISCARD_DEFAULT : AVDISCARD_ALL;
    }

    return true;
}

bool thumbnail_reader::prepare_thumbnail_decoder()
{
    if (codec_)
    {
        return true;
    }
    const AVCodecParameters *parameters = format_->streams[source_.stream_index]->codecpar;
    const AVCodec *codec = avcodec_find_decoder(parameters->codec_id);
    codec_ = codec != nullptr ? avcodec_alloc_context3(codec) : nullptr;
    if (codec_ == nullptr || avcodec_parameters_to_context(codec_, parameters) < 0)
    {
        avcodec_free_context(&codec_);
        return false;
    }
    // 每次只解一帧，按帧并行没有意义，按片并行才能加快。
    codec_->thread_type = FF_THREAD_SLICE;
    codec_->thread_count = k_decoder_threads;
    codec_->skip_loop_filter = AVDISCARD_ALL;
    if (avcodec_open2(codec_, codec, nullptr) < 0)
    {
        avcodec_free_context(&codec_);
        return false;
    }
    return true;
}

QImage thumbnail_reader::read(double seconds)
{
    const AVStream *stream = format_->streams[source_.stream_index];
    const int64_t start = format_->start_time != AV_NOPTS_VALUE ? format_->start_time : 0;
    const int64_t target = av_rescale_q(start + static_cast<int64_t>(seconds * AV_TIME_BASE), AV_TIME_BASE_Q, stream->time_base);
    if (const auto *pts = keyframes_.object(target))
    {
        if (const auto *image = images_.object(*pts))
        {
            return *image;
        }
    }

    AVPacket *packet = av_packet_alloc();
    DEFER(av_packet_free(&packet););
    if (packet == nullptr || av_seek_frame(format_, source_.stream_index, target, AVSEEK_FLAG_BACKWARD) < 0 || !read_keyframe(packet))
    {
        return {};
    }

    if (packet->pts != AV_NOPTS_VALUE)
    {
        keyframes_.insert(target, new int64_t(packet->pts));
        if (const auto *image = images_.object(packet->pts))
        {
            return *image;
        }
    }
    const QImage image = decode(packet);
    if (!image.isNull() && packet->pts != AV_NOPTS_VALUE)
    {
        images_.insert(packet->pts, new QImage(image), image.sizeInBytes());
    }
    return image;
}

bool thumbnail_reader::read_keyframe(AVPacket *packet) const
{
    for (int count = 0; count < k_max_skipped_packets && !superseded() && av_read_frame(format_, packet) >= 0; ++count)
    {
        if (packet->stream_index == source_.stream_index && (packet->flags & AV_PKT_FLAG_KEY) != 0)
        {
            return !superseded();
        }
        av_packet_unref(packet);
    }
    return false;
}

QImage thumbnail_reader::decode(const AVPacket *packet)
{
    if (!prepare_thumbnail_decoder())
    {
        return {};
    }
    AVFrame *frame = av_frame_alloc();
    DEFER(av_frame_free(&frame); avcodec_flush_buffers(codec_););
    // 随即排空，解码器不必等到后面的帧才输出。
    if (frame == nullptr || avcodec_send_packet(codec_, packet) < 0 || avcodec_send_packet(codec_, nullptr) < 0 ||
        avcodec_receive_frame(codec_, frame) < 0)
    {
        return {};
    }
    return superseded() ? QImage{} : render(frame);
}

QImage thumbnail_reader::render(const AVFrame *frame)
{
    const auto displayed = scaler_.to_display_frame(frame);
    if (displayed == nullptr)
    {
        return {};
    }
    const bool sideways = source_.rotation % 180 != 0;
    const AVRational aspect = source_.sample_aspect.num > 0 ? source_.sample_aspect : frame->sample_aspect_ratio;
    QSizeF size(frame->width * (aspect.num > 0 && aspect.den > 0 ? av_q2d(aspect) : 1.0), frame->height);
    size.scale(sideways ? box_.transposed() : box_, Qt::KeepAspectRatio);
    const QSize target(std::max(1, static_cast<int>(std::lround(size.width()))), std::max(1, static_cast<int>(std::lround(size.height()))));
    const QImage image = render_frame(displayed->raw(), target);
    return source_.rotation == 0 ? image : image.transformed(QTransform().rotate(source_.rotation));
}
