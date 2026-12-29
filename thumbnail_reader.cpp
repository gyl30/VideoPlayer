#include <QTransform>
#include <algorithm>
#include <cmath>
#include "frame_image.h"
#include "log.h"
#include "scoped_exit.h"
#include "thumbnail_reader.h"

namespace
{
constexpr int k_decoder_threads = 4;
// 没有索引的文件可能落在离关键帧很远处，不值得为小图一直读下去。
constexpr int k_max_skipped_packets = 2000;
}    // namespace

thumbnail_reader::~thumbnail_reader()
{
    {
        const std::lock_guard<std::mutex> lock(mutex_);
        stopped_.store(true);
    }
    condition_.notify_all();
    if (thread_.joinable())
    {
        thread_.join();
    }
    avcodec_free_context(&codec_);
    avformat_close_input(&format_);
}

void thumbnail_reader::request(double seconds)
{
    {
        const std::lock_guard<std::mutex> lock(mutex_);
        seconds_ = seconds;
        ++requested_;
    }
    condition_.notify_all();
    if (!thread_.joinable())
    {
        thread_ = std::thread([this]() { run(); });
    }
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
        condition_.wait(lock, [this]() { return stopped_.load() || processing_ != requested_.load(); });
        if (stopped_.load())
        {
            return;
        }
        const double seconds = seconds_;
        processing_ = requested_.load();
        lock.unlock();

        if (const QImage image = read(seconds); !image.isNull() && !superseded())
        {
            QMetaObject::invokeMethod(this,
                                      [this, request = processing_, image]()
                                      {
                                          if (request == requested_.load())
                                          {
                                              emit ready(image);
                                          }
                                      });
        }
    }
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

    const AVCodecParameters *parameters = format_->streams[source_.stream_index]->codecpar;
    const AVCodec *codec = avcodec_find_decoder(parameters->codec_id);
    codec_ = codec != nullptr ? avcodec_alloc_context3(codec) : nullptr;
    if (codec_ == nullptr || avcodec_parameters_to_context(codec_, parameters) < 0)
    {
        return false;
    }
    // 每次只解一帧，按帧并行没有意义，按片并行才能加快。
    codec_->thread_type = FF_THREAD_SLICE;
    codec_->thread_count = k_decoder_threads;
    codec_->skip_loop_filter = AVDISCARD_ALL;
    return avcodec_open2(codec_, codec, nullptr) >= 0;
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
