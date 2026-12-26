#include "ass_renderer.h"

#ifdef VIDEOPLAYER_ASS
#include <ass/ass.h>
#include <algorithm>
#include <cmath>
#include "log.h"

namespace
{
// 更大的画面按此尺寸绘制后放大，避免复杂特效拖慢界面。
constexpr double k_max_render_pixels = 2560.0 * 1440.0;
// 更小的脚本画布只会来自损坏的文件，会把文字放大到画面容不下。
constexpr int k_min_script_side = 100;
// 脚本没有写明高度时 libass 采用的值。
constexpr int k_default_script_height = 288;

void ignore_message(int, const char *, va_list, void *) {}

// 字号为负时 libass 会断言失败，终止整个程序；字号或描边过大时会耗尽内存。
void repair_styles(ASS_Track &track)
{
    for (int *side : {&track.PlayResX, &track.PlayResY})
    {
        *side = *side < k_min_script_side ? 0 : *side;
    }
    const double height = track.PlayResY > 0 ? track.PlayResY : k_default_script_height;
    for (int index = 0; index < track.n_styles; ++index)
    {
        ASS_Style &style = track.styles[index];
        style.FontSize = std::clamp(std::abs(style.FontSize), 1.0, height * 2.0);
        style.Outline = std::clamp(style.Outline, 0.0, height * 0.1);
    }
}

// 按遮罩把纯色叠到预乘格式的图像上。
void blend(QImage &target, const ASS_Image &source, const QPoint &origin)
{
    const uint32_t opacity = 255 - (source.color & 0xFF);
    const uint32_t red = source.color >> 24;
    const uint32_t green = (source.color >> 16) & 0xFF;
    const uint32_t blue = (source.color >> 8) & 0xFF;
    for (int y = 0; y < source.h; ++y)
    {
        const unsigned char *mask = source.bitmap + (static_cast<ptrdiff_t>(y) * source.stride);
        auto *pixel = reinterpret_cast<QRgb *>(target.scanLine(source.dst_y - origin.y() + y)) + (source.dst_x - origin.x());
        for (int x = 0; x < source.w; ++x)
        {
            const uint32_t alpha = (mask[x] * opacity + 127) / 255;
            if (alpha == 0)
            {
                continue;
            }
            const uint32_t rest = 255 - alpha;
            const auto mix = [alpha, rest](uint32_t color, int below) { return static_cast<int>((color * alpha + static_cast<uint32_t>(below) * rest + 127) / 255); };
            pixel[x] = qRgba(mix(red, qRed(pixel[x])), mix(green, qGreen(pixel[x])), mix(blue, qBlue(pixel[x])), mix(255, qAlpha(pixel[x])));
        }
    }
}
}    // namespace

std::shared_ptr<ass_engine> ass_engine::create()
{
    std::shared_ptr<ass_engine> engine(new ass_engine());
    engine->library_ = ass_library_init();
    if (engine->library_ == nullptr)
    {
        LOG_WARN("libass is unavailable");
        return nullptr;
    }
    ass_set_message_cb(engine->library_, ignore_message, nullptr);
    ass_set_extract_fonts(engine->library_, 1);
    return engine;
}

ass_engine::~ass_engine()
{
    if (renderer_ != nullptr)
    {
        ass_renderer_done(renderer_);
    }
    if (library_ != nullptr)
    {
        ass_library_done(library_);
    }
}

void ass_engine::add_font(const QByteArray &name, const char *data, int size)
{
    const std::lock_guard<std::mutex> lock(mutex_);
    ass_add_font(library_, name.constData(), data, size);
}

bool ass_engine::prepare_renderer()
{
    if (renderer_ == nullptr)
    {
        // 首次载入系统字体较慢，等到真正需要显示时才做。
        renderer_ = ass_renderer_init(library_);
        if (renderer_ != nullptr)
        {
            ass_set_fonts(renderer_, nullptr, "sans-serif", ASS_FONTPROVIDER_AUTODETECT, nullptr, 1);
        }
    }
    return renderer_ != nullptr;
}

ass_script::ass_script(std::shared_ptr<ass_engine> engine, const QByteArray &header) : engine_(std::move(engine))
{
    const std::lock_guard<std::mutex> lock(engine_->mutex_);
    track_ = ass_new_track(engine_->library_);
    if (track_ != nullptr && !header.isEmpty())
    {
        QByteArray copy = header;
        ass_process_codec_private(track_, copy.data(), static_cast<int>(copy.size()));
        repair_styles(*track_);
    }
}

ass_script::~ass_script()
{
    const std::lock_guard<std::mutex> lock(engine_->mutex_);
    if (engine_->last_track_ == track_)
    {
        engine_->last_track_ = nullptr;
    }
    if (track_ != nullptr)
    {
        ass_free_track(track_);
    }
}

void ass_script::add_event(const char *event, double start, double duration)
{
    const std::lock_guard<std::mutex> lock(engine_->mutex_);
    if (track_ != nullptr)
    {
        QByteArray copy(event);
        ass_process_chunk(track_, copy.data(), static_cast<int>(copy.size()), std::llround(start * 1000.0), std::llround(duration * 1000.0));
    }
}

const subtitle_image &ass_script::render(double position, const subtitle_layout &layout)
{
    const std::lock_guard<std::mutex> lock(engine_->mutex_);
    const QRect area = layout.picture.intersected(layout.visible);
    if (track_ == nullptr || area.isEmpty() || layout.video_size.isEmpty() || !engine_->prepare_renderer())
    {
        image_ = {};
        return image_;
    }

    const double pixels = area.width() * layout.pixel_ratio * area.height() * layout.pixel_ratio;
    const double scale = layout.pixel_ratio * std::min(1.0, std::sqrt(k_max_render_pixels / pixels));
    const QSize frame(std::max(1, static_cast<int>(std::lround(area.width() * scale))), std::max(1, static_cast<int>(std::lround(area.height() * scale))));
    const bool moved = !(layout == layout_);
    layout_ = layout;
    ass_set_frame_size(engine_->renderer_, frame.width(), frame.height());
    ass_set_storage_size(engine_->renderer_, layout.video_size.width(), layout.video_size.height());
    // 只移动底部的对白，指定了位置的文字不受影响。
    const int covered = std::max(0, area.bottom() - (layout.visible.bottom() - layout.covered_height));
    ass_set_line_position(engine_->renderer_, std::min(100.0, 100.0 * covered / area.height()));

    int changed = 0;
    const ASS_Image *first = ass_render_frame(engine_->renderer_, track_, std::llround(position * 1000.0), &changed);
    if (changed == 0 && !moved && engine_->last_track_ == track_)
    {
        return image_;
    }
    engine_->last_track_ = track_;

    QRect bounds;
    for (const ASS_Image *item = first; item != nullptr; item = item->next)
    {
        bounds |= QRect(item->dst_x, item->dst_y, item->w, item->h);
    }
    if (bounds.isEmpty())
    {
        image_ = {};
        return image_;
    }
    QImage image(bounds.size(), QImage::Format_ARGB32_Premultiplied);
    if (image.isNull())
    {
        image_ = {};
        return image_;
    }
    image.fill(Qt::transparent);
    for (const ASS_Image *item = first; item != nullptr; item = item->next)
    {
        blend(image, *item, bounds.topLeft());
    }
    const QRectF target(bounds.x() / scale, bounds.y() / scale, bounds.width() / scale, bounds.height() / scale);
    image_ = {image, target.toRect().translated(area.topLeft())};
    return image_;
}
#else
std::shared_ptr<ass_engine> ass_engine::create() { return nullptr; }

ass_engine::~ass_engine() = default;

void ass_engine::add_font(const QByteArray &, const char *, int) {}

ass_script::ass_script(std::shared_ptr<ass_engine> engine, const QByteArray &) : engine_(std::move(engine)) {}

ass_script::~ass_script() = default;

void ass_script::add_event(const char *, double, double) {}

const subtitle_image &ass_script::render(double, const subtitle_layout &) { return image_; }
#endif
