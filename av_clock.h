#ifndef AV_CLOCK_H
#define AV_CLOCK_H

#include <mutex>

class av_clock
{
   public:
    av_clock();

   public:
    // 跳转式设置，允许倒退。
    void set(double p, int serial);
    // 播放中的校准：同一序列内读数不倒退，落后的校准值会让时钟停在原处等待追上。
    void advance(double p, int serial);
    [[nodiscard]] double get() const;
    [[nodiscard]] int serial() const;
    void set_rate(double rate);
    [[nodiscard]] double rate() const;
    void pause();
    void resume();

   private:
    [[nodiscard]] double extrapolated() const;
    [[nodiscard]] double current() const;

   private:
    mutable std::mutex mutex_;
    double pts_ = 0.0;
    double floor_ = 0.0;
    double last_updated_ = 0.0;
    double rate_ = 1.0;
    int serial_ = -1;
    bool paused_ = false;
};

#endif
