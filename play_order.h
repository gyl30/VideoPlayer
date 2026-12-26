#ifndef PLAY_ORDER_H
#define PLAY_ORDER_H

#include <QString>
#include <QStringList>

// 数值会写入配置，不能改动。
enum class play_order
{
    single = 0,
    sequential = 1,
    repeat_all = 2,
    repeat_one = 3,
    shuffle = 4,
};

inline constexpr play_order k_play_orders[] = {
    play_order::single, play_order::sequential, play_order::repeat_all, play_order::repeat_one, play_order::shuffle};

QString play_order_name(play_order order);

// 决定播放列表中的前后关系，行号无效或没有可去的文件时返回 -1。
class play_navigator
{
   public:
    [[nodiscard]] play_order order() const { return order_; }
    void set_order(play_order order);

    // 用户主动切换时的前后文件。
    [[nodiscard]] bool has_next(const QStringList &paths, int row) const;
    [[nodiscard]] int next_row(const QStringList &paths, int row);
    [[nodiscard]] int previous_row(const QStringList &paths, int row);
    // 当前文件播完后接着播放的文件，可能仍是它自己。
    [[nodiscard]] int following_row(const QStringList &paths, int row);

   private:
    void sync_shuffled(const QStringList &paths, const QString &current);

   private:
    play_order order_ = play_order::single;
    // 随机播放的次序，列表增减时保留已有部分；position_ 为当前文件所在处。
    QStringList shuffled_;
    qsizetype position_ = 0;
};

#endif
