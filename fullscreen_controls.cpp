#include <QAbstractButton>
#include <QApplication>
#include <QCursor>
#include <QMouseEvent>
#include <QWidget>
#include "fullscreen_controls.h"

namespace
{
constexpr int k_idle_timeout_ms = 3000;
}

fullscreen_controls::fullscreen_controls(QWidget *window, QWidget *panel) : window_(window), panel_(panel), cursor_position_(QCursor::pos())
{
    idle_timer_.setSingleShot(true);
    idle_timer_.setInterval(k_idle_timeout_ms);
    connect(&idle_timer_, &QTimer::timeout, this, &fullscreen_controls::hide_when_idle);

    panel_->setParent(window_);
    place_panel();
    show_panel();
    // 鼠标可能位于任意子控件上，在应用层统一观察。
    qApp->installEventFilter(this);
}

fullscreen_controls::~fullscreen_controls() { window_->unsetCursor(); }

bool fullscreen_controls::eventFilter(QObject *watched, QEvent *event)
{
    switch (event->type())
    {
        case QEvent::Resize:
            if (watched == window_)
            {
                place_panel();
            }
            break;
        case QEvent::MouseMove:
        {
            // 控件显示或隐藏时系统会补发位置不变的移动事件，不算用户操作。
            const QPoint position = static_cast<QMouseEvent *>(event)->globalPosition().toPoint();
            if (position != cursor_position_)
            {
                cursor_position_ = position;
                window_->unsetCursor();
                show_panel();
            }
            break;
        }
        case QEvent::MouseButtonPress:
            window_->unsetCursor();
            show_panel();
            break;
        case QEvent::ShortcutOverride:
            // 快捷键会截走按键事件，此事件先于快捷键到达。
            show_panel();
            break;
        default:
            break;
    }
    return QObject::eventFilter(watched, event);
}

void fullscreen_controls::place_panel()
{
    panel_->setGeometry(0, window_->height() - panel_->height(), window_->width(), panel_->height());
}

void fullscreen_controls::show_panel()
{
    if (panel_->isHidden())
    {
        panel_->show();
        panel_->raise();
    }
    idle_timer_.start();
}

void fullscreen_controls::hide_when_idle()
{
    if (in_use())
    {
        idle_timer_.start();
        return;
    }
    panel_->hide();
    window_->setCursor(Qt::BlankCursor);
}

bool fullscreen_controls::in_use() const
{
    if (QApplication::activePopupWidget() != nullptr || QApplication::activeModalWidget() != nullptr ||
        QApplication::mouseButtons() != Qt::NoButton)
    {
        return true;
    }
    const QWidget *focused = QApplication::focusWidget();
    const bool button_focused = qobject_cast<const QAbstractButton *>(focused) != nullptr && panel_->isAncestorOf(focused);
    return button_focused || panel_->geometry().contains(window_->mapFromGlobal(QCursor::pos()));
}
