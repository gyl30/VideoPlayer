#ifndef VIDEO_SCALER_H
#define VIDEO_SCALER_H

#include <memory>
#include "media_objects.h"

extern "C"
{
#include <libswscale/swscale.h>
}

class video_scaler
{
   public:
    video_scaler() = default;
    ~video_scaler();

   public:
    // 生成尺寸不变的 YUV420P、NV12 或 CUDA NV12 画面，失败时返回空。像素无需转换时与 src 共用缓冲。
    // HDR 画面使用 YUV420P10，8 位不足以容纳它的亮度层次。
    // 输出帧的 colorspace 和 color_range 总是已确定的值，且与实际像素一致。
    std::shared_ptr<media_frame> to_display_frame(const AVFrame *src);

   private:
    bool prepare_context(const AVFrame *src);

   private:
    int src_w_ = 0;
    int src_h_ = 0;
    int src_fmt_ = -1;
    AVColorSpace color_space_ = AVCOL_SPC_UNSPECIFIED;
    AVColorRange src_range_ = AVCOL_RANGE_UNSPECIFIED;
    AVColorRange dst_range_ = AVCOL_RANGE_UNSPECIFIED;
    int dst_fmt_ = -1;
    SwsContext *sws_ctx_ = nullptr;
};

#endif
