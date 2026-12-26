#include <algorithm>
#include "av_clock.h"
extern "C"
{
#include <libavutil/time.h>
}

namespace
{
double now_seconds() { return static_cast<double>(av_gettime_relative()) / 1000000.0; }
}    // namespace

av_clock::av_clock() : last_updated_(now_seconds()) {}

void av_clock::set(double p, int serial)
{
    std::lock_guard<std::mutex> lock(mutex_);
    pts_ = p;
    floor_ = p;
    serial_ = serial;
    last_updated_ = now_seconds();
}

void av_clock::advance(double p, int serial)
{
    std::lock_guard<std::mutex> lock(mutex_);
    floor_ = serial == serial_ ? current() : p;
    pts_ = p;
    serial_ = serial;
    last_updated_ = now_seconds();
}

double av_clock::get() const
{
    std::lock_guard<std::mutex> lock(mutex_);
    return current();
}

int av_clock::serial() const
{
    std::lock_guard<std::mutex> lock(mutex_);
    return serial_;
}

void av_clock::set_rate(double rate)
{
    if (rate <= 0.0)
    {
        return;
    }

    std::lock_guard<std::mutex> lock(mutex_);
    pts_ = extrapolated();
    last_updated_ = now_seconds();
    rate_ = rate;
}

double av_clock::rate() const
{
    std::lock_guard<std::mutex> lock(mutex_);
    return rate_;
}

void av_clock::pause()
{
    std::lock_guard<std::mutex> lock(mutex_);
    pts_ = extrapolated();
    paused_ = true;
}

void av_clock::resume()
{
    std::lock_guard<std::mutex> lock(mutex_);
    if (paused_)
    {
        last_updated_ = now_seconds();
        paused_ = false;
    }
}

double av_clock::extrapolated() const
{
    // 序号无效表示尚无音视频输出驱动，此时停在原处，否则跳转后的解码追赶会被算作播放时间。
    if (paused_ || serial_ < 0)
    {
        return pts_;
    }
    return pts_ + ((now_seconds() - last_updated_) * rate_);
}

double av_clock::current() const { return std::max(floor_, extrapolated()); }
