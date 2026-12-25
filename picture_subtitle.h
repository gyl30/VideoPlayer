#ifndef PICTURE_SUBTITLE_H
#define PICTURE_SUBTITLE_H

#include <QByteArray>
#include <QRect>
#include <QSize>
#include <deque>
#include "subtitle_image.h"

extern "C"
{
#include <libavcodec/avcodec.h>
}

// 蓝光、DVD 和电视录像中以图片形式保存的字幕，按时间排列，压缩后存放。
class picture_subtitle
{
   public:
    // 没有图片的事件表示清除画面。时间相同的只保留先收到的一份。
    void add(const AVSubtitle &subtitle, double start, double end, const QSize &canvas);
    [[nodiscard]] const subtitle_image &render(double position, const subtitle_layout &layout);

   private:
    struct cue
    {
        double start;
        double end;
        QSize canvas;
        QRect area;
        QByteArray pixels;
    };

   private:
    std::deque<cue> cues_;
    qsizetype stored_bytes_ = 0;
    // 已解压的一条，以开始时间区分。
    double shown_start_ = -1.0;
    subtitle_image image_;
};

#endif
