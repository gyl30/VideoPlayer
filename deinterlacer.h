#ifndef DEINTERLACER_H
#define DEINTERLACER_H

#include <memory>
#include "media_objects.h"

// 去除隔行扫描画面在运动处的梳齿纹，静止部分保留全部细节。
class deinterlacer
{
   public:
    // 传入 8 位平面格式的画面，未标记为隔行或处理失败时原样返回。
    std::shared_ptr<media_frame> process(std::shared_ptr<media_frame> frame);

   private:
    // 上一帧的原始画面，用来判断像素是否在运动。
    std::shared_ptr<media_frame> previous_;
};

#endif
