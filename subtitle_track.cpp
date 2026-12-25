#include <QFile>
#include <QFileInfo>
#include <QRegularExpression>
#include <QStringList>
#include <algorithm>
#include <cstdint>
#include <cstring>
#include <iterator>
#include <limits>
#include <utility>
#include "log.h"
#include "scoped_exit.h"
#include "subtitle_track.h"
#include "text_encoding.h"

namespace
{
constexpr qint64 k_max_file_size = 20LL * 1024 * 1024;
// 超出屏幕能容纳的数量，只会来自损坏的文件。
constexpr int k_max_text_length = 1000;
// 没有记录时长的字幕显示的秒数。
constexpr double k_default_duration_seconds = 5.0;

// 解码器统一输出 ASS 事件，前八个字段是样式信息，其后为带标签的文字。
QString event_text(const char *event)
{
    static const QRegularExpression drawing(R"(\{[^}]*\\p[1-9][^}]*\})");
    static const QRegularExpression tags(R"(\{[^}]*\})");
    QString text = QString::fromUtf8(event).section(',', 8);
    // 矢量图形由坐标组成，不是文字。
    if (text.contains(drawing))
    {
        return {};
    }
    text.remove(tags);
    text.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ").remove('\r');

    QStringList lines;
    for (const QString &line : text.split('\n'))
    {
        if (const QString trimmed = line.trimmed(); !trimmed.isEmpty())
        {
            lines.append(trimmed);
        }
    }
    return lines.join('\n').left(k_max_text_length);
}

struct memory_reader
{
    QByteArray data;
    int64_t position = 0;

    static int read(void *opaque, uint8_t *buffer, int size)
    {
        auto *self = static_cast<memory_reader *>(opaque);
        const int64_t count = std::min<int64_t>(size, self->data.size() - self->position);
        if (count <= 0)
        {
            return AVERROR_EOF;
        }
        std::memcpy(buffer, self->data.constData() + self->position, static_cast<size_t>(count));
        self->position += count;
        return static_cast<int>(count);
    }

    static int64_t seek(void *opaque, int64_t offset, int whence)
    {
        auto *self = static_cast<memory_reader *>(opaque);
        const int64_t size = self->data.size();
        if ((whence & AVSEEK_SIZE) != 0)
        {
            return size;
        }
        const int origin = whence & ~AVSEEK_FORCE;
        const int64_t target = offset + (origin == SEEK_CUR ? self->position : (origin == SEEK_END ? size : 0));
        if (target < 0 || target > size)
        {
            return AVERROR(EINVAL);
        }
        self->position = target;
        return target;
    }
};
}    // namespace

subtitle_track::~subtitle_track() { avcodec_free_context(&codec_ctx_); }

bool subtitle_track::open_decoder(const AVStream *stream, const std::shared_ptr<ass_engine> &engine)
{
    const AVCodecID codec_id = stream->codecpar->codec_id;
    const AVCodecDescriptor *descriptor = avcodec_descriptor_get(codec_id);
    // 图文电视字幕须指定页码才有内容。
    if (descriptor == nullptr || (descriptor->props & (AV_CODEC_PROP_TEXT_SUB | AV_CODEC_PROP_BITMAP_SUB)) == 0 ||
        codec_id == AV_CODEC_ID_DVB_TELETEXT)
    {
        return false;
    }
    is_picture_ = (descriptor->props & AV_CODEC_PROP_BITMAP_SUB) != 0;
    const AVCodec *codec = avcodec_find_decoder(codec_id);
    codec_ctx_ = codec != nullptr ? avcodec_alloc_context3(codec) : nullptr;
    if (codec_ctx_ == nullptr || avcodec_parameters_to_context(codec_ctx_, stream->codecpar) < 0)
    {
        return false;
    }
    codec_ctx_->pkt_timebase = stream->time_base;
#if LIBAVCODEC_VERSION_MAJOR < 59
    // 旧版本默认在事件中附加时间字段，统一为不附加的格式。
    codec_ctx_->sub_text_format = FF_SUB_TEXT_FMT_ASS;
#endif
    if (avcodec_open2(codec_ctx_, codec, nullptr) < 0)
    {
        return false;
    }
    if (engine != nullptr && (codec_id == AV_CODEC_ID_ASS || codec_id == AV_CODEC_ID_SSA))
    {
        script_ = std::make_unique<ass_script>(
            engine, QByteArray(reinterpret_cast<const char *>(codec_ctx_->subtitle_header), static_cast<int>(codec_ctx_->subtitle_header_size)));
    }
    return true;
}

std::unique_ptr<subtitle_track> subtitle_track::from_stream(const AVStream *stream, const std::shared_ptr<ass_engine> &engine)
{
    std::unique_ptr<subtitle_track> track(new subtitle_track());
    if (stream->codecpar->codec_type != AVMEDIA_TYPE_SUBTITLE || !track->open_decoder(stream, engine))
    {
        return nullptr;
    }
    track->label_ = stream_label(stream);
    track->stream_index_ = stream->index;
    track->is_default_ = (stream->disposition & AV_DISPOSITION_DEFAULT) != 0;
    return track;
}

std::unique_ptr<subtitle_track> subtitle_track::from_file(const QString &path,
                                                          const track_label &label,
                                                          const std::shared_ptr<ass_engine> &engine)
{
    QFile file(path);
    if (file.size() > k_max_file_size || !file.open(QIODevice::ReadOnly))
    {
        LOG_WARN("subtitle file unreadable {}", path.toStdString());
        return nullptr;
    }
    memory_reader reader{decode_text(file.readAll()).toUtf8()};

    constexpr int buffer_size = 4096;
    auto *buffer = static_cast<uint8_t *>(av_malloc(buffer_size));
    AVIOContext *io =
        buffer != nullptr ? avio_alloc_context(buffer, buffer_size, 0, &reader, memory_reader::read, nullptr, memory_reader::seek) : nullptr;
    if (io == nullptr)
    {
        av_free(buffer);
        return nullptr;
    }
    AVFormatContext *format = avformat_alloc_context();
    DEFER(avformat_close_input(&format); av_freep(&io->buffer); avio_context_free(&io););
    if (format == nullptr)
    {
        return nullptr;
    }
    format->pb = io;

    const bool srt = QFileInfo(path).suffix().compare("srt", Qt::CaseInsensitive) == 0;
    std::unique_ptr<subtitle_track> track(new subtitle_track());
    if (avformat_open_input(&format, nullptr, av_find_input_format(srt ? "srt" : "ass"), nullptr) < 0 || format->nb_streams == 0 ||
        !track->open_decoder(format->streams[0], engine))
    {
        LOG_WARN("subtitle file open failed {}", path.toStdString());
        return nullptr;
    }

    AVPacket *packet = av_packet_alloc();
    while (packet != nullptr && av_read_frame(format, packet) >= 0)
    {
        if (auto item = track->decode_cue(packet); item.has_value())
        {
            track->cues_.push_back(std::move(*item));
        }
        av_packet_unref(packet);
    }
    av_packet_free(&packet);
    std::stable_sort(track->cues_.begin(), track->cues_.end(), [](const cue &lhs, const cue &rhs) { return lhs.start < rhs.start; });
    if (track->cues_.empty())
    {
        LOG_WARN("subtitle file has no text {}", path.toStdString());
        return nullptr;
    }
    track->label_ = label;
    track->path_ = path;
    return track;
}

std::optional<subtitle_track::cue> subtitle_track::decode_cue(AVPacket *packet)
{
    AVSubtitle subtitle{};
    int decoded = 0;
    if (avcodec_decode_subtitle2(codec_ctx_, &subtitle, &decoded, packet) < 0 || decoded == 0)
    {
        return std::nullopt;
    }
    DEFER(avsubtitle_free(&subtitle););

    if (subtitle.pts == AV_NOPTS_VALUE)
    {
        return std::nullopt;
    }
    const double base = static_cast<double>(subtitle.pts) / AV_TIME_BASE;
    const double start = base + subtitle.start_display_time / 1000.0;
    const bool has_end = subtitle.end_display_time > subtitle.start_display_time && subtitle.end_display_time != UINT32_MAX;
    const double end = base + subtitle.end_display_time / 1000.0;
    if (is_picture_)
    {
        // 没有结束时间的图片一直显示到下一条。
        const std::lock_guard<std::mutex> lock(mutex_);
        pictures_.add(subtitle, start, has_end ? end : std::numeric_limits<double>::infinity(), QSize(codec_ctx_->width, codec_ctx_->height));
        return std::nullopt;
    }

    const double text_end = has_end ? end : start + k_default_duration_seconds;
    QStringList lines;
    for (unsigned index = 0; index < subtitle.num_rects; ++index)
    {
        if (const char *event = subtitle.rects[index]->ass; event != nullptr)
        {
            lines.append(event_text(event));
            if (script_ != nullptr)
            {
                script_->add_event(event, start, text_end - start);
            }
        }
    }
    lines.removeAll(QString());
    return lines.isEmpty() ? std::nullopt : std::optional<cue>({start, text_end, lines.join('\n')});
}

void subtitle_track::decode(AVPacket *packet)
{
    auto item = decode_cue(packet);
    if (!item.has_value())
    {
        return;
    }

    std::lock_guard<std::mutex> lock(mutex_);
    const auto end = std::upper_bound(cues_.begin(), cues_.end(), item->start, [](double start, const cue &other) { return start < other.start; });
    for (auto it = end; it != cues_.begin() && std::prev(it)->start == item->start; --it)
    {
        if (std::prev(it)->text == item->text)
        {
            return;
        }
    }
    cues_.insert(end, std::move(*item));
}

QString subtitle_track::text_at(double position) const
{
    std::lock_guard<std::mutex> lock(mutex_);
    QStringList lines;
    int length = 0;
    for (const cue &item : cues_)
    {
        if (item.start > position || length > k_max_text_length)
        {
            break;
        }
        // 描边、阴影等效果会把同一句话叠放多次。
        if (position < item.end && !lines.contains(item.text))
        {
            lines.append(item.text);
            length += static_cast<int>(item.text.size());
        }
    }
    return lines.join('\n');
}

subtitle_image subtitle_track::image_at(double position, const subtitle_layout &layout)
{
    if (script_ != nullptr)
    {
        return script_->render(position, layout);
    }
    const std::lock_guard<std::mutex> lock(mutex_);
    return pictures_.render(position, layout);
}
