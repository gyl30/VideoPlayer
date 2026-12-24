#ifndef SEEK_SLIDER_H
#define SEEK_SLIDER_H

#include <QSlider>

// 点击轨道时直接跳到该处，并可继续拖动。
class seek_slider : public QSlider
{
   public:
    explicit seek_slider(QWidget *parent = nullptr);

   protected:
    void mousePressEvent(QMouseEvent *event) override;
    void mouseMoveEvent(QMouseEvent *event) override;
    void mouseReleaseEvent(QMouseEvent *event) override;

   private:
    void update_slider_position(QMouseEvent *event);
};

#endif
