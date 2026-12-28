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
bool is_video_file(const QString &path);
// 拖放悬停时的快速判断，不查看目录内容。
bool may_contain_media(const QList<QUrl> &urls);
struct subtitle_file
{
    QString path;
    // 去掉与媒体文件相同的部分，如 srt、zh.ass。
    QString name;
    // 名称中的语言标记，没有时为空。
    QString language;
};

// 与媒体文件同目录同名的字幕，名称中可带语言标记，完全同名的排在前面。
QList<subtitle_file> find_subtitle_files(const QString &media_path);
bool is_subtitle_file(const QString &path);
QString subtitle_file_dialog_filter();
// 拖入的内容中首个字幕文件，没有时为空。
QString subtitle_file_from_urls(const QList<QUrl> &urls);
QStringList collect_media_files_from_directory(const QString &directory_path);
// 展开目录并去掉不支持的文件，结果可能有重复。
QStringList local_media_files_from_urls(const QList<QUrl> &urls);

#endif
