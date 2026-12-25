#ifndef FRAME_IMAGE_H
#define FRAME_IMAGE_H

#include <QImage>
#include <QSize>

extern "C"
{
#include <libavutil/frame.h>
}

// 把待显示的画面转换为 size 大小的图像，HDR 画面换算到普通亮度。不处理像素宽高比和旋转，失败时返回空图像。
[[nodiscard]] QImage render_frame(const AVFrame *frame, const QSize &size);

#endif
