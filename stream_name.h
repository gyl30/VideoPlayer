#ifndef STREAM_NAME_H
#define STREAM_NAME_H

#include <QString>

struct AVCodecParameters;
struct AVStream;

// 由语言和标题组成的名称，两者都没有时使用备用名称。
QString stream_name(const AVStream *stream, const QString &fallback_name);
int channel_count(const AVCodecParameters *par);

#endif
