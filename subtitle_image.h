#ifndef SUBTITLE_IMAGE_H
#define SUBTITLE_IMAGE_H

#include <QImage>
#include <QRect>
#include <QSize>

// 画面在控件中的位置，坐标为逻辑像素。
struct subtitle_layout
{
    QRect picture;
    // 画面所在控件的可见范围。
    QRect visible;
    // 旋转后的影片尺寸。
    QSize video_size;
    double pixel_ratio = 1.0;
    // 可见范围底部被控件盖住的高度，底部的对白移到它的上方。
    int covered_height = 0;

    bool operator==(const subtitle_layout &other) const
    {
        return picture == other.picture && visible == other.visible && video_size == other.video_size && pixel_ratio == other.pixel_ratio &&
               covered_height == other.covered_height;
    }
};

// 需要叠加的字幕图像及其位置，没有内容时图像为空。
struct subtitle_image
{
    QImage image;
    QRect geometry;
};

#endif
