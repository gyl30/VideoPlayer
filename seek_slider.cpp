#include <QLabel>
#include <QMouseEvent>
#include <QPainter>
#include <QStyle>
#include <algorithm>
#include "seek_slider.h"
#include "text_format.h"
#include "theme.h"

seek_slider::seek_slider(QWidget *parent) : QSlider(Qt::Horizontal, parent) { setMouseTracking(true); }

void seek_slider::set_chapters(const QList<media_chapter> &chapters)
{
    chapters_ = chapters;
    hovered_seconds_ = -1;
    update();
}

void seek_slider::set_loop(std::optional<double> start, std::optional<double> end)
{
    loop_start_ = start;
    loop_end_ = end;
    update();
}

void seek_slider::paintEvent(QPaintEvent *event)
{
    QSlider::paintEvent(event);
    if (maximum() <= 0 || !isEnabled())
    {
        return;
    }

    constexpr int mark_width = 2;
    constexpr int mark_height = 3;
    const auto position = [this](double seconds)
    { return std::clamp(static_cast<int>(seconds / maximum() * width()), 0, std::max(0, width() - mark_width)); };
    QPainter painter(this);
    // 章节标在轨道下方，不与进度混在一起。
    for (const media_chapter &chapter : chapters_)
    {
        if (chapter.start > 0.0)
        {
            painter.fillRect(position(chapter.start), height() - mark_height, mark_width, mark_height, current_theme().colors.icon);
        }
    }
    const QColor loop_color = current_theme().colors.accent;
    if (loop_start_.has_value() && loop_end_.has_value())
    {
        const int left = position(*loop_start_);
        painter.fillRect(left, 0, std::max(mark_width, position(*loop_end_) - left), mark_width, loop_color);
    }
    for (const std::optional<double> &mark : {loop_start_, loop_end_})
    {
        if (mark.has_value())
        {
            painter.fillRect(position(*mark), 0, mark_width, height(), loop_color);
        }
    }
}

void seek_slider::mousePressEvent(QMouseEvent *event)
{
    if (event->button() != Qt::LeftButton)
    {
        QSlider::mousePressEvent(event);
        return;
    }

    setSliderDown(true);
    setSliderPosition(value_at(event));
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

    setSliderPosition(value_at(event));
    event->accept();
}

void seek_slider::mouseReleaseEvent(QMouseEvent *event)
{
    if (event->button() != Qt::LeftButton || !isSliderDown())
    {
        QSlider::mouseReleaseEvent(event);
        return;
    }

    setSliderPosition(value_at(event));
    setValue(sliderPosition());
    setSliderDown(false);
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
    if (event->type() == QEvent::FontChange || event->type() == QEvent::StyleChange)
    {
        hovered_seconds_ = -1;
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
        delete preview_;
        hovered_seconds_ = -1;
        preview_ = new QLabel(window());
        preview_->setObjectName("seekPreview");
        preview_->setAttribute(Qt::WA_TransparentForMouseEvents);
        time_tip_ = new QLabel(window());
        time_tip_->setObjectName("seekTimeTip");
        time_tip_->setTextFormat(Qt::PlainText);
        time_tip_->setAttribute(Qt::WA_TransparentForMouseEvents);
    }
    const int seconds = value_at(event);
    const bool changed = seconds != hovered_seconds_;
    if (changed)
    {
        const auto next = std::find_if(chapters_.cbegin(), chapters_.cend(), [seconds](const media_chapter &chapter) { return chapter.start > seconds; });
        QString text = format_time(seconds);
        if (next != chapters_.cbegin())
        {
            constexpr int max_title_width = 320;
            text += "  " + time_tip_->fontMetrics().elidedText(std::prev(next)->title, Qt::ElideRight, max_title_width);
        }
        time_tip_->setText(text);
        time_tip_->adjustSize();
    }

    constexpr int gap = 6;
    const QPoint top = mapTo(window(), QPoint(static_cast<int>(event->position().x()), 0));
    const int x = std::clamp(top.x() - time_tip_->width() / 2, 0, std::max(0, window()->width() - time_tip_->width()));
    time_tip_->move(x, top.y() - time_tip_->height() - gap);
    time_tip_->show();
    time_tip_->raise();
    // 新画面取到之前先移动旧的，避免闪烁。
    place_preview();
    if (changed)
    {
        hovered_seconds_ = seconds;
        emit time_hovered(seconds);
    }
}

void seek_slider::set_preview(const QImage &image)
{
    if (time_tip_ == nullptr || !time_tip_->isVisible())
    {
        return;
    }
    QPixmap picture = QPixmap::fromImage(image);
    picture.setDevicePixelRatio(devicePixelRatioF());
    preview_->setPixmap(picture);
    preview_->adjustSize();
    preview_->show();
    place_preview();
}

void seek_slider::place_preview()
{
    if (!preview_->isVisible())
    {
        return;
    }
    constexpr int gap = 2;
    const QRect tip = time_tip_->geometry();
    const int x = std::clamp(tip.center().x() - preview_->width() / 2, 0, std::max(0, window()->width() - preview_->width()));
    preview_->move(x, tip.top() - preview_->height() - gap);
    preview_->raise();
}

void seek_slider::hide_time_tip()
{
    if (time_tip_ != nullptr)
    {
        time_tip_->hide();
        preview_->hide();
        hovered_seconds_ = -1;
    }
}

int seek_slider::value_at(const QMouseEvent *event) const
{
    const int x = std::clamp(static_cast<int>(event->position().x()), 0, std::max(width(), 0));
    return QStyle::sliderValueFromPosition(minimum(), maximum(), x, std::max(width(), 1));
}
