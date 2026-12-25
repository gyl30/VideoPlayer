#include <QStringList>
#include <algorithm>
#include <iterator>
#include "stream_name.h"

extern "C"
{
#include <libavformat/avformat.h>
}

namespace
{
struct language
{
    // 首个为统一使用的代码。
    const char *codes;
    const char *name;
};

const language *find_language(const QString &code)
{
    static const language languages[] = {{"chi zho zh", "中文"},
                                         {"eng en", "英语"},
                                         {"jpn ja", "日语"},
                                         {"kor ko", "韩语"},
                                         {"fre fra fr", "法语"},
                                         {"ger deu de", "德语"},
                                         {"spa es", "西班牙语"},
                                         {"por pt", "葡萄牙语"},
                                         {"ita it", "意大利语"},
                                         {"rus ru", "俄语"},
                                         {"ara ar", "阿拉伯语"},
                                         {"tha th", "泰语"},
                                         {"vie vi", "越南语"}};
    const auto found = std::find_if(
        std::cbegin(languages), std::cend(languages), [&code](const language &item) { return QString(item.codes).split(' ').contains(code); });
    return found != std::cend(languages) ? found : nullptr;
}
}    // namespace

QString normalize_language(const QString &code)
{
    const QString lower = code.toLower();
    if (lower == "und")
    {
        return {};
    }
    const language *known = find_language(lower);
    return known != nullptr ? QString(known->codes).section(' ', 0, 0) : lower;
}

track_label stream_label(const AVStream *stream)
{
    const auto tag = [stream](const char *key)
    {
        const AVDictionaryEntry *entry = av_dict_get(stream->metadata, key, nullptr, 0);
        return entry != nullptr ? QString::fromUtf8(entry->value).simplified() : QString();
    };
    const QString code = normalize_language(tag("language"));
    const language *known = find_language(code);
    QStringList parts{known != nullptr ? QString(known->name) : code, tag("title")};
    parts.removeAll(QString());
    return {code, parts.join(' ')};
}

int find_track(const QList<track_label> &tracks, const track_label &wanted)
{
    int same_language = -1;
    for (int index = 0; index < static_cast<int>(tracks.size()); ++index)
    {
        if (!wanted.name.isEmpty() && tracks[index].name == wanted.name)
        {
            return index;
        }
        if (same_language < 0 && !wanted.language.isEmpty() && tracks[index].language == wanted.language)
        {
            same_language = index;
        }
    }
    return same_language;
}

int channel_count(const AVCodecParameters *par)
{
#if LIBAVCODEC_VERSION_MAJOR >= 59
    return par->ch_layout.nb_channels;
#else
    return par->channels;
#endif
}
