#ifndef SUBTITLE_OVERLAY_H
#define SUBTITLE_OVERLAY_H

#include <QPixmap>
#include <QRect>
#include <QString>
#include <QWidget>

// 叠加在画面底部的字幕，字号随画面大小变化，不响应鼠标。
class subtitle_overlay : public QWidget
{
   public:
    explicit subtitle_overlay(QWidget *parent);

    // 文字为空时隐藏，内容和位置都没有变化时不重绘。底部被控件盖住时用 covered_height 让开，字号不变。
    void show_text(const QString &text, const QRect &video_rect, int covered_height);

   protected:
    void paintEvent(QPaintEvent *event) override;

   private:
    [[nodiscard]] QPixmap render() const;

   private:
    QString text_;
    QRect video_rect_;
    int covered_height_ = 0;
    QPixmap picture_;
};

#endif
