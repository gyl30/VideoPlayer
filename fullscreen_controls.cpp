#include <QAbstractButton>
#include <QApplication>
#include <QCursor>
#include <QMouseEvent>
#include <QWidget>
#include <cmath>
#include "fullscreen_controls.h"

namespace
{
constexpr int k_idle_timeout_ms = 3000;
constexpr int k_drawer_animation_ms = 160;
}    // namespace

fullscreen_controls::fullscreen_controls(QWidget *window, QWidget *panel, QWidget *drawer, int drawer_width)
    : window_(window), panel_(panel), drawer_(drawer), drawer_width_(drawer_width), cursor_position_(QCursor::pos())
{
    idle_timer_.setSingleShot(true);
    idle_timer_.setInterval(k_idle_timeout_ms);
    connect(&idle_timer_, &QTimer::timeout, this, &fullscreen_controls::hide_when_idle);

    drawer_animation_.setDuration(k_drawer_animation_ms);
    drawer_animation_.setEasingCurve(QEasingCurve::OutCubic);
    connect(&drawer_animation_,
            &QVariantAnimation::valueChanged,
            this,
            [this](const QVariant &value)
            {
                drawer_position_ = value.toDouble();
                place_controls();
            });
    connect(&drawer_animation_, &QVariantAnimation::finished, this, [this]() { drawer_->setVisible(drawer_open_ && panel_->isVisible()); });

    drawer_->setParent(panel_->parentWidget());
    panel_->raise();
    place_controls();
    show_controls();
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
                place_controls();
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
                show_controls();
            }
            break;
        }
        case QEvent::MouseButtonPress:
            window_->unsetCursor();
            show_controls();
            break;
        case QEvent::ShortcutOverride:
            // 快捷键会截走按键事件，此事件先于快捷键到达。
            show_controls();
            break;
        default:
            break;
    }
    return QObject::eventFilter(watched, event);
}

void fullscreen_controls::place_controls()
{
    const int panel_top = window_->height() - panel_->height();
    panel_->setGeometry(0, panel_top, window_->width(), panel_->height());
    drawer_->setGeometry(window_->width() - static_cast<int>(std::lround(drawer_width_ * drawer_position_)), 0, drawer_width_, panel_top);
}

void fullscreen_controls::set_drawer_open(bool open)
{
    drawer_open_ = open;
    drawer_animation_.stop();
    drawer_animation_.setStartValue(drawer_position_);
    drawer_animation_.setEndValue(open ? 1.0 : 0.0);
    drawer_animation_.start();
    show_controls();
}

void fullscreen_controls::show_controls()
{
    if (panel_->isHidden())
    {
        panel_->show();
        panel_->raise();
    }
    if (drawer_open_ && drawer_->isHidden())
    {
        drawer_->show();
        drawer_->raise();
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
    drawer_->hide();
    window_->setCursor(Qt::BlankCursor);
}

bool fullscreen_controls::in_use() const
{
    if (QApplication::activePopupWidget() != nullptr || QApplication::activeModalWidget() != nullptr || QApplication::mouseButtons() != Qt::NoButton)
    {
        return true;
    }
    const QWidget *focused = QApplication::focusWidget();
    const bool button_focused =
        qobject_cast<const QAbstractButton *>(focused) != nullptr && (panel_->isAncestorOf(focused) || drawer_->isAncestorOf(focused));
    const QPoint cursor = window_->mapFromGlobal(QCursor::pos());
    return button_focused || panel_->geometry().contains(cursor) || (drawer_open_ && drawer_->geometry().contains(cursor));
}
