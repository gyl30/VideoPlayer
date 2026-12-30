#ifndef SEEK_SCHEDULER_H
#define SEEK_SCHEDULER_H

#include <QElapsedTimer>
#include <QTimer>
#include <algorithm>
#include <optional>

class seek_scheduler
{
   public:
    enum class mode { immediate, slider, navigation, audio_delay, remote, previous_frame };

    seek_scheduler()
    {
        timer_.setSingleShot(true);
        timer_.setTimerType(Qt::PreciseTimer);
    }

    [[nodiscard]] std::optional<double> target() const { return target_; }
    [[nodiscard]] QTimer &timer() { return timer_; }

    // 首次按键立即生效。连按期间只替换目标，不推迟本轮的截止时间。
    [[nodiscard]] bool submit(double target, mode kind)
    {
        target_ = target;
        kind_ = kind;
        int delay = 0;
        if (kind == mode::navigation && navigation_.isValid())
        {
            constexpr int interval = 75;
            delay = interval - static_cast<int>(std::min<qint64>(interval, navigation_.elapsed()));
        }
        else if (kind == mode::remote)
        {
            delay = 6;
        }
        else if (kind == mode::audio_delay)
        {
            timer_.start(180);
            return false;
        }
        if (delay > 0)
        {
            if (!timer_.isActive() || timer_.remainingTime() > delay)
            {
                timer_.start(delay);
            }
            return false;
        }
        timer_.stop();
        return true;
    }

    [[nodiscard]] mode dispatch()
    {
        if (kind_ == mode::navigation)
        {
            navigation_.start();
        }
        return kind_;
    }

    [[nodiscard]] bool complete()
    {
        if (timer_.isActive())
        {
            return false;
        }
        target_.reset();
        return true;
    }

    void reset()
    {
        timer_.stop();
        navigation_.invalidate();
        target_.reset();
    }

   private:
    QTimer timer_;
    QElapsedTimer navigation_;
    std::optional<double> target_;
    mode kind_ = mode::immediate;
};

#endif
