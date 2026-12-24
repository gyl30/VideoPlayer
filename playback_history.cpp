#include <QDateTime>
#include <QFileInfo>
#include <QUrl>
#include "app_settings.h"
#include "media_files.h"
#include "playback_history.h"

namespace
{
constexpr int k_playback_history_limit = 100;

QString encoded_path(const QString &path) { return QString::fromLatin1(QUrl::toPercentEncoding(normalize_media_path(path))); }

QString legacy_position_key(const QString &path) { return "playback/positions/" + encoded_path(path); }

QString position_key(const QString &playlist_id, const QString &path)
{
    if (playlist_id.isEmpty())
    {
        return legacy_position_key(path);
    }
    return QStringLiteral("playback/by_playlist/%1/positions/%2").arg(playlist_id, encoded_path(path));
}

QString history_group(const QString &path) { return "history/items/" + encoded_path(path); }

void write_history_entry(QSettings &settings, const QString &playlist_id, const QString &path, int duration)
{
    const QString group = history_group(path);
    settings.setValue(group + "/playlist_id", playlist_id);
    settings.setValue(group + "/path", normalize_media_path(path));
    settings.setValue(group + "/title", QFileInfo(path).fileName());
    settings.setValue(group + "/duration", duration);
    settings.setValue(group + "/last_played_at", QDateTime::currentDateTime().toString(Qt::ISODate));
}
}    // namespace

QList<playback_history_item> load_playback_history(int limit)
{
    const QSettings settings = open_settings();
    QList<playback_history_item> items;
    for (const QString &path : settings.value("history/order").toStringList())
    {
        if (items.size() >= limit)
        {
            break;
        }

        const QString group = history_group(path);
        playback_history_item item;
        item.playlist_id = settings.value(group + "/playlist_id").toString();
        item.path = settings.value(group + "/path", path).toString();
        item.title = settings.value(group + "/title").toString();
        item.position = settings.value(group + "/position", 0).toInt();
        item.duration = settings.value(group + "/duration", 0).toInt();
        if (item.path.isEmpty() || !QFileInfo::exists(item.path))
        {
            continue;
        }
        if (item.title.isEmpty())
        {
            item.title = QFileInfo(item.path).fileName();
        }
        items.append(std::move(item));
    }
    return items;
}

void clear_playback_history()
{
    QSettings settings = open_settings();
    settings.beginGroup("playback/by_playlist");
    const QStringList playlist_ids = settings.childGroups();
    settings.endGroup();
    for (const QString &path : settings.value("history/order").toStringList())
    {
        settings.remove(history_group(path));
        settings.remove(legacy_position_key(path));
        for (const QString &playlist_id : playlist_ids)
        {
            settings.remove(position_key(playlist_id, path));
        }
    }
    settings.remove("history/order");
}

void record_playback_open(const QString &playlist_id, const QString &path, int duration)
{
    QSettings settings = open_settings();
    const QString normalized_path = normalize_media_path(path);
    QStringList order = settings.value("history/order").toStringList();
    order.removeAll(normalized_path);
    order.prepend(normalized_path);
    while (order.size() > k_playback_history_limit)
    {
        settings.remove(history_group(order.takeLast()));
    }
    settings.setValue("history/order", order);
    write_history_entry(settings, playlist_id, path, duration);
}

int load_playback_position(const QString &playlist_id, const QString &path)
{
    const QSettings settings = open_settings();
    // 记录为 0 表示应从头播放，只有完全没有记录时才沿用旧版全局记录。
    const QVariant legacy_position = settings.value(legacy_position_key(path), 0);
    return settings.value(position_key(playlist_id, path), legacy_position).toInt();
}

void save_playback_position(const QString &playlist_id, const QString &path, int duration, int position, bool watched_to_end)
{
    QSettings settings = open_settings();
    if (watched_to_end)
    {
        settings.remove(legacy_position_key(path));
    }
    settings.setValue(position_key(playlist_id, path), position);
    write_history_entry(settings, playlist_id, path, duration);
    settings.setValue(history_group(path) + "/position", position);
}

void reset_playback_position(const QString &playlist_id, const QString &path)
{
    QSettings settings = open_settings();
    settings.setValue(position_key(playlist_id, path), 0);
    settings.setValue(legacy_position_key(path), 0);
    settings.setValue(history_group(path) + "/position", 0);
}
