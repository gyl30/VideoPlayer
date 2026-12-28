#ifndef FULLSCREEN_CONTROLS_H
#define FULLSCREEN_CONTROLS_H

#include <QLabel>
#include <QObject>
#include <QPoint>
#include <QTimer>
#include <QVariantAnimation>

class QIcon;

// 全屏时仅在鼠标移到底部时浮出控制栏。光标的空闲计时独立于控制栏。
class fullscreen_controls : public QObject
{
    Q_OBJECT

   public:
    fullscreen_controls(QWidget *window, QWidget *panel, QWidget *drawer, int drawer_width);
    ~fullscreen_controls() override;

    bool eventFilter(QObject *watched, QEvent *event) override;
    void show_control_tip(const QWidget *control);
    void hide_control_tip();
    void show_volume_hint(const QIcon &icon, const QString &text, bool align_right);

    // 侧栏随控制栏一起暂时隐藏时仍算打开。
    [[nodiscard]] bool drawer_open() const { return drawer_open_; }
    void set_drawer_open(bool open);

   private:
    void place_controls();
    void update_hover(bool allow_delay = true);
    void hide_idle_cursor();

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
    QTimer hide_timer_;
    QPoint cursor_position_;
    QLabel control_tip_;
    QTimer tip_timer_;
    QFrame volume_hint_;
    QLabel volume_icon_;
    QLabel volume_text_;
    QTimer volume_timer_;
};

#endif
