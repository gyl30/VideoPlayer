#ifndef STREAM_NAME_H
#define STREAM_NAME_H

#include <QList>
#include <QString>

struct AVCodecParameters;
struct AVStream;

// 用于显示音轨或字幕，也用于在其他影片中找到相同的一条。
struct track_label
{
    // 三字母代码，没有标记时为空。
    QString language;
    // 由语言和标题组成，两者都没有时为空。
    QString name;
};

// 把同一语言的不同代码统一，无法识别的保持原样。
QString normalize_language(const QString &code);
track_label stream_label(const AVStream *stream);
// 优先选名称相同的，其次是语言相同的，都没有时返回 -1。
int find_track(const QList<track_label> &tracks, const track_label &wanted);
int channel_count(const AVCodecParameters *par);

#endif
