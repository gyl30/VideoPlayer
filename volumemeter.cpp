#include <QMouseEvent>
#include <QPainter>

#include "theme.h"
#include "volumemeter.h"

namespace
{
constexpr double k_groove_height = 4.0;
constexpr double k_handle_radius = 5.0;
constexpr double k_hover_radius = 6.5;
}    // namespace

volume_meter::volume_meter(QWidget *parent) : QProgressBar(parent)
{
    setAttribute(Qt::WA_Hover);
    setAutoFillBackground(false);
}

void volume_meter::mousePressEvent(QMouseEvent *event)
{
    if (event->button() == Qt::LeftButton)
    {
        setValueFromPosition(event->pos());
    }
    else
    {
        event->ignore();
    }
}

void volume_meter::mouseMoveEvent(QMouseEvent *event)
{
    if ((event->buttons() & Qt::LeftButton) != 0U)
    {
        setValueFromPosition(event->pos());
    }
}

QRectF volume_meter::groove_rect() const
{
    // 放大滑块时保留两端的余量，悬停和拖动共用同一条刻度。
    constexpr double inset = k_hover_radius + 0.5;
    return {inset, (height() - k_groove_height) / 2.0, qMax(1.0, width() - 2 * inset), k_groove_height};
}

void volume_meter::paintEvent(QPaintEvent * /*event*/)
{
    QPainter painter(this);
    painter.setRenderHint(QPainter::Antialiasing);
    painter.setPen(Qt::NoPen);

    const QRectF groove = groove_rect();
    const theme_colors &colors = current_theme().colors;
    if (colors.slider_border.isValid())
    {
        painter.setPen(colors.slider_border);
    }
    painter.setBrush(colors.slider_groove);
    painter.drawRoundedRect(groove, k_groove_height / 2, k_groove_height / 2);

    const double level = qMin(1.0, static_cast<double>(value()) / k_full_volume);
    QRectF filled = groove;
    filled.setWidth(groove.width() * level);
    const bool boosted = value() > k_full_volume;
    if (value() > 0)
    {
        painter.setBrush(boosted ? colors.warning : colors.slider_fill);
        painter.drawRoundedRect(filled, k_groove_height / 2, k_groove_height / 2);
    }

    const double radius = underMouse() ? k_hover_radius : k_handle_radius;
    painter.setBrush(boosted ? colors.warning : colors.slider_handle);
    painter.drawEllipse(QPointF(filled.right(), groove.center().y()), radius, radius);
}

void volume_meter::wheelEvent(QWheelEvent *event)
{
    const int step = 5;
    int new_value = value();

    if (event->angleDelta().y() > 0)
    {
        new_value += step;
    }
    else if (event->angleDelta().y() < 0)
    {
        new_value -= step;
    }

    change_value(new_value);
    event->accept();
}

void volume_meter::change_value(int value)
{
    const int new_value = qBound(minimum(), value, maximum());
    if (new_value != this->value())
    {
        setValue(new_value);
        emit value_changed(new_value);
    }
}

void volume_meter::setValueFromPosition(const QPoint &pos)
{
    const QRectF groove = groove_rect();
    change_value(qMin(k_full_volume, qRound((pos.x() - groove.left()) / groove.width() * k_full_volume)));
}
