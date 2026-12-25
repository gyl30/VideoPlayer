#include <QFontMetricsF>
#include <QPainter>
#include <QPainterPath>
#include <QStringList>
#include <QTextLayout>
#include <algorithm>
#include <cmath>
#include "subtitle_overlay.h"

namespace
{
constexpr double k_font_scale = 0.05;
constexpr int k_minimum_font_size = 16;
constexpr double k_maximum_width_scale = 0.9;
constexpr double k_bottom_margin_scale = 0.04;

QStringList wrap_text(const QString &text, const QFont &font, double width)
{
    QTextOption option;
    option.setWrapMode(QTextOption::WrapAtWordBoundaryOrAnywhere);
    QStringList lines;
    for (const QString &paragraph : text.split('\n'))
    {
        QTextLayout layout(paragraph, font);
        layout.setTextOption(option);
        layout.beginLayout();
        for (QTextLine line = layout.createLine(); line.isValid(); line = layout.createLine())
        {
            line.setLineWidth(width);
            lines.append(paragraph.mid(line.textStart(), line.textLength()).trimmed());
        }
        layout.endLayout();
    }
    return lines;
}
}    // namespace

subtitle_overlay::subtitle_overlay(QWidget *parent) : QWidget(parent)
{
    setObjectName("subtitleOverlay");
    setAttribute(Qt::WA_TransparentForMouseEvents);
    hide();
}

void subtitle_overlay::show_text(const QString &text, const QRect &video_rect, int covered_height)
{
    const bool resized = video_rect != video_rect_ || covered_height != covered_height_ || !image_.image.isNull();
    image_ = {};
    if (text == text_ && !resized && (text.isEmpty() || picture_.devicePixelRatio() == devicePixelRatioF()))
    {
        return;
    }
    text_ = text;
    video_rect_ = video_rect;
    covered_height_ = covered_height;
    setAccessibleName(text);
    setVisible(!text.isEmpty());
    if (text.isEmpty())
    {
        return;
    }

    picture_ = render();
    const QSize size = picture_.deviceIndependentSize().toSize();
    const int margin = static_cast<int>(std::lround(video_rect.height() * k_bottom_margin_scale));
    // 放不下时保留最上面的几行。
    const int top = std::max(video_rect.top(), video_rect.bottom() + 1 - covered_height - margin - size.height());
    setGeometry(video_rect.left() + (video_rect.width() - size.width()) / 2, top, size.width(), size.height());
    update();
}

void subtitle_overlay::show_image(const subtitle_image &content, const QString &description)
{
    const bool same_image = content.image.cacheKey() == image_.image.cacheKey();
    if (text_.isEmpty() && same_image && content.geometry == image_.geometry)
    {
        return;
    }
    text_.clear();
    image_ = content;
    setAccessibleName(description);
    setVisible(!content.image.isNull());
    if (content.image.isNull())
    {
        return;
    }
    if (!same_image)
    {
        picture_ = QPixmap::fromImage(content.image);
    }
    setGeometry(content.geometry);
    update();
}

// 播放时每一帧都会触发重绘，描边较慢，所以只在内容变化时绘制一次。
QPixmap subtitle_overlay::render() const
{
    // 竖屏或很窄的画面按宽度取字号，避免一行只有几个字。
    const double reference = std::min<double>(video_rect_.height(), video_rect_.width() * 9.0 / 16.0);
    QFont text_font = font();
    text_font.setPixelSize(std::max(k_minimum_font_size, static_cast<int>(std::lround(reference * k_font_scale))));
    text_font.setWeight(QFont::DemiBold);
    const QFontMetricsF metrics(text_font);
    const double outline = std::max(1.5, text_font.pixelSize() / 14.0);

    const QStringList lines = wrap_text(text_, text_font, video_rect_.width() * k_maximum_width_scale);
    double width = 0.0;
    for (const QString &line : lines)
    {
        width = std::max(width, metrics.horizontalAdvance(line));
    }
    // 斜体等字形会略微超出排版宽度。
    const double padding = outline + 2.0;
    const QSizeF size(std::ceil(width + padding * 2), std::ceil(metrics.height() * static_cast<double>(lines.size()) + padding * 2));

    QPainterPath path;
    path.setFillRule(Qt::WindingFill);
    double baseline = padding + metrics.ascent();
    for (const QString &line : lines)
    {
        path.addText((size.width() - metrics.horizontalAdvance(line)) / 2, baseline, text_font, line);
        baseline += metrics.height();
    }

    const double ratio = devicePixelRatioF();
    QPixmap picture((size * ratio).toSize());
    picture.setDevicePixelRatio(ratio);
    picture.fill(Qt::transparent);
    QPainter painter(&picture);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.strokePath(path, QPen(QColor(0, 0, 0, 230), outline * 2, Qt::SolidLine, Qt::RoundCap, Qt::RoundJoin));
    painter.fillPath(path, Qt::white);
    return picture;
}

void subtitle_overlay::paintEvent(QPaintEvent *)
{
    QPainter painter(this);
    if (image_.image.isNull())
    {
        painter.drawPixmap(0, 0, picture_);
        return;
    }
    painter.setRenderHint(QPainter::SmoothPixmapTransform);
    painter.drawPixmap(rect(), picture_);
}
