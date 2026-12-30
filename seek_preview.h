#ifndef SEEK_PREVIEW_H
#define SEEK_PREVIEW_H

#include <atomic>
#include <chrono>
#include <condition_variable>
#include <functional>
#include <mutex>
#include <optional>
#include "media_objects.h"

class seek_preview
{
   public:
    enum class startup { parallel, deferred };
    explicit seek_preview(startup mode = startup::parallel) : browsing_(mode == startup::deferred) {}

    [[nodiscard]] bool browsing()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        return browsing_;
    }

    bool resume(std::optional<double> audio_target = {})
    {
        std::lock_guard<std::mutex> lock(mutex_);
        if (!browsing_)
        {
            return false;
        }
        browsing_ = false;
        audio_target_ = audio_target;
        available_.notify_all();
        return true;
    }

    std::optional<double> wait_for_playback()
    {
        using namespace std::chrono_literals;
        std::unique_lock<std::mutex> lock(mutex_);
        // 预览未命中时尽早交给主解码器。命中后给下一次短跳留出时间。
        available_.wait_for(lock, 75ms, [this] { return !browsing_ || sent_; });
        if (sent_)
        {
            available_.wait_for(lock, 220ms, [this] { return !browsing_; });
        }
        browsing_ = false;
        available_.notify_all();
        return audio_target_;
    }

    void request_step()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        if (browsing_)
        {
            ++steps_;
            available_.notify_all();
        }
    }

    std::shared_ptr<media_frame> wait_step()
    {
        std::unique_lock<std::mutex> lock(mutex_);
        available_.wait(lock, [this] { return !browsing_ || (sent_ && steps_ && frame_); });
        if (!browsing_)
        {
            return {};
        }
        --steps_;
        available_.notify_all();
        return std::move(frame_);
    }

    [[nodiscard]] bool closed() const { return closed_.load(); }

    using first_sink = std::function<bool(std::shared_ptr<media_frame>)>;

    // 刷新入队后才能交付。首帧和接收方哪个先到都只交付一次，close 等待交付结束。
    void on_first(int64_t target, first_sink sink)
    {
        std::lock_guard<std::mutex> lock(mutex_);
        if (!closed_ && !sent_)
        {
            target_ = target;
            first_ = std::move(sink);
            deliver_first();
        }
    }

    [[nodiscard]] bool sent() const { return sent_.load(); }

    [[nodiscard]] bool publish(std::shared_ptr<media_frame> frame)
    {
        std::lock_guard<std::mutex> lock(mutex_);
        if (!frame || frame_ || closed_)
        {
            return false;
        }
        frame_ = std::move(frame);
        deliver_first();
        return !closed_;
    }

    [[nodiscard]] bool wait_consumed()
    {
        std::unique_lock<std::mutex> lock(mutex_);
        return available_.wait_for(lock, std::chrono::milliseconds(220), [this] { return closed_ || !frame_; }) && !closed_;
    }

    std::shared_ptr<media_frame> take()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        if (frame_)
        {
            available_.notify_all();
        }
        return std::move(frame_);
    }

    void close()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        browsing_ = false;
        closed_ = true;
        first_ = {};
        frame_.reset();
        available_.notify_all();
    }

   private:
    void deliver_first()
    {
        if (first_ && frame_)
        {
            auto frame = std::move(frame_);
            sent_ = frame->timestamp() == target_ && first_(std::move(frame));
            first_ = {};
            closed_ = !sent_;
            if (closed_)
            {
                browsing_ = false;
            }
        }
        available_.notify_all();
    }

    std::optional<double> audio_target_;
    bool browsing_;
    size_t steps_ = 0;
    first_sink first_;
    int64_t target_ = AV_NOPTS_VALUE;
    std::atomic<bool> sent_{false};
    std::mutex mutex_;
    std::condition_variable available_;
    std::shared_ptr<media_frame> frame_;
    std::atomic<bool> closed_{false};
};

#endif
