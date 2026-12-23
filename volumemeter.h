#ifndef VOLUMEMETER_H
#define VOLUMEMETER_H

#include <QMouseEvent>
#include <QProgressBar>
#include <QRectF>
#include <QWheelEvent>

class volume_meter : public QProgressBar
{
    Q_OBJECT

   public:
    explicit volume_meter(QWidget *parent = nullptr);

    void change_value(int value);

   signals:
    void value_changed(int value);

   protected:
    void mousePressEvent(QMouseEvent *event) override;
    void mouseMoveEvent(QMouseEvent *event) override;
    void paintEvent(QPaintEvent *event) override;
    void wheelEvent(QWheelEvent *event) override;

   private:
    [[nodiscard]] QRectF groove_rect() const;
    void setValueFromPosition(const QPoint &pos);
};

#endif
