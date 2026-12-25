#include "frame_image.h"
#include "hdr_tone_map.h"

extern "C"
{
#include <libswscale/swscale.h>
}

QImage render_frame(const AVFrame *frame, const QSize &size)
{
    if (frame->width <= 0 || frame->height <= 0 || size.isEmpty())
    {
        return {};
    }

    // HDR 画面换算亮度前保留 16 位精度。
    const hdr_parameters hdr = read_hdr_parameters(frame);
    const bool precise = hdr.transfer != hdr_parameters::curve::none;
    QImage image(size, precise ? QImage::Format_RGBA64 : QImage::Format_RGBA8888);
    if (image.isNull())
    {
        return {};
    }

    // 默认的快速转换在没有汇编优化时会让画面偏暗，精确转换的结果不随平台变化。
    SwsContext *sws_ctx = sws_getContext(frame->width,
                                         frame->height,
                                         static_cast<AVPixelFormat>(frame->format),
                                         size.width(),
                                         size.height(),
                                         precise ? AV_PIX_FMT_RGBA64 : AV_PIX_FMT_RGBA,
                                         SWS_BILINEAR | SWS_ACCURATE_RND | SWS_FULL_CHR_H_INT,
                                         nullptr,
                                         nullptr,
                                         nullptr);
    if (sws_ctx == nullptr)
    {
        return {};
    }

    sws_setColorspaceDetails(sws_ctx,
                             sws_getCoefficients(frame->colorspace),
                             frame->color_range == AVCOL_RANGE_JPEG ? 1 : 0,
                             sws_getCoefficients(SWS_CS_DEFAULT),
                             1,
                             0,
                             1 << 16,
                             1 << 16);
    uint8_t *dst_data[4] = {image.bits(), nullptr, nullptr, nullptr};
    int dst_linesize[4] = {static_cast<int>(image.bytesPerLine()), 0, 0, 0};
    sws_scale(sws_ctx, frame->data, frame->linesize, 0, frame->height, dst_data, dst_linesize);
    sws_freeContext(sws_ctx);
    if (precise)
    {
        tone_map_image(image, hdr);
        image = image.convertToFormat(QImage::Format_RGBA8888);
    }
    return image;
}
