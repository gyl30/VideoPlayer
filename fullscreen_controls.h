#ifndef FULLSCREEN_CONTROLS_H
#define FULLSCREEN_CONTROLS_H

#include <QObject>
#include <QPoint>
#include <QTimer>
#include <QVariantAnimation>

class QWidget;

// 全屏期间把控制栏浮在窗口底部，侧栏可从右侧滑出，无操作一段时间后连同光标一起隐藏。
class fullscreen_controls : public QObject
{
    Q_OBJECT

   public:
    fullscreen_controls(QWidget *window, QWidget *panel, QWidget *drawer, int drawer_width);
    ~fullscreen_controls() override;

    bool eventFilter(QObject *watched, QEvent *event) override;

    // 侧栏随控制栏一起暂时隐藏时仍算打开。
    [[nodiscard]] bool drawer_open() const { return drawer_open_; }
    void set_drawer_open(bool open);

   private:
    void place_controls();
    void show_controls();
    void hide_when_idle();
    [[nodiscard]] bool in_use() const;

   private:
    QWidget *window_;
    QWidget *panel_;
    QWidget *drawer_;
    int drawer_width_;
    bool drawer_open_ = false;
    // 侧栏已滑出的比例。
    double drawer_position_ = 0.0;
    QVariantAnimation drawer_animation_;
    QTimer idle_timer_;
    QPoint cursor_position_;
};

#endif
