#include <QApplication>
#include <QCursor>
#include <QHBoxLayout>
#include <QIcon>
#include <QMouseEvent>
#include <QWidget>
#include <algorithm>
#include <cmath>
#include "fullscreen_controls.h"

namespace
{
constexpr int k_idle_timeout_ms = 3000;
constexpr int k_hide_delay_ms = 2000;
constexpr int k_edge_margin = 6;
constexpr int k_drawer_animation_ms = 160;
}    // namespace

fullscreen_controls::fullscreen_controls(QWidget *window, QWidget *panel, QWidget *drawer, int drawer_width)
    : window_(window), panel_(panel), drawer_(drawer), drawer_width_(drawer_width), cursor_position_(QCursor::pos()),
      control_tip_(window), volume_hint_(window)
{
    control_tip_.setObjectName("fullscreenButtonTip");
    control_tip_.setAttribute(Qt::WA_TransparentForMouseEvents);
    control_tip_.setTextFormat(Qt::PlainText);
    control_tip_.hide();
    tip_timer_.setSingleShot(true);
    connect(&tip_timer_, &QTimer::timeout, &control_tip_, &QWidget::hide);

    volume_hint_.setObjectName("fullscreenVolumeHint");
    volume_hint_.setAttribute(Qt::WA_TransparentForMouseEvents);
    volume_hint_.hide();
    auto *layout = new QHBoxLayout(&volume_hint_);
    layout->setContentsMargins(13, 8, 13, 8);
    layout->setSpacing(8);
    layout->addWidget(&volume_icon_);
    layout->addWidget(&volume_text_);
    volume_timer_.setSingleShot(true);
    volume_timer_.setInterval(1100);
    connect(&volume_timer_, &QTimer::timeout, &volume_hint_, &QWidget::hide);

    idle_timer_.setSingleShot(true);
    idle_timer_.setInterval(k_idle_timeout_ms);
    connect(&idle_timer_, &QTimer::timeout, this, &fullscreen_controls::hide_idle_cursor);

    hide_timer_.setSingleShot(true);
    hide_timer_.setInterval(k_hide_delay_ms);
    connect(&hide_timer_, &QTimer::timeout, this, [this]() { update_hover(false); });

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
    // 在应用层观察窗口的原始鼠标移动和子控件的鼠标按键事件。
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
            // Qt 将移动事件转发给子控件时，全局坐标可能变为 (-1, -1)。
            if (!watched->isWindowType())
            {
                break;
            }
            [[fallthrough]];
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
                QTimer::singleShot(0, this, [this]() { update_hover(); });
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
            if (watched == panel_)
            {
                hide_control_tip();
            }
            const auto *widget = qobject_cast<QWidget *>(watched);
            if (widget && (widget->windowType() == Qt::Popup || widget->isModal()))
            {
                QTimer::singleShot(0, this, [this]() { update_hover(); });
            }
            break;
        }
        default:
            break;
    }
    return QObject::eventFilter(watched, event);
}

void fullscreen_controls::show_control_tip(const QWidget *control)
{
    if (control->toolTip().isEmpty())
    {
        return;
    }
    // 屏幕下沿的原生提示框可能反向覆盖按钮，循环触发进入和离开事件。
    control_tip_.setText(control->toolTip());
    control_tip_.adjustSize();
    constexpr int gap = 6;
    const int center = control->mapTo(window_, control->rect().center()).x();
    const int x = std::clamp(center - control_tip_.width() / 2, gap, std::max(gap, window_->width() - control_tip_.width() - gap));
    const int y = panel_->mapTo(window_, QPoint()).y() - control_tip_.height() - gap;
    control_tip_.move(x, std::max(0, y));
    control_tip_.show();
    control_tip_.raise();
    tip_timer_.start(control->toolTipDuration());
}

void fullscreen_controls::hide_control_tip()
{
    tip_timer_.stop();
    control_tip_.hide();
}

void fullscreen_controls::show_volume_hint(const QIcon &icon, const QString &text, bool align_right)
{
    if (panel_->isVisible())
    {
        return;
    }
    constexpr int margin = 16;
    volume_icon_.setPixmap(icon.pixmap(QSize(22, 22), window_->devicePixelRatioF()));
    volume_text_.setText(text);
    volume_hint_.setAccessibleName(text);
    volume_hint_.adjustSize();
    volume_hint_.move(align_right ? window_->width() - volume_hint_.width() - margin : margin, margin);
    volume_hint_.show();
    volume_hint_.raise();
    volume_timer_.start();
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

void fullscreen_controls::update_hover(bool allow_delay)
{
    if (QApplication::activePopupWidget() || QApplication::activeModalWidget() || QApplication::mouseButtons() != Qt::NoButton)
    {
        return;
    }

    // 面板隐藏后仍保留实际几何范围，进度条和按钮共用同一个触发区域。
    const QPoint cursor = panel_->parentWidget()->mapFromGlobal(cursor_position_);
    const QRect bounds = panel_->geometry();
    const bool bottom = bounds.contains(cursor);
    // 只容忍已显示的底栏上沿附近的抖动，沿边移动不延长等待时间。
    if (allow_delay && !bottom && panel_->isVisible() && bounds.adjusted(0, -k_edge_margin, 0, 0).contains(cursor))
    {
        if (!hide_timer_.isActive())
        {
            hide_timer_.start();
        }
        return;
    }
    hide_timer_.stop();
    if (bottom && panel_->isHidden())
    {
        volume_hint_.hide();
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
