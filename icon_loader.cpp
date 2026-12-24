#include <QFile>
#include <QIconEngine>
#include <QPainter>
#include <QPixmap>
#include <QSvgRenderer>
#include <map>
#include <memory>
#include <utility>
#include "icon_loader.h"

namespace
{
constexpr double k_disabled_opacity = 0.32;

struct themed_icon
{
    QSvgRenderer *renderer = nullptr;
    bool colored = false;
};

// 占位图标只在创建时绘制一次，始终使用公共图标，不随主题变化。
themed_icon find_icon(const QString &name, icon_color color)
{
    static std::map<QString, std::unique_ptr<QSvgRenderer>> renderers;
    const theme &active = current_theme();
    QString path = ":/icons/" + name;
    bool colored = false;
    if (!active.icon_directory.isEmpty() && color != &theme_colors::placeholder)
    {
        const QString themed_path = ":/icons/" + active.icon_directory + "/" + name;
        if (QFile::exists(themed_path))
        {
            path = themed_path;
            colored = active.colored_icons;
        }
    }
    auto &renderer = renderers[path];
    if (renderer == nullptr)
    {
        renderer = std::make_unique<QSvgRenderer>(path);
    }
    return {renderer.get(), colored};
}

void tint(QPixmap &image, const QColor &color)
{
    QPainter painter(&image);
    painter.setCompositionMode(QPainter::CompositionMode_SourceIn);
    painter.fillRect(image.rect(), color);
}

class themed_icon_engine : public QIconEngine
{
   public:
    themed_icon_engine(QString name, icon_color color, icon_color checked_color)
        : name_(std::move(name)), color_(color), checked_color_(checked_color)
    {
    }

    void paint(QPainter *painter, const QRect &rect, QIcon::Mode mode, QIcon::State state) override
    {
        const double ratio = painter->device()->devicePixelRatioF();
        QPixmap image = pixmap(rect.size() * ratio, mode, state);
        image.setDevicePixelRatio(ratio);
        painter->drawPixmap(rect, image);
    }

    // 绘制时才读取当前主题，已创建的图标在切换主题后随之改变。
    QPixmap pixmap(const QSize &size, QIcon::Mode mode, QIcon::State state) override
    {
        const auto [renderer, colored] = find_icon(name_, color_);
        QPixmap shape(size);
        shape.fill(Qt::transparent);
        {
            QPainter painter(&shape);
            renderer->render(&painter);
        }

        const theme_colors &colors = current_theme().colors;
        const icon_color role = state == QIcon::On ? checked_color_ : color_;
        const bool selected = mode == QIcon::Selected && colors.selected_icon.isValid();
        QPixmap image(size);
        image.fill(Qt::transparent);
        QPainter painter(&image);
        if (mode == QIcon::Disabled)
        {
            painter.setOpacity(k_disabled_opacity);
        }
        if (role == &theme_colors::icon && !colored && !selected && colors.icon_highlight.isValid())
        {
            QPixmap highlight = shape;
            tint(highlight, colors.icon_highlight);
            painter.drawPixmap(QPointF(0.0, size.height() / k_icon_grid), highlight);
        }
        if (!colored)
        {
            tint(shape, selected ? colors.selected_icon : colors.*role);
        }
        painter.drawPixmap(0, 0, shape);
        return image;
    }

    [[nodiscard]] QIconEngine *clone() const override { return new themed_icon_engine(*this); }

   private:
    static constexpr double k_icon_grid = 20.0;
    QString name_;
    icon_color color_;
    icon_color checked_color_;
};
}    // namespace

QIcon load_icon(const QString &name, icon_color color) { return QIcon(new themed_icon_engine(name, color, color)); }

QIcon load_checkable_icon(const QString &name) { return QIcon(new themed_icon_engine(name, &theme_colors::icon, &theme_colors::checked_icon)); }
