#ifndef SEEK_SLIDER_H
#define SEEK_SLIDER_H

#include <QPointer>
#include <QSlider>

class QLabel;

// 点击轨道时直接跳到该处，并可继续拖动。鼠标所指的时间显示在上方。
class seek_slider : public QSlider
{
   public:
    explicit seek_slider(QWidget *parent = nullptr);

   protected:
    void mousePressEvent(QMouseEvent *event) override;
    void mouseMoveEvent(QMouseEvent *event) override;
    void mouseReleaseEvent(QMouseEvent *event) override;
    void leaveEvent(QEvent *event) override;
    void hideEvent(QHideEvent *event) override;
    void changeEvent(QEvent *event) override;

   private:
    [[nodiscard]] int value_at(const QMouseEvent *event) const;
    void update_slider_position(QMouseEvent *event);
    void show_time_tip(const QMouseEvent *event);
    void hide_time_tip();

   private:
    // 属于所在的窗口，才能超出控制栏显示。
    QPointer<QLabel> time_tip_;
};

#endif
