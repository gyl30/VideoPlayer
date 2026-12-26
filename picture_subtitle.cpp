#include <algorithm>
#include <cmath>
#include <cstring>
#include "picture_subtitle.h"

namespace
{
constexpr qsizetype k_max_stored_bytes = 128LL * 1024 * 1024;
// 画布的最大边长，超出的图片只会来自损坏的文件。
constexpr int k_max_side = 4096;
// 标清字幕的像素不是方的，与影片画面一同拉伸。
constexpr int k_max_sd_height = 576;

void draw_rect(QImage &target, const AVSubtitleRect &rect, const QPoint &origin)
{
    const auto *palette = reinterpret_cast<const uint32_t *>(rect.data[1]);
    QRgb colors[256] = {};
    std::transform(palette, palette + std::clamp(rect.nb_colors, 0, 256), colors, [](uint32_t color) { return qPremultiply(color); });
    for (int y = 0; y < rect.h; ++y)
    {
        const uint8_t *source = rect.data[0] + (static_cast<ptrdiff_t>(y) * rect.linesize[0]);
        auto *pixel = reinterpret_cast<QRgb *>(target.scanLine(rect.y - origin.y() + y)) + (rect.x - origin.x());
        std::transform(source, source + rect.w, pixel, [&colors](uint8_t index) { return colors[index]; });
    }
}

// 字幕画布到影片画面的位置换算。
QRect map_area(const QRect &area, const QSize &canvas, const subtitle_layout &layout)
{
    const QRectF picture = layout.picture;
    const QSizeF video = layout.video_size;
    double x_scale = picture.width() / canvas.width();
    double y_scale = picture.height() / canvas.height();
    double top = picture.top();
    if (canvas.height() > k_max_sd_height)
    {
        // 裁掉黑边的影片仍配原尺寸的字幕，两者宽度对齐、上下居中。
        const double zoom = video.width() / canvas.width();
        y_scale = zoom * picture.height() / video.height();
        top += (picture.height() - canvas.height() * y_scale) / 2.0;
    }
    QRect mapped = QRectF(picture.left() + area.x() * x_scale, top + area.y() * y_scale, area.width() * x_scale, area.height() * y_scale).toRect();
    // 原本落在黑边上的字幕移回可见范围。
    if (const int bottom = layout.visible.bottom() - layout.covered_height; mapped.bottom() > bottom)
    {
        mapped.moveBottom(bottom);
    }
    if (mapped.top() < layout.visible.top())
    {
        mapped.moveTop(layout.visible.top());
    }
    return mapped;
}
}    // namespace

void picture_subtitle::add(const AVSubtitle &subtitle, double start, double end, const QSize &canvas)
{
    const auto next = std::upper_bound(cues_.begin(), cues_.end(), start, [](double time, const cue &other) { return time < other.start; });
    if (next != cues_.begin() && std::prev(next)->start == start)
    {
        return;
    }

    cue item{start, end, canvas, {}, {}};
    const auto is_drawable = [](const AVSubtitleRect &rect)
    {
        return rect.type == SUBTITLE_BITMAP && rect.data[0] != nullptr && rect.data[1] != nullptr && rect.w > 0 && rect.h > 0 && rect.x >= 0 &&
               rect.y >= 0 && rect.w <= k_max_side && rect.h <= k_max_side && rect.x <= k_max_side - rect.w && rect.y <= k_max_side - rect.h;
    };
    for (unsigned index = 0; index < subtitle.num_rects; ++index)
    {
        if (const AVSubtitleRect &rect = *subtitle.rects[index]; is_drawable(rect))
        {
            item.area |= QRect(rect.x, rect.y, rect.w, rect.h);
        }
    }
    if (!item.area.isEmpty())
    {
        QImage image(item.area.size(), QImage::Format_ARGB32_Premultiplied);
        if (image.isNull())
        {
            return;
        }
        image.fill(Qt::transparent);
        for (unsigned index = 0; index < subtitle.num_rects; ++index)
        {
            if (const AVSubtitleRect &rect = *subtitle.rects[index]; is_drawable(rect))
            {
                draw_rect(image, rect, item.area.topLeft());
            }
        }
        item.pixels = qCompress(image.constBits(), static_cast<int>(image.sizeInBytes()), 1);
    }

    stored_bytes_ += item.pixels.size();
    cues_.insert(next, std::move(item));
    // 占用过多时舍弃离当前位置较远的一端，跳转回去会重新读到。
    while (stored_bytes_ > k_max_stored_bytes && cues_.size() > 1)
    {
        const bool front = start - cues_.front().start > cues_.back().start - start;
        stored_bytes_ -= (front ? cues_.front() : cues_.back()).pixels.size();
        front ? cues_.pop_front() : cues_.pop_back();
    }
}

const subtitle_image &picture_subtitle::render(double position, const subtitle_layout &layout)
{
    const auto next = std::upper_bound(cues_.cbegin(), cues_.cend(), position, [](double time, const cue &other) { return time < other.start; });
    if (next == cues_.cbegin() || std::prev(next)->pixels.isEmpty() || position >= std::prev(next)->end || layout.video_size.isEmpty())
    {
        image_ = {};
        shown_start_ = -1.0;
        return image_;
    }

    const cue &item = *std::prev(next);
    if (shown_start_ != item.start || image_.image.isNull())
    {
        const QByteArray pixels = qUncompress(item.pixels);
        QImage image(item.area.size(), QImage::Format_ARGB32_Premultiplied);
        if (image.isNull() || pixels.size() != image.sizeInBytes())
        {
            image_ = {};
            return image_;
        }
        std::memcpy(image.bits(), pixels.constData(), static_cast<size_t>(pixels.size()));
        image_.image = image;
        shown_start_ = item.start;
    }
    image_.geometry = map_area(item.area, item.canvas.isEmpty() ? layout.video_size : item.canvas, layout);
    return image_;
}
