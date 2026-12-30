#ifndef PLAYBACK_HISTORY_H
#define PLAYBACK_HISTORY_H

#include <QList>
#include <QString>

class QSettings;

struct playback_history_item
{
    QString playlist_id;
    QString path;
    QString title;
    int position = 0;
    int duration = 0;
};

// 最近播放在前，已不存在的文件会被跳过。
QList<playback_history_item> load_playback_history(int limit);
void clear_playback_history();
void record_playback_open(QSettings &settings, const QString &playlist_id, const QString &path, int duration);

// 播放位置以秒为单位，0 表示应从头播放。
int load_playback_position(const QString &playlist_id, const QString &path);
void save_playback_position(QSettings &settings, const QString &playlist_id, const QString &path, int duration, int position, bool watched_to_end);
void reset_playback_position(const QString &playlist_id, const QString &path);

#endif
