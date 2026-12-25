#include <QFileInfo>
#include <QLabel>
#include <QVBoxLayout>
#include <algorithm>
#include "media_info_overlay.h"
#include "playback_session.h"
#include "stream_name.h"
#include "text_format.h"
#include "theme.h"

namespace
{
QString codec_name(const AVCodecParameters *par) { return QString::fromUtf8(avcodec_get_name(par->codec_id)).toUpper(); }

QStringList container_details(const demuxer &media, const QString &suffix)
{
    // FFmpeg 会列出同一解析器支持的全部格式，只显示与文件相符的一个。
    const QStringList formats = media.format_name().split(',');
    QStringList details{(formats.contains(suffix) ? suffix : formats.first()).toUpper()};
    if (media.duration() > 0.0)
    {
        details.append(format_time(media.duration()));
    }
    return details;
}

QStringList video_details(const playback_session &session)
{
    const demuxer &media = session.media();
    const AVCodecParameters *par = media.codec_par(media.video_index());
    QStringList details{codec_name(par)};
    if (par->width > 0 && par->height > 0)
    {
        details.append(QString("%1x%2").arg(par->width).arg(par->height));
    }
    const AVRational frame_rate = media.frame_rate(media.video_index());
    if (frame_rate.num > 0 && frame_rate.den > 0)
    {
        details.append(format_decimal(av_q2d(frame_rate)) + " fps");
    }
    if (par->color_trc == AVCOL_TRC_SMPTE2084 || par->color_trc == AVCOL_TRC_ARIB_STD_B67)
    {
        details.append(par->color_trc == AVCOL_TRC_SMPTE2084 ? "HDR10" : "HLG");
    }
    details.append(session.using_hardware_decode() ? "硬解" : "软解");
    return details;
}

QStringList audio_details(const AVCodecParameters *par)
{
    QStringList details{codec_name(par)};
    if (par->sample_rate > 0)
    {
        details.append(QString("%1 Hz").arg(par->sample_rate));
    }
    if (channel_count(par) > 0)
    {
        details.append(QString("%1 声道").arg(channel_count(par)));
    }
    return details;
}
}    // namespace

media_info_overlay::media_info_overlay(QWidget *parent) : QFrame(parent)
{
    setObjectName("mediaInfoOverlay");
    setAttribute(Qt::WA_StyledBackground, true);
    setAttribute(Qt::WA_TransparentForMouseEvents);

    label_ = new QLabel(this);
    label_->setObjectName("mediaInfoOverlayLabel");
    label_->setTextFormat(Qt::RichText);
    label_->setWordWrap(true);
    label_->setAttribute(Qt::WA_TransparentForMouseEvents);

    auto *layout = new QVBoxLayout(this);
    layout->setContentsMargins(14, 12, 14, 12);
    layout->setSpacing(0);
    layout->addWidget(label_);
    hide();
}

void media_info_overlay::set_media(const playback_session &session, const QString &path, double rate)
{
    QStringList lines;
    const auto add_line = [&lines](const QString &name, const QStringList &details)
    {
        lines.append(QString("<span style=\"color:%1; font-weight:600;\">%2</span> %3")
                         .arg(current_theme().colors.accent.name(), name, details.join(" · ").toHtmlEscaped()));
    };

    const QFileInfo file(path);
    const demuxer &media = session.media();
    add_line("文件", {file.fileName()});
    add_line("媒体", container_details(media, file.suffix().toLower()));
    if (session.has_video())
    {
        add_line("视频", video_details(session));
    }
    if (media.audio_index() >= 0)
    {
        add_line("音频", audio_details(media.codec_par(media.audio_index())));
    }
    add_line("状态", {format_playback_rate(rate)});
    label_->setText(lines.join("<br>"));
}

void media_info_overlay::place(const QRect &video_rect)
{
    if (isHidden())
    {
        return;
    }

    constexpr int margin = 12;
    const int max_width = std::clamp(video_rect.width() - margin * 2, 260, 460);
    label_->setMaximumWidth(max_width - 28);
    adjustSize();
    const QSize hint = sizeHint();
    setGeometry(video_rect.left() + margin, video_rect.top() + margin, std::clamp(hint.width(), 160, max_width), hint.height());
    raise();
}
