#include <QDir>
#include <QFileInfo>
#include <QFileOpenEvent>
#include "launch_request.h"
#include "log.h"

namespace
{
QString argument_path(const QString &argument, const QString &working_directory)
{
    if (!argument.startsWith("file:", Qt::CaseInsensitive))
    {
        return QDir::cleanPath(QDir(working_directory).absoluteFilePath(argument));
    }

    QUrl url(argument);
    // 部分文件管理器会写成 file://localhost/，Qt 会把主机名当作网络共享。
    if (url.host() == "localhost")
    {
        url.setHost(QString());
    }
    return url.toLocalFile();
}
}    // namespace

QList<QUrl> parse_launch_arguments(const QStringList &arguments, const QString &working_directory)
{
    QList<QUrl> urls;
    for (const QString &argument : arguments)
    {
        const QString path = argument.isEmpty() ? QString() : argument_path(argument, working_directory);
        const QFileInfo file_info(path);
        if (!QDir::isAbsolutePath(path) || (!file_info.isFile() && !file_info.isDir()))
        {
            LOG_WARN("ignored launch argument {}", argument.toStdString());
            continue;
        }
        urls.append(QUrl::fromLocalFile(path));
    }
    return urls;
}

QByteArray encode_launch_urls(const QList<QUrl> &urls)
{
    QByteArrayList lines;
    for (const QUrl &url : urls)
    {
        lines.append(url.toEncoded());
    }
    return lines.join('\n');
}

std::optional<QList<QUrl>> decode_launch_urls(const QByteArray &payload)
{
    QList<QUrl> urls;
    if (payload.isEmpty())
    {
        return urls;
    }

    for (const QByteArray &line : payload.split('\n'))
    {
        const QUrl url = QUrl::fromEncoded(line, QUrl::StrictMode);
        const QString path = url.toLocalFile();
        if (!url.isValid() || !QDir::isAbsolutePath(path) || path.contains(QChar::Null))
        {
            return std::nullopt;
        }
        urls.append(url);
    }
    return urls;
}

bool file_open_filter::eventFilter(QObject *watched, QEvent *event)
{
    if (event->type() != QEvent::FileOpen)
    {
        return QObject::eventFilter(watched, event);
    }

    const QUrl url = static_cast<QFileOpenEvent *>(event)->url();
    const QList<QUrl> urls = parse_launch_arguments({url.toString(QUrl::FullyEncoded)}, QDir::currentPath());
    if (!urls.isEmpty())
    {
        emit media_requested(urls);
    }
    return true;
}
