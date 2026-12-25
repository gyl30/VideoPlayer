#include <QStringList>
#include "stream_name.h"

extern "C"
{
#include <libavformat/avformat.h>
}

namespace
{
QString language_name(const QString &code)
{
    static const struct
    {
        const char *codes;
        const char *name;
    } languages[] = {{"chi zho zh", "中文"},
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
    if (code.isEmpty() || code == "und")
    {
        return {};
    }
    for (const auto &language : languages)
    {
        if (QString(language.codes).split(' ').contains(code))
        {
            return language.name;
        }
    }
    return code;
}
}    // namespace

QString stream_name(const AVStream *stream, const QString &fallback_name)
{
    const auto tag = [stream](const char *key)
    {
        const AVDictionaryEntry *entry = av_dict_get(stream->metadata, key, nullptr, 0);
        return entry != nullptr ? QString::fromUtf8(entry->value).simplified() : QString();
    };
    QStringList parts{language_name(tag("language").toLower()), tag("title")};
    parts.removeAll(QString());
    return parts.isEmpty() ? fallback_name : parts.join(' ');
}

int channel_count(const AVCodecParameters *par)
{
#if LIBAVCODEC_VERSION_MAJOR >= 59
    return par->ch_layout.nb_channels;
#else
    return par->channels;
#endif
}
