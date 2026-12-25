#ifndef SUBTITLE_OVERLAY_H
#define SUBTITLE_OVERLAY_H

#include <QPixmap>
#include <QRect>
#include <QString>
#include <QWidget>
#include "subtitle_image.h"

// 叠加在画面上的字幕，不响应鼠标。文字显示在底部，字号随画面大小变化；图像按自带的位置显示。
class subtitle_overlay : public QWidget
{
   public:
    explicit subtitle_overlay(QWidget *parent);

    // 文字为空时隐藏，内容和位置都没有变化时不重绘。底部被控件盖住时用 covered_height 让开，字号不变。
    void show_text(const QString &text, const QRect &video_rect, int covered_height);
    // description 供辅助功能朗读。
    void show_image(const subtitle_image &content, const QString &description);

   protected:
    void paintEvent(QPaintEvent *event) override;

   private:
    [[nodiscard]] QPixmap render() const;

   private:
    QString text_;
    QRect video_rect_;
    int covered_height_ = 0;
    QPixmap picture_;
    // 正在显示的图像，显示文字时为空。
    subtitle_image image_;
};

#endif
