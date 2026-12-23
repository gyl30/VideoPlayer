#ifndef VIDEO_SCALER_H
#define VIDEO_SCALER_H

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
    // 输出帧的 colorspace 和 color_range 总是已确定的值，且与实际像素一致。
    bool convert(const AVFrame *src, AVFrame *dst);

   private:
    int src_w_ = 0;
    int src_h_ = 0;
    int dst_w_ = 0;
    int dst_h_ = 0;
    int src_fmt_ = -1;
    int dst_fmt_ = -1;
    AVColorSpace color_space_ = AVCOL_SPC_UNSPECIFIED;
    AVColorRange src_range_ = AVCOL_RANGE_UNSPECIFIED;
    AVColorRange dst_range_ = AVCOL_RANGE_UNSPECIFIED;
    SwsContext *sws_ctx_ = nullptr;
};

#endif
