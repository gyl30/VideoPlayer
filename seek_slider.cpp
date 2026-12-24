#include <QMouseEvent>
#include <QStyle>
#include <algorithm>
#include "seek_slider.h"

seek_slider::seek_slider(QWidget *parent) : QSlider(Qt::Horizontal, parent) {}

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

void seek_slider::update_slider_position(QMouseEvent *event)
{
    const int x = std::clamp(static_cast<int>(event->position().x()), 0, std::max(width(), 0));
    const int value = QStyle::sliderValueFromPosition(minimum(), maximum(), x, std::max(width(), 1));
    setSliderPosition(value);
    emit sliderMoved(value);
}
