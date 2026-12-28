#include <QDir>
#include <QDirIterator>
#include <QFile>
#include <QFileInfo>
#include <QRegularExpression>
#include <QSet>
#include <algorithm>
#include "media_files.h"

namespace
{
// 首个传输流包可能不在文件开头，蓝光和摄像机的每包前还有 4 字节时间。
constexpr int k_transport_probe_size = 4096;

const QStringList &audio_extensions()
{
    static const QStringList extensions = {"mp3", "flac", "wav", "aac", "ogg", "m4a", "opus", "wma", "ape"};
    return extensions;
}

const QStringList &video_extensions()
{
    static const QStringList extensions = {
        "mp4", "mkv", "avi", "mov", "flv", "webm", "m4v", "wmv", "ts", "mts", "m2ts", "mpg", "mpeg", "vob", "3gp", "ogv", "rm", "rmvb"};
    return extensions;
}

bool has_media_extension(const QFileInfo &file_info)
{
    const QString suffix = file_info.suffix().toLower();
    return video_extensions().contains(suffix) || audio_extensions().contains(suffix);
}

// .ts 也是 TypeScript 源码和 Qt 翻译文件的扩展名，按传输流固定间隔的同步字节区分。
bool is_transport_stream(const QString &path)
{
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
    {
        return false;
    }
    const QByteArray head = file.read(k_transport_probe_size);
    for (const int packet_size : {188, 192})
    {
        for (int offset = 0; offset < packet_size && offset + (3 * packet_size) < head.size(); ++offset)
        {
            if (head[offset] == 'G' && head[offset + packet_size] == 'G' && head[offset + (2 * packet_size)] == 'G' &&
                head[offset + (3 * packet_size)] == 'G')
            {
                return true;
            }
        }
    }
    return false;
}

bool is_supported_media_file(const QFileInfo &file_info)
{
    return file_info.isFile() && has_media_extension(file_info) &&
           (file_info.suffix().compare("ts", Qt::CaseInsensitive) != 0 || is_transport_stream(file_info.filePath()));
}
}    // namespace

QString normalize_media_path(const QString &path) { return QFileInfo(path).absoluteFilePath(); }

bool is_audio_file(const QString &path) { return audio_extensions().contains(QFileInfo(path).suffix().toLower()); }

bool is_video_file(const QString &path) { return video_extensions().contains(QFileInfo(path).suffix().toLower()); }

QString media_file_dialog_filter()
{
    const QString video = "*." + video_extensions().join(" *.");
    const QString audio = "*." + audio_extensions().join(" *.");
    return QString("媒体文件 (%1 %2);;视频文件 (%1);;音频文件 (%2);;所有文件 (*)").arg(video, audio);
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
                           return has_media_extension(file_info) || file_info.isDir();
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
    return files;
}
