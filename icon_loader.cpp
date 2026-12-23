#include <QIconEngine>
#include <QPainter>
#include <QPixmap>
#include <QSvgRenderer>
#include <memory>
#include "icon_loader.h"

namespace
{
constexpr float k_disabled_opacity = 0.32F;

class tinted_icon_engine : public QIconEngine
{
   public:
    tinted_icon_engine(const QString &path, const QColor &color, const QColor &checked_color)
        : renderer_(std::make_shared<QSvgRenderer>(path)), color_(color), checked_color_(checked_color)
    {
    }

    void paint(QPainter *painter, const QRect &rect, QIcon::Mode mode, QIcon::State state) override
    {
        const double ratio = painter->device()->devicePixelRatioF();
        QPixmap image = pixmap(rect.size() * ratio, mode, state);
        image.setDevicePixelRatio(ratio);
        painter->drawPixmap(rect, image);
    }

    QPixmap pixmap(const QSize &size, QIcon::Mode mode, QIcon::State state) override
    {
        QPixmap image(size);
        image.fill(Qt::transparent);
        QPainter painter(&image);
        renderer_->render(&painter);
        painter.setCompositionMode(QPainter::CompositionMode_SourceIn);
        QColor color = state == QIcon::On ? checked_color_ : color_;
        if (mode == QIcon::Disabled)
        {
            color.setAlphaF(k_disabled_opacity);
        }
        painter.fillRect(image.rect(), color);
        return image;
    }

    [[nodiscard]] QIconEngine *clone() const override { return new tinted_icon_engine(*this); }

   private:
    std::shared_ptr<QSvgRenderer> renderer_;
    QColor color_;
    QColor checked_color_;
};
}    // namespace

QIcon load_icon(const QString &path, const QColor &color) { return QIcon(new tinted_icon_engine(path, color, color)); }

QIcon load_checkable_icon(const QString &path) { return QIcon(new tinted_icon_engine(path, k_icon_color, k_accent_color)); }
