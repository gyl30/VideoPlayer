#include <cstdlib>
#include <cstring>
#include "deinterlacer.h"

namespace
{
// 与上下两行同时相差超过约 6 级才算梳齿纹，与上一帧相差超过 8 级才算运动。
constexpr int k_comb_limit = 36;
constexpr int k_motion_limit = 8;

// 以偶数行为准，处理其间的一行；before 为上一帧同一行，没有时为空。
void repair_row(uint8_t *out, const uint8_t *row, ptrdiff_t stride, const uint8_t *before, ptrdiff_t before_stride, int width)
{
    for (int x = 0; x < width; ++x)
    {
        const int above = row[x - stride];
        const int current = row[x];
        const int below = row[x + stride];
        const bool combed = (current - above) * (current - below) > k_comb_limit;
        const bool moving = before == nullptr || std::abs(current - before[x]) > k_motion_limit ||
                            std::abs(above - before[x - before_stride]) > k_motion_limit ||
                            std::abs(below - before[x + before_stride]) > k_motion_limit;
        out[x] = static_cast<uint8_t>(combed && moving ? (above + below + 1) / 2 : current);
    }
}
}    // namespace

bool deinterlacer::is_interlaced(const AVFrame *frame)
{
#if LIBAVUTIL_VERSION_INT >= AV_VERSION_INT(58, 7, 100)
    return (frame->flags & AV_FRAME_FLAG_INTERLACED) != 0;
#else
    return frame->interlaced_frame != 0;
#endif
}

std::shared_ptr<media_frame> deinterlacer::process(std::shared_ptr<media_frame> frame)
{
    const AVFrame *source = frame->raw();
    if (!is_interlaced(source) || source->format != AV_PIX_FMT_YUV420P)
    {
        previous_ = nullptr;
        return frame;
    }

    auto result = std::make_shared<media_frame>();
    AVFrame *target = result->raw();
    target->format = source->format;
    target->width = source->width;
    target->height = source->height;
    if (av_frame_get_buffer(target, 32) < 0 || av_frame_copy_props(target, source) < 0)
    {
        return frame;
    }

    const AVFrame *before = previous_ != nullptr ? previous_->raw() : nullptr;
    if (before != nullptr && (before->width != source->width || before->height != source->height))
    {
        before = nullptr;
    }
    for (int plane = 0; plane < 3; ++plane)
    {
        const int width = plane == 0 ? source->width : (source->width + 1) / 2;
        const int height = plane == 0 ? source->height : (source->height + 1) / 2;
        const ptrdiff_t stride = source->linesize[plane];
        for (int y = 0; y < height; ++y)
        {
            uint8_t *out = target->data[plane] + (y * static_cast<ptrdiff_t>(target->linesize[plane]));
            const uint8_t *row = source->data[plane] + (y * stride);
            if (y % 2 == 0 || y + 1 == height)
            {
                std::memcpy(out, row, static_cast<size_t>(width));
                continue;
            }
            const ptrdiff_t before_stride = before != nullptr ? before->linesize[plane] : 0;
            repair_row(out, row, stride, before != nullptr ? before->data[plane] + (y * before_stride) : nullptr, before_stride, width);
        }
    }
    previous_ = std::move(frame);
    return result;
}
