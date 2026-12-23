#include "video_scaler.h"
extern "C"
{
#include <libswscale/swscale.h>
#include <libavutil/imgutils.h>
#include <libavutil/opt.h>
#include <libavutil/pixdesc.h>
}

namespace
{
AVColorSpace resolve_color_space(const AVFrame *frame)
{
    switch (frame->colorspace)
    {
        case AVCOL_SPC_BT709:
        case AVCOL_SPC_SMPTE240M:
            return AVCOL_SPC_BT709;
        case AVCOL_SPC_BT2020_NCL:
        case AVCOL_SPC_BT2020_CL:
            return AVCOL_SPC_BT2020_NCL;
        case AVCOL_SPC_BT470BG:
        case AVCOL_SPC_SMPTE170M:
        case AVCOL_SPC_FCC:
            return AVCOL_SPC_BT470BG;
        default:
            return frame->width >= 1280 || frame->height >= 720 ? AVCOL_SPC_BT709 : AVCOL_SPC_BT470BG;
    }
}

AVColorRange resolve_color_range(SwsContext *context, const AVFrame *frame)
{
    const AVPixFmtDescriptor *desc = av_pix_fmt_desc_get(static_cast<AVPixelFormat>(frame->format));
    // RGB 类像素固定转换成有限范围的 YUV，源标记的范围与输出无关。
    if (desc == nullptr || (desc->flags & (AV_PIX_FMT_FLAG_RGB | AV_PIX_FMT_FLAG_PAL | AV_PIX_FMT_FLAG_BITSTREAM)) != 0)
    {
        return AVCOL_RANGE_MPEG;
    }
    if (frame->color_range != AVCOL_RANGE_UNSPECIFIED)
    {
        return frame->color_range;
    }
    // 未标记范围时，yuvj 和灰度等格式由 swscale 按像素格式判定为全范围。
    int64_t full_range = 0;
    av_opt_get_int(context, "src_range", 0, &full_range);
    return full_range != 0 ? AVCOL_RANGE_JPEG : AVCOL_RANGE_MPEG;
}
}  // namespace

video_scaler::~video_scaler()
{
    if (sws_ctx_ != nullptr)
    {
        sws_freeContext(sws_ctx_);
    }
}

bool video_scaler::convert(const AVFrame *src, AVFrame *dst)
{
    if (src == nullptr || dst == nullptr)
    {
        return false;
    }

    const AVColorSpace color_space = resolve_color_space(src);
    if (sws_ctx_ == nullptr || color_space != color_space_ || src->color_range != src_range_ || src->width != src_w_ ||
        src->height != src_h_ || src->format != src_fmt_ || dst->width != dst_w_ || dst->height != dst_h_ || dst->format != dst_fmt_)
    {
        if (sws_ctx_ != nullptr)
        {
            sws_freeContext(sws_ctx_);
        }

        sws_ctx_ = sws_getContext(src->width,
                                  src->height,
                                  static_cast<AVPixelFormat>(src->format),
                                  dst->width,
                                  dst->height,
                                  static_cast<AVPixelFormat>(dst->format),
                                  SWS_BILINEAR,
                                  nullptr,
                                  nullptr,
                                  nullptr);

        if (sws_ctx_ == nullptr)
        {
            return false;
        }

        // 源和目标使用相同的矩阵与范围，YUV 之间只改变采样格式，不改动颜色数值。
        color_space_ = color_space;
        src_range_ = src->color_range;
        dst_range_ = resolve_color_range(sws_ctx_, src);
        const int *coefficients = sws_getCoefficients(color_space_);
        const int full_range = dst_range_ == AVCOL_RANGE_JPEG ? 1 : 0;
        sws_setColorspaceDetails(sws_ctx_, coefficients, full_range, coefficients, full_range, 0, 1 << 16, 1 << 16);

        src_w_ = src->width;
        src_h_ = src->height;
        src_fmt_ = src->format;
        dst_w_ = dst->width;
        dst_h_ = dst->height;
        dst_fmt_ = dst->format;
    }

    sws_scale(sws_ctx_, src->data, src->linesize, 0, src->height, dst->data, dst->linesize);

    dst->pts = src->pts;
    dst->sample_aspect_ratio = src->sample_aspect_ratio;
    dst->colorspace = color_space_;
    dst->color_range = dst_range_;

    return true;
}
