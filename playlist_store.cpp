#include <algorithm>
#include <QUuid>
#include "path_set.h"
#include "playlist_store.h"

namespace
{
QString normalize_playlist_name(const QString &name)
{
    const QString trimmed = name.trimmed();
    if (!trimmed.isEmpty())
    {
        return trimmed;
    }
    return playlist_store::default_playlist_name();
}

// 没有当前项时为 -1，越界的值收回到有效范围。
int load_current_row(const QSettings &settings, const QString &key, const QStringList &paths)
{
    return std::clamp(settings.value(key, -1).toInt(), -1, static_cast<int>(paths.size()) - 1);
}

QList<int> normalize_rows(const QList<int> &rows, int max_size)
{
    QList<int> normalized = rows;
    std::sort(normalized.begin(), normalized.end());
    normalized.erase(std::unique(normalized.begin(), normalized.end()), normalized.end());

    normalized.removeIf([max_size](int row) { return row < 0 || row >= max_size; });
    return normalized;
}
}  // namespace

void playlist_store::load(QSettings &settings)
{
    playlists_.clear();
    active_playlist_id_.clear();

    settings.beginGroup("playlists");
    const QStringList order = settings.value("order").toStringList();
    active_playlist_id_ = settings.value("active").toString();

    for (const QString &id : order)
    {
        if (id.isEmpty())
        {
            continue;
        }

        settings.beginGroup(id);
        playlist_entry entry;
        entry.id = id;
        entry.name = normalize_playlist_name(settings.value("name").toString());
        entry.paths = settings.value("paths").toStringList();
        entry.current_row = load_current_row(settings, "current_row", entry.paths);
        entry.collapsed = settings.value("collapsed", false).toBool();
        settings.endGroup();
        playlists_.append(std::move(entry));
    }
    settings.endGroup();

    if (playlists_.isEmpty())
    {
        playlist_entry migrated_entry;
        migrated_entry.id = create_playlist_id();
        migrated_entry.name = default_playlist_name();
        migrated_entry.paths = settings.value("playlist/paths").toStringList();
        migrated_entry.current_row = load_current_row(settings, "playlist/currentRow", migrated_entry.paths);
        playlists_.append(std::move(migrated_entry));
    }

    ensure_default_playlist();

    if (find_index_by_id(active_playlist_id_) < 0)
    {
        active_playlist_id_ = playlists_.front().id;
    }
}

void playlist_store::save(QSettings &settings) const
{
    settings.beginGroup("playlists");
    settings.remove("");

    QStringList order;
    for (const playlist_entry &entry : playlists_)
    {
        order.append(entry.id);
        settings.beginGroup(entry.id);
        settings.setValue("name", entry.name);
        settings.setValue("paths", entry.paths);
        settings.setValue("current_row", entry.current_row);
        settings.setValue("collapsed", entry.collapsed);
        settings.endGroup();
    }

    settings.setValue("order", order);
    settings.setValue("active", active_playlist_id_);
    settings.endGroup();
}

void playlist_store::ensure_default_playlist()
{
    if (!playlists_.isEmpty())
    {
        return;
    }

    playlist_entry entry;
    entry.id = create_playlist_id();
    entry.name = default_playlist_name();
    playlists_.append(std::move(entry));
    active_playlist_id_ = playlists_.front().id;
}

const QList<playlist_entry> &playlist_store::playlists() const { return playlists_; }

int playlist_store::playlist_count() const { return static_cast<int>(playlists_.size()); }

QString playlist_store::active_playlist_id() const { return active_playlist_id_; }

int playlist_store::active_index() const { return find_index_by_id(active_playlist_id_); }

const playlist_entry *playlist_store::active_playlist() const
{
    const int index = active_index();
    if (index < 0)
    {
        return nullptr;
    }
    return &playlists_[index];
}

const playlist_entry *playlist_store::playlist_by_id(const QString &id) const
{
    const int index = find_index_by_id(id);
    if (index < 0)
    {
        return nullptr;
    }
    return &playlists_[index];
}

int playlist_store::current_row(const QString &id) const
{
    const playlist_entry *entry = playlist_by_id(id);
    if (entry == nullptr)
    {
        return -1;
    }
    return entry->current_row;
}

int playlist_store::index_of_path(const QString &id, const QString &path) const
{
    const playlist_entry *entry = playlist_by_id(id);
    if (entry == nullptr)
    {
        return -1;
    }
    return static_cast<int>(entry->paths.indexOf(path));
}

QString playlist_store::create_playlist(const QString &name)
{
    playlist_entry entry;
    entry.id = create_playlist_id();
    entry.name = normalize_playlist_name(name);
    playlists_.append(std::move(entry));
    if (active_playlist_id_.isEmpty())
    {
        active_playlist_id_ = playlists_.back().id;
    }
    return playlists_.back().id;
}

bool playlist_store::rename_playlist(const QString &id, const QString &name)
{
    const int index = find_index_by_id(id);
    if (index < 0)
    {
        return false;
    }

    playlists_[index].name = normalize_playlist_name(name);
    return true;
}

bool playlist_store::set_active_playlist(const QString &id)
{
    if (find_index_by_id(id) < 0)
    {
        return false;
    }
    active_playlist_id_ = id;
    return true;
}

bool playlist_store::set_current_row(const QString &id, int row)
{
    const int index = find_index_by_id(id);
    if (index < 0)
    {
        return false;
    }

    const int max_row = static_cast<int>(playlists_[index].paths.size() - 1);
    if (max_row < 0)
    {
        playlists_[index].current_row = -1;
        return true;
    }

    playlists_[index].current_row = std::clamp(row, 0, max_row);
    return true;
}

bool playlist_store::set_collapsed(const QString &id, bool collapsed)
{
    const int index = find_index_by_id(id);
    if (index < 0)
    {
        return false;
    }

    playlists_[index].collapsed = collapsed;
    return true;
}

bool playlist_store::add_paths(const QString &id, const QStringList &paths)
{
    const int index = find_index_by_id(id);
    if (index < 0)
    {
        return false;
    }

    playlist_entry &entry = playlists_[index];
    const qsizetype previous_count = entry.paths.size();
    path_set known(entry.paths.cbegin(), entry.paths.cend());
    for (const QString &path : paths)
    {
        if (!path.isEmpty() && known.insert(path).second)
        {
            entry.paths.append(path);
        }
    }
    if (entry.paths.size() == previous_count)
    {
        return false;
    }
    entry.current_row = std::max(entry.current_row, 0);
    return true;
}

bool playlist_store::copy_rows(const QString &source_id, const QList<int> &rows, const QString &target_id)
{
    const auto *source = playlist_by_id(source_id);
    if (source == nullptr || source_id == target_id)
    {
        return false;
    }
    QStringList paths;
    for (int row : normalize_rows(rows, static_cast<int>(source->paths.size())))
    {
        paths.append(source->paths[row]);
    }
    return add_paths(target_id, paths);
}

bool playlist_store::move_rows(const QString &source_id, const QList<int> &rows, const QString &target_id)
{
    if (source_id == target_id || playlist_by_id(target_id) == nullptr)
    {
        return false;
    }
    // 目标可能已包含全部所选文件，此时仍需从源列表中移除。
    copy_rows(source_id, rows, target_id);
    return remove_rows(source_id, rows);
}

bool playlist_store::remove_rows(const QString &id, const QList<int> &rows)
{
    const int index = find_index_by_id(id);
    if (index < 0 || rows.isEmpty())
    {
        return false;
    }
    auto &entry = playlists_[index];
    const auto valid = normalize_rows(rows, static_cast<int>(entry.paths.size()));
    if (valid.isEmpty())
    {
        return false;
    }

    // 单次压缩，保留当前项或它的下一项。删到末尾时回退到最后一项。
    int kept = 0;
    int before = 0;
    auto next = valid.cbegin();
    for (int row = 0; row < entry.paths.size(); ++row)
    {
        if (next != valid.cend() && row == *next)
        {
            ++next;
            continue;
        }
        if (kept != row)
        {
            entry.paths[kept] = std::move(entry.paths[row]);
        }
        before += row < entry.current_row;
        ++kept;
    }
    entry.paths.resize(kept);
    entry.current_row = std::min(before, kept - 1);
    return true;
}

QString playlist_store::default_playlist_name() { return QStringLiteral("默认列表"); }

int playlist_store::find_index_by_id(const QString &id) const
{
    for (int i = 0; i < playlists_.size(); ++i)
    {
        if (playlists_[i].id == id)
        {
            return i;
        }
    }
    return -1;
}

QString playlist_store::create_playlist_id() const { return QUuid::createUuid().toString(QUuid::WithoutBraces); }
