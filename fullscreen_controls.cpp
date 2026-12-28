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
    connect(&idle_timer_, &QTimer::timeout, this, &fullscreen_controls::hide_idle_cursor);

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
    connect(&drawer_animation_, &QVariantAnimation::finished, this, [this]()
    {
        if (!drawer_open_)
        {
            drawer_->hide();
        }
    });

    drawer_->setParent(panel_->parentWidget());
    panel_->hide();
    place_controls();
    idle_timer_.start();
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
        case QEvent::MouseButtonPress:
        case QEvent::MouseButtonRelease:
        {
            const auto *mouse = static_cast<QMouseEvent *>(event);
            const QPoint position = mouse->globalPosition().toPoint();
            // 控件显隐会补发位置不变的移动事件，不应唤醒光标。
            if (event->type() == QEvent::MouseMove && position == cursor_position_)
            {
                break;
            }
            cursor_position_ = position;
            window_->unsetCursor();
            idle_timer_.start();
            if (event->type() == QEvent::MouseButtonRelease)
            {
                // 先让进度条和音量条完成拖动，再根据松开位置收起控制栏。
                QTimer::singleShot(0, this, &fullscreen_controls::update_hover);
            }
            else if (mouse->buttons() == Qt::NoButton)
            {
                update_hover();
            }
            break;
        }
        case QEvent::Leave:
            if (watched == window_)
            {
                cursor_position_ = QCursor::pos();
                update_hover();
            }
            break;
        case QEvent::Hide:
        {
            const auto *widget = qobject_cast<QWidget *>(watched);
            if (widget && (widget->windowType() == Qt::Popup || widget->isModal()))
            {
                QTimer::singleShot(0, this, &fullscreen_controls::update_hover);
            }
            break;
        }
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
    if (open)
    {
        drawer_->show();
        drawer_->raise();
    }
}

void fullscreen_controls::update_hover()
{
    if (QApplication::activePopupWidget() || QApplication::activeModalWidget() || QApplication::mouseButtons() != Qt::NoButton)
    {
        return;
    }

    // 面板隐藏后仍保留实际几何范围，进度条和按钮共用同一个触发区域。
    const QPoint cursor = panel_->parentWidget()->mapFromGlobal(cursor_position_);
    const bool bottom = panel_->geometry().contains(cursor);
    if (bottom && panel_->isHidden())
    {
        panel_->show();
        panel_->raise();
    }
    else if (!bottom)
    {
        panel_->hide();
    }

    // 只有从底部唤出的侧栏才能继续悬停，经过隐藏侧栏的位置不会触发它。
    if (drawer_open_)
    {
        drawer_->setVisible(bottom || (drawer_->isVisible() && drawer_->geometry().contains(cursor)));
    }
}

void fullscreen_controls::hide_idle_cursor()
{
    if (panel_->isVisible() || drawer_->isVisible() || QApplication::activePopupWidget() || QApplication::activeModalWidget() ||
        QApplication::mouseButtons() != Qt::NoButton)
    {
        idle_timer_.start();
        return;
    }
    window_->setCursor(Qt::BlankCursor);
}
