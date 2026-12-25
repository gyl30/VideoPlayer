#include <QRandomGenerator>
#include <QSet>
#include <algorithm>
#include "play_order.h"

namespace
{
bool is_valid_row(const QStringList &paths, int row) { return row >= 0 && row < paths.size(); }

void shuffle_paths(QStringList &paths) { std::shuffle(paths.begin(), paths.end(), *QRandomGenerator::global()); }
}    // namespace

QString play_order_name(play_order order)
{
    switch (order)
    {
        case play_order::sequential:
            return "顺序播放";
        case play_order::repeat_all:
            return "列表循环";
        case play_order::repeat_one:
            return "单曲循环";
        case play_order::shuffle:
            return "随机播放";
        case play_order::single:
            break;
    }
    return "播完停止";
}

void play_navigator::set_order(play_order order)
{
    order_ = order;
    shuffled_.clear();
    position_ = 0;
}

int play_navigator::next_row(const QStringList &paths, int row)
{
    if (!is_valid_row(paths, row))
    {
        return -1;
    }
    if (order_ == play_order::shuffle)
    {
        sync_shuffled(paths, paths[row]);
        return shuffled_.size() > 1 ? static_cast<int>(paths.indexOf(shuffled_[position_ + 1])) : -1;
    }
    if (row + 1 < paths.size())
    {
        return row + 1;
    }
    return order_ == play_order::repeat_all && paths.size() > 1 ? 0 : -1;
}

int play_navigator::previous_row(const QStringList &paths, int row)
{
    if (!is_valid_row(paths, row))
    {
        return -1;
    }
    if (order_ == play_order::shuffle)
    {
        sync_shuffled(paths, paths[row]);
        return position_ > 0 ? static_cast<int>(paths.indexOf(shuffled_[position_ - 1])) : -1;
    }
    if (row > 0)
    {
        return row - 1;
    }
    return order_ == play_order::repeat_all && paths.size() > 1 ? static_cast<int>(paths.size()) - 1 : -1;
}

int play_navigator::following_row(const QStringList &paths, int row)
{
    if (!is_valid_row(paths, row) || order_ == play_order::single)
    {
        return -1;
    }
    if (order_ == play_order::repeat_one)
    {
        return row;
    }
    const int next = next_row(paths, row);
    // 只有一个文件时，列表循环和随机播放都重复它。
    return next < 0 && order_ != play_order::sequential ? row : next;
}

void play_navigator::sync_shuffled(const QStringList &paths, const QString &current)
{
    const QSet<QString> available(paths.cbegin(), paths.cend());
    for (qsizetype index = shuffled_.size() - 1; index >= 0; --index)
    {
        if (!available.contains(shuffled_[index]))
        {
            shuffled_.removeAt(index);
            position_ -= index < position_ ? 1 : 0;
        }
    }
    position_ = std::clamp<qsizetype>(position_, 0, std::max<qsizetype>(0, shuffled_.size() - 1));

    const auto neighbour = [this, &current](qsizetype index) { return index >= 0 && index < shuffled_.size() && shuffled_[index] == current; };
    if (neighbour(position_ + 1))
    {
        ++position_;
    }
    else if (neighbour(position_ - 1))
    {
        --position_;
    }
    else if (!neighbour(position_))
    {
        // 直接点选的文件排到当前文件之后，其余次序不变。
        const qsizetype index = shuffled_.indexOf(current);
        if (index >= 0)
        {
            shuffled_.removeAt(index);
            position_ -= index < position_ ? 1 : 0;
        }
        position_ = shuffled_.isEmpty() ? 0 : position_ + 1;
        shuffled_.insert(position_, current);
    }

    // 新加入的文件随机插到尚未播放的部分。
    QSet<QString> known(shuffled_.cbegin(), shuffled_.cend());
    for (const QString &path : paths)
    {
        if (!known.contains(path))
        {
            known.insert(path);
            shuffled_.insert(position_ + 1 + QRandomGenerator::global()->bounded(shuffled_.size() - position_), path);
        }
    }

    // 一轮播完后重新打乱，当前文件不会紧接着重复。
    if (position_ + 1 == shuffled_.size() && shuffled_.size() > 1)
    {
        shuffled_.removeAt(position_);
        shuffle_paths(shuffled_);
        shuffled_.prepend(current);
        position_ = 0;
    }
}
