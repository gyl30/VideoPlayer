#include <QByteArray>
#include <QFile>
#include <QImage>
#include <QPainter>
#include <QSvgRenderer>

static void append(QByteArray& out, const QString& name, int size)
{
    QFile file("icons/" + name + ".svg");
    if (!file.open(QIODevice::ReadOnly))
        qFatal("Cannot open %s", qPrintable(file.fileName()));
    const auto source = file.readAll();
    QSvgRenderer svg(source);
    if (!svg.isValid() || source.contains('\0'))
        qFatal("Invalid SVG %s", qPrintable(file.fileName()));
    QImage image(size, size, QImage::Format_ARGB32_Premultiplied);
    image.fill(Qt::transparent);
    QPainter painter(&image);
    svg.render(&painter);
    painter.end();

    const bool badge = name == "app_icon";
    out.append(source).append('\0').append(static_cast<char>(size)).append(badge ? 4 : 1);
    const auto pixels = image.convertToFormat(badge ? QImage::Format_RGBA8888 : QImage::Format_Alpha8);
    for (int row = 0; row < size; ++row) out.append(reinterpret_cast<const char*>(pixels.constScanLine(row)), size * (badge ? 4 : 1));
}

int main()
{
    QByteArray atlas;
    append(atlas, "app_icon", 22);
    for (const auto& theme : {"", "xp/", "macos/"})
        for (const auto& button : {"minimize", "maximize", "restore", "close"})
            append(atlas, QString(theme) + "title-" + button, QString(theme) == "macos/" ? 10 : 14);
    for (const auto& name : {"music",
                             "video-file",
                             "play",
                             "playlist",
                             "playlist-manage",
                             "playlist-add",
                             "playlist-folder",
                             "playlist-folder-open",
                             "open-media",
                             "stop",
                             "volume-mute",
                             "volume-down",
                             "volume-up",
                             "previous",
                             "next",
                             "more",
                             "fullscreen-enter",
                             "fullscreen-exit"})
        append(atlas, name, 20);
    for (const auto& name : {"play", "pause", "seek-backward-15", "seek-forward-15"}) append(atlas, name, 24);
    QFile output;
    return output.open(stdout, QIODevice::WriteOnly) && output.write(atlas) == atlas.size() ? 0 : 1;
}
