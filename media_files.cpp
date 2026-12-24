#include <QDir>
#include <QDirIterator>
#include <QFileInfo>
#include <QSet>
#include <algorithm>
#include "media_files.h"

namespace
{
const QSet<QString> &audio_extensions()
{
    static const QSet<QString> extensions = {"mp3", "flac", "wav", "aac", "ogg", "m4a", "opus"};
    return extensions;
}

const QSet<QString> &supported_media_extensions()
{
    static const QSet<QString> extensions = QSet<QString>{"mp4", "mkv", "avi", "mov", "flv", "webm"} | audio_extensions();
    return extensions;
}

bool is_supported_media_file(const QFileInfo &file_info)
{
    return file_info.isFile() && supported_media_extensions().contains(file_info.suffix().toLower());
}
}    // namespace

QString normalize_media_path(const QString &path) { return QFileInfo(path).absoluteFilePath(); }

bool is_audio_file(const QString &path) { return audio_extensions().contains(QFileInfo(path).suffix().toLower()); }

QString media_file_dialog_filter()
{
    return QStringLiteral(
        "媒体文件 (*.mp4 *.mkv *.avi *.mov *.flv *.webm *.mp3 *.flac *.wav *.aac *.ogg *.m4a *.opus);;"
        "视频文件 (*.mp4 *.mkv *.avi *.mov *.flv *.webm);;"
        "音频文件 (*.mp3 *.flac *.wav *.aac *.ogg *.m4a *.opus);;"
        "所有文件 (*)");
}

bool may_contain_media(const QList<QUrl> &urls)
{
    return std::any_of(urls.cbegin(),
                       urls.cend(),
                       [](const QUrl &url)
                       {
                           if (!url.isLocalFile())
                           {
                               return false;
                           }
                           const QFileInfo file_info(url.toLocalFile());
                           return supported_media_extensions().contains(file_info.suffix().toLower()) || file_info.isDir();
                       });
}

QStringList collect_media_files_from_directory(const QString &directory_path)
{
    QStringList files;
    QDirIterator iterator(directory_path, QDir::Files | QDir::NoSymLinks, QDirIterator::Subdirectories);
    while (iterator.hasNext())
    {
        const QString next_path = iterator.next();
        const QFileInfo file_info(next_path);
        if (!is_supported_media_file(file_info))
        {
            continue;
        }

        files.append(file_info.absoluteFilePath());
    }

    std::sort(files.begin(),
              files.end(),
              [](const QString &lhs, const QString &rhs)
              {
                  const int name_compare = QString::localeAwareCompare(QFileInfo(lhs).fileName(), QFileInfo(rhs).fileName());
                  if (name_compare != 0)
                  {
                      return name_compare < 0;
                  }

                  return QString::localeAwareCompare(lhs, rhs) < 0;
              });
    return files;
}

QStringList local_media_files_from_urls(const QList<QUrl> &urls)
{
    QStringList files;
    for (const QUrl &url : urls)
    {
        const QFileInfo file_info(url.toLocalFile());
        if (!url.isLocalFile())
        {
            continue;
        }
        if (file_info.isDir())
        {
            files.append(collect_media_files_from_directory(file_info.absoluteFilePath()));
        }
        else if (is_supported_media_file(file_info))
        {
            files.append(file_info.absoluteFilePath());
        }
    }
    files.removeDuplicates();
    return files;
}
