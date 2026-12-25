#include <QLabel>
#include <QMouseEvent>
#include <QStyle>
#include <algorithm>
#include "seek_slider.h"
#include "text_format.h"

seek_slider::seek_slider(QWidget *parent) : QSlider(Qt::Horizontal, parent) { setMouseTracking(true); }

void seek_slider::mousePressEvent(QMouseEvent *event)
{
    if (event->button() != Qt::LeftButton)
    {
        QSlider::mousePressEvent(event);
        return;
    }

    setSliderDown(true);
    emit sliderPressed();
    update_slider_position(event);
    event->accept();
}

void seek_slider::mouseMoveEvent(QMouseEvent *event)
{
    show_time_tip(event);
    if (!isSliderDown() || !(event->buttons() & Qt::LeftButton))
    {
        QSlider::mouseMoveEvent(event);
        return;
    }

    update_slider_position(event);
    event->accept();
}

void seek_slider::mouseReleaseEvent(QMouseEvent *event)
{
    if (event->button() != Qt::LeftButton || !isSliderDown())
    {
        QSlider::mouseReleaseEvent(event);
        return;
    }

    update_slider_position(event);
    setValue(sliderPosition());
    setSliderDown(false);
    emit sliderReleased();
    event->accept();
}

void seek_slider::leaveEvent(QEvent *event)
{
    hide_time_tip();
    QSlider::leaveEvent(event);
}

void seek_slider::hideEvent(QHideEvent *event)
{
    hide_time_tip();
    QSlider::hideEvent(event);
}

void seek_slider::changeEvent(QEvent *event)
{
    if (event->type() == QEvent::EnabledChange)
    {
        hide_time_tip();
    }
    QSlider::changeEvent(event);
}

void seek_slider::show_time_tip(const QMouseEvent *event)
{
    if (maximum() <= minimum())
    {
        return;
    }
    // 进出全屏时会换到另一个窗口。
    if (time_tip_ == nullptr || time_tip_->parentWidget() != window())
    {
        delete time_tip_;
        time_tip_ = new QLabel(window());
        time_tip_->setObjectName("seekTimeTip");
        time_tip_->setAttribute(Qt::WA_TransparentForMouseEvents);
    }
    time_tip_->setText(format_time(value_at(event)));
    time_tip_->adjustSize();

    constexpr int gap = 6;
    const QPoint top = mapTo(window(), QPoint(static_cast<int>(event->position().x()), 0));
    const int x = std::clamp(top.x() - time_tip_->width() / 2, 0, std::max(0, window()->width() - time_tip_->width()));
    time_tip_->move(x, top.y() - time_tip_->height() - gap);
    time_tip_->show();
    time_tip_->raise();
}

void seek_slider::hide_time_tip()
{
    if (time_tip_ != nullptr)
    {
        time_tip_->hide();
    }
}

int seek_slider::value_at(const QMouseEvent *event) const
{
    const int x = std::clamp(static_cast<int>(event->position().x()), 0, std::max(width(), 0));
    return QStyle::sliderValueFromPosition(minimum(), maximum(), x, std::max(width(), 1));
}

void seek_slider::update_slider_position(QMouseEvent *event)
{
    const int value = value_at(event);
    setSliderPosition(value);
    emit sliderMoved(value);
}
