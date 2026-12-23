#ifndef FULLSCREEN_CONTROLS_H
#define FULLSCREEN_CONTROLS_H

#include <QObject>
#include <QPoint>
#include <QTimer>

class QWidget;

// 全屏期间把控制栏浮在窗口底部，无操作一段时间后连同光标一起隐藏。
class fullscreen_controls : public QObject
{
    Q_OBJECT

   public:
    fullscreen_controls(QWidget *window, QWidget *panel);
    ~fullscreen_controls() override;

    bool eventFilter(QObject *watched, QEvent *event) override;

   private:
    void place_panel();
    void show_panel();
    void hide_when_idle();
    [[nodiscard]] bool in_use() const;

   private:
    QWidget *window_;
    QWidget *panel_;
    QTimer idle_timer_;
    QPoint cursor_position_;
};

#endif
