#ifndef LAUNCH_REQUEST_H
#define LAUNCH_REQUEST_H

#include <QByteArray>
#include <QList>
#include <QObject>
#include <QString>
#include <QStringList>
#include <QUrl>
#include <optional>

// 将命令行参数解析为本地文件或目录的绝对 URL，忽略不存在的路径。
QList<QUrl> parse_launch_arguments(const QStringList &arguments, const QString &working_directory);

QByteArray encode_launch_urls(const QList<QUrl> &urls);
// 任意一行不是绝对路径的 file URL 时整体判为无效。
std::optional<QList<QUrl>> decode_launch_urls(const QByteArray &payload);

// macOS 通过 QFileOpenEvent 而不是命令行传递要打开的文件。
class file_open_filter : public QObject
{
    Q_OBJECT

   public:
    using QObject::QObject;

    bool eventFilter(QObject *watched, QEvent *event) override;

   signals:
    void media_requested(const QList<QUrl> &urls);
};

#endif
