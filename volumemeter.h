#ifndef VOLUMEMETER_H
#define VOLUMEMETER_H

#include <QColor>
#include <QMouseEvent>
#include <QProgressBar>
#include <QWheelEvent>

class volume_meter : public QProgressBar
{
    Q_OBJECT
    Q_PROPERTY(QColor barColor READ getBarColor WRITE setBarColor)

   public:
    explicit volume_meter(QWidget *parent = nullptr);

    [[nodiscard]] QColor getBarColor() const { return bar_color_; }
    void setBarColor(const QColor &color)
    {
        bar_color_ = color;
        update();
    }
    void change_value(int value);

   signals:
    void value_changed(int value);

   protected:
    void mousePressEvent(QMouseEvent *event) override;
    void mouseMoveEvent(QMouseEvent *event) override;
    void paintEvent(QPaintEvent *event) override;
    void wheelEvent(QWheelEvent *event) override;

   private:
    void setValueFromPosition(const QPoint &pos);
    QColor bar_color_ = QColor("#71E848");
};

#endif
