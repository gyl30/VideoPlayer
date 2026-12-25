#ifndef SEEK_SLIDER_H
#define SEEK_SLIDER_H

#include <QImage>
#include <QList>
#include <QPointer>
#include <QSlider>
#include <optional>
#include "demuxer.h"

class QLabel;

// 点击轨道时直接跳到该处，并可继续拖动。鼠标所指的时间显示在上方。
class seek_slider : public QSlider
{
    Q_OBJECT

   public:
    explicit seek_slider(QWidget *parent = nullptr);

    // 在轨道上标出章节起点，提示中附上所在章节的名称。
    void set_chapters(const QList<media_chapter> &chapters);
    // 标出 AB 循环的起点和终点，没有时为空。
    void set_loop(std::optional<double> start, std::optional<double> end);
    // 在时间提示上方显示所指处的画面，提示已隐藏时忽略。
    void set_preview(const QImage &image);

   signals:
    // 鼠标指到了另一秒。
    void time_hovered(int seconds);

   protected:
    void paintEvent(QPaintEvent *event) override;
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
    void place_preview();

   private:
    QList<media_chapter> chapters_;
    std::optional<double> loop_start_;
    std::optional<double> loop_end_;
    // 属于所在的窗口，才能超出控制栏显示。
    QPointer<QLabel> time_tip_;
    QPointer<QLabel> preview_;
    // 没有显示提示时为 -1。
    int hovered_seconds_ = -1;
};

#endif
