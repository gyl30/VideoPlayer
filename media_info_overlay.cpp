#include <QFileInfo>
#include <QLabel>
#include <QVBoxLayout>
#include <algorithm>
#include "media_info_overlay.h"
#include "playback_session.h"
#include "text_format.h"

namespace
{
QString codec_name(const AVCodecParameters *par) { return QString::fromUtf8(avcodec_get_name(par->codec_id)).toUpper(); }

int channel_count(const AVCodecParameters *par)
{
#if LIBAVCODEC_VERSION_MAJOR >= 59
    return par->ch_layout.nb_channels;
#else
    return par->channels;
#endif
}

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
    setStyleSheet(
        "QFrame#mediaInfoOverlay {"
        "    background: rgba(31, 31, 31, 236);"
        "    border: 1px solid rgba(255, 255, 255, 28);"
        "    border-radius: 8px;"
        "}"
        "QLabel#mediaInfoOverlayLabel {"
        "    color: #f2f2f2;"
        "    font-size: 13px;"
        "    font-family: \"Microsoft YaHei UI\", \"Microsoft YaHei\", \"Segoe UI\", sans-serif;"
        "}");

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
    { lines.append(QString("<span style=\"color:#07c160; font-weight:600;\">%1</span> %2").arg(name, details.join(" · ").toHtmlEscaped())); };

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

void media_info_overlay::place(QWidget *container, const QRect &video_rect)
{
    const bool shown = !isHidden();
    if (parentWidget() != container)
    {
        setParent(container);
        setVisible(shown);
    }
    if (!shown)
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
