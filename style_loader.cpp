#include "style_loader.h"

#include <QFile>
#include "theme.h"

namespace
{
QString read_text(const QString &path)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly | QIODevice::Text))
    {
        return {};
    }

    return QString::fromUtf8(file.readAll());
}
}    // namespace

QString load_stylesheet_resource(const char *resource_path)
{
    const QString base = read_text(QString::fromUtf8(resource_path));
    const QString &overrides = current_theme().stylesheet;
    return overrides.isEmpty() ? base : base + read_text(overrides);
}

QString load_dialog_stylesheet(const char *resource_path)
{
    return read_text(":/styles/popup_menu.qss") + read_text(":/styles/dialog_controls.qss") + load_stylesheet_resource(resource_path);
}
