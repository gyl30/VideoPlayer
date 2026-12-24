#ifndef MEDIA_FILES_H
#define MEDIA_FILES_H

#include <QList>
#include <QString>
#include <QStringList>
#include <QUrl>

QString normalize_media_path(const QString &path);
QString media_file_dialog_filter();
// 按扩展名判断，不打开文件。
bool is_audio_file(const QString &path);
// 拖放悬停时的快速判断，不查看目录内容。
bool may_contain_media(const QList<QUrl> &urls);
QStringList collect_media_files_from_directory(const QString &directory_path);
// 展开目录并去掉重复项和不支持的文件。
QStringList local_media_files_from_urls(const QList<QUrl> &urls);

#endif
