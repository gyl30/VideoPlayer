#include <QDir>
#include <QDirIterator>
#include <QFileInfo>
#include <QRegularExpression>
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

QList<subtitle_file> find_subtitle_files(const QString &media_path)
{
    const QFileInfo media(media_path);
    const QString prefix = media.completeBaseName() + '.';
    // 语言标记不含数字，否则“影片.mp4”会用上“影片.2.srt”这类其他分集的字幕。
    static const QRegularExpression pattern(R"(^(?:[^\d.]{1,20}\.)?(?:srt|ass|ssa)$)", QRegularExpression::CaseInsensitiveOption);
    QList<subtitle_file> files;
    for (const QFileInfo &file : media.dir().entryInfoList(QDir::Files, QDir::Name))
    {
        const QString name = file.fileName().mid(prefix.size());
        if (file.fileName().startsWith(prefix) && pattern.match(name).hasMatch())
        {
            files.append({file.absoluteFilePath(), name, name.contains('.') ? name.section('.', 0, 0) : QString()});
        }
    }
    std::stable_sort(files.begin(),
                     files.end(),
                     [](const subtitle_file &lhs, const subtitle_file &rhs) { return lhs.language.isEmpty() && !rhs.language.isEmpty(); });
    return files;
}

bool is_subtitle_file(const QString &path)
{
    static const QSet<QString> extensions = {"srt", "ass", "ssa"};
    return extensions.contains(QFileInfo(path).suffix().toLower());
}

QString subtitle_file_dialog_filter() { return QStringLiteral("字幕文件 (*.srt *.ass *.ssa)"); }

QString subtitle_file_from_urls(const QList<QUrl> &urls)
{
    const auto found =
        std::find_if(urls.cbegin(), urls.cend(), [](const QUrl &url) { return url.isLocalFile() && is_subtitle_file(url.toLocalFile()); });
    return found != urls.cend() ? found->toLocalFile() : QString();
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
