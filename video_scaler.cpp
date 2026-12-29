#include "deinterlacer.h"
#include "hdr_tone_map.h"
#include "hardware_frame.h"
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

AVPixelFormat display_format(const AVFrame *frame)
{
    const AVPixFmtDescriptor *desc = av_pix_fmt_desc_get(static_cast<AVPixelFormat>(frame->format));
    return is_hdr_transfer(frame->color_trc) && desc != nullptr && desc->comp[0].depth > 8 ? AV_PIX_FMT_YUV420P10 : AV_PIX_FMT_YUV420P;
}

// 像素布局与显示格式相同，可以直接引用；倒置存储的画面仍需转换。
bool is_displayable(const AVFrame *frame)
{
    if (frame->format == AV_PIX_FMT_NV12)
    {
        return frame->linesize[0] > 0 && frame->linesize[1] > 0 && frame->linesize[1] % 2 == 0 && !deinterlacer::is_interlaced(frame);
    }
    return (frame->format == AV_PIX_FMT_YUVJ420P || frame->format == display_format(frame)) && frame->linesize[0] > 0 && frame->linesize[1] > 0 &&
           frame->linesize[2] > 0;
}
}    // namespace

video_scaler::~video_scaler()
{
    if (sws_ctx_ != nullptr)
    {
        sws_freeContext(sws_ctx_);
    }
}

std::shared_ptr<media_frame> video_scaler::to_display_frame(const AVFrame *src)
{
    if (src->format == AV_PIX_FMT_CUDA && !is_cuda_nv12(src))
    {
        return nullptr;
    }
    if (src->format == AV_PIX_FMT_NV12)
    {
        for (int plane = 0; plane < 2; ++plane)
        {
            const int row = av_image_get_linesize(AV_PIX_FMT_NV12, src->width, plane);
            const int stride = src->linesize[plane];
            if (src->data[plane] == nullptr || row <= 0 || (stride > -row && stride < row))
            {
                return nullptr;
            }
        }
    }
    auto result = std::make_shared<media_frame>();
    AVFrame *dst = result->raw();
    if (src->format == AV_PIX_FMT_CUDA || is_displayable(src))
    {
        if (av_frame_ref(dst, src) < 0)
        {
            return nullptr;
        }
        if (src->color_range == AVCOL_RANGE_UNSPECIFIED)
        {
            dst->color_range = src->format == AV_PIX_FMT_YUVJ420P ? AVCOL_RANGE_JPEG : AVCOL_RANGE_MPEG;
        }
        dst->format = src->format == AV_PIX_FMT_YUVJ420P ? AV_PIX_FMT_YUV420P : src->format;
        dst->colorspace = resolve_color_space(src);
        return result;
    }

    dst->format = display_format(src);
    dst->width = src->width;
    dst->height = src->height;
    if (av_frame_get_buffer(dst, 32) < 0 || av_frame_copy_props(dst, src) < 0 || !prepare_context(src))
    {
        return nullptr;
    }
    sws_scale(sws_ctx_, src->data, src->linesize, 0, src->height, dst->data, dst->linesize);
    dst->colorspace = color_space_;
    dst->color_range = dst_range_;
    return result;
}

bool video_scaler::prepare_context(const AVFrame *src)
{
    const AVColorSpace color_space = resolve_color_space(src);
    const AVPixelFormat format = display_format(src);
    if (sws_ctx_ != nullptr && color_space == color_space_ && src->color_range == src_range_ && src->width == src_w_ && src->height == src_h_ &&
        src->format == src_fmt_ && format == dst_fmt_)
    {
        return true;
    }

    sws_freeContext(sws_ctx_);
    sws_ctx_ = sws_getContext(src->width,
                              src->height,
                              static_cast<AVPixelFormat>(src->format),
                              src->width,
                              src->height,
                              format,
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
    dst_fmt_ = format;
    return true;
}
