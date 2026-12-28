#include <QFileInfo>
#include <QLocale>
#include <QPainter>
#include <QPushButton>
#include <algorithm>
#include "media_info_overlay.h"
#include "playback_session.h"
#include "stream_name.h"
#include "text_format.h"

extern "C"
{
#include <libavutil/pixdesc.h>
}

namespace
{
constexpr int k_margin = 10;
constexpr int k_padding = 9;
constexpr int k_close_size = 24;

QString codec_name(const AVCodecParameters *par) { return QString::fromUtf8(avcodec_get_name(par->codec_id)).toUpper(); }

QString container_details(const demuxer &media, const QFileInfo &file)
{
    const QStringList formats = media.format_name().split(',');
    const QString suffix = file.suffix().toLower();
    QStringList details{(formats.contains(suffix) ? suffix : formats.first()).toUpper()};
    const qint64 bytes = file.size();
    if (bytes > 0)
    {
        details.append(QLocale::c().formattedDataSize(bytes, 1));
        if (media.duration() > 0.0)
        {
            const double kbps = static_cast<double>(bytes) * 8.0 / media.duration() / 1000.0;
            const QString rate = kbps >= 1000.0 ? format_decimal(kbps / 1000.0) + " Mbps" : format_decimal(kbps) + " kbps";
            details.append("平均 " + rate);
        }
    }
    return details.join(" · ");
}

QString color_details(const AVCodecParameters *par)
{
    QStringList details;
    if (par->color_space != AVCOL_SPC_UNSPECIFIED)
    {
        details.append(QString::fromUtf8(av_color_space_name(par->color_space)).toUpper().replace("BT709", "BT.709").replace("BT2020", "BT.2020"));
    }
    if (par->color_trc == AVCOL_TRC_SMPTE2084 || par->color_trc == AVCOL_TRC_ARIB_STD_B67)
    {
        details.append(par->color_trc == AVCOL_TRC_SMPTE2084 ? "HDR (PQ)" : "HDR (HLG)");
    }
    if (par->color_range == AVCOL_RANGE_JPEG || par->color_range == AVCOL_RANGE_MPEG)
    {
        details.append(par->color_range == AVCOL_RANGE_JPEG ? "全范围" : "有限范围");
    }
    if (const char *format = av_get_pix_fmt_name(static_cast<AVPixelFormat>(par->format)))
    {
        details.append(QString::fromUtf8(format));
    }
    return details.join(" · ");
}

QString audio_details(const AVCodecParameters *par)
{
    QStringList details{codec_name(par)};
    if (par->sample_rate > 0)
    {
        details.append(format_decimal(par->sample_rate / 1000.0) + " kHz");
    }
    if (channel_count(par) > 0)
    {
        details.append(QString("%1 声道").arg(channel_count(par)));
    }
    return details.join(" · ");
}
}    // namespace

media_info_overlay::media_info_overlay(QWidget *parent) : QWidget(parent)
{
    setObjectName("mediaInfoOverlay");
    setAccessibleName("媒体信息");
    close_ = new QPushButton("×", this);
    close_->setObjectName("mediaInfoClose");
    close_->setAccessibleName("关闭媒体信息");
    close_->setToolTip("关闭媒体信息 (Ctrl+I)");
    close_->setFixedSize(k_close_size, k_close_size);
    close_->setCursor(Qt::PointingHandCursor);
    connect(close_, &QPushButton::clicked, this, &media_info_overlay::close_requested);
    hide();
}

void media_info_overlay::set_media(const playback_session &session, const QString &path)
{
    const QFileInfo file(path);
    const demuxer &media = session.media();
    file_ = file.fileName();
    container_ = container_details(media, file);
    duration_ = media.duration() > 0.0 ? format_time(media.duration()) : QString();
    const int index = media.video_index();
    const AVCodecParameters *par = media.codec_par(index);
    resolution_ = QString("%1 × %2").arg(par->width).arg(par->height);
    const AVRational fps = media.frame_rate(index);
    if (fps.num > 0 && fps.den > 0)
    {
        resolution_ += " @ " + format_decimal(av_q2d(fps)) + " fps";
    }
    video_ = codec_name(par);
    color_ = color_details(par);
    const int audio_index = media.audio_index();
    audio_ = audio_index >= 0 ? audio_details(media.codec_par(audio_index)) : QString();
}

void media_info_overlay::refresh(const playback_session &session, double position, double rate, int volume)
{
    const auto stats = session.statistics();
    const QSize viewport = parentWidget()->size() * devicePixelRatioF();
    const QString frames = QString("%1 × %2  ·  丢帧 %3 / %4")
                               .arg(viewport.width())
                               .arg(viewport.height())
                               .arg(stats.late_frames)
                               .arg(stats.late_frames + stats.output_frames);
    rows_ = {{"文件名", file_},
             {"格式 / 码率", container_},
             {"视口 / 帧", frames},
             {"原始分辨率", resolution_},
             {"视频编码", video_ + (session.using_hardware_decode() ? " · 硬件解码" : " · 软件解码")}};
    if (!color_.isEmpty())
    {
        rows_.append({"色彩", color_});
    }
    if (!audio_.isEmpty())
    {
        rows_.append({"音频编码", audio_});
    }
    rows_.append({"播放进度", duration_.isEmpty() ? format_time(position) : format_time(position) + " / " + duration_});
    rows_.append({"音量 / 倍速", QString("%1% / %2").arg(volume).arg(format_playback_rate(rate))});
    const auto add_queue = [this](const QString &name, playback_statistics::queue_usage usage)
    {
        rows_.append({name, QString("%1 / %2").arg(usage.count).arg(usage.capacity),
                      static_cast<double>(usage.count) / static_cast<double>(usage.capacity)});
    };
    add_queue("视频队列", stats.video);
    if (!audio_.isEmpty())
    {
        add_queue("音频队列", stats.audio);
    }

    QStringList description;
    for (const auto &row : rows_)
    {
        description.append(row.name + " " + row.value);
    }
    const QString text = description.join('\n');
    if (text != accessibleDescription())
    {
        setAccessibleDescription(text);
        update();
    }
}

void media_info_overlay::place(const QRect &video_rect)
{
    if (isHidden())
    {
        return;
    }
    const QRect area = video_rect.adjusted(k_margin, k_margin, -k_margin, -k_margin);
    const int height = static_cast<int>(rows_.size()) * 20 + 2 * k_padding;
    setGeometry(QRect(area.topLeft(), QSize(432, height).boundedTo(area.size())));
    close_->move(width() - k_close_size - 3, 4);
    raise();
}

void media_info_overlay::paintEvent(QPaintEvent *)
{
    if (rows_.isEmpty())
    {
        return;
    }
    QPainter painter(this);
    painter.fillRect(rect(), QColor(0, 0, 0, 195));
    const int step = (height() - 2 * k_padding) / static_cast<int>(rows_.size());
    QFont value_font = font();
    value_font.setPixelSize(std::clamp(step - 4, 11, 13));
    QFont label_font = value_font;
    label_font.setWeight(QFont::DemiBold);
    const int label_width = QFontMetrics(label_font).horizontalAdvance("原始分辨率");
    const int left = k_padding + label_width + 12;
    const QFontMetrics metrics(value_font);
    int y = k_padding;
    for (const auto &row : rows_)
    {
        painter.setFont(label_font);
        painter.setPen(QColor("#eeeeee"));
        painter.drawText(QRect(k_padding, y, label_width, step), Qt::AlignRight | Qt::AlignVCenter, row.name);
        painter.setFont(value_font);
        painter.setPen(Qt::white);
        const bool first = y == k_padding;
        QRect value(left, y, width() - left - k_padding - (first ? k_close_size : 0), step);
        if (row.fill >= 0)
        {
            const QRect bar(left, y + (step - 8) / 2, std::min(140, value.width() / 2), 8);
            painter.fillRect(bar, QColor(255, 255, 255, 55));
            painter.fillRect(bar.x(), bar.y(), qRound(bar.width() * std::clamp(row.fill, 0.0, 1.0)), bar.height(), QColor("#52b9ff"));
            value.setLeft(bar.right() + 10);
        }
        painter.drawText(value, Qt::AlignLeft | Qt::AlignVCenter | Qt::TextSingleLine,
                         metrics.elidedText(row.value, first ? Qt::ElideMiddle : Qt::ElideRight, value.width()));
        y += step;
    }
}
