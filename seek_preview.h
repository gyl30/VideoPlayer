#ifndef SEEK_PREVIEW_H
#define SEEK_PREVIEW_H

#include <atomic>
#include <chrono>
#include <condition_variable>
#include <functional>
#include <mutex>
#include "media_objects.h"

class seek_preview
{
   public:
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
        std::unique_lock<std::mutex> lock(mutex_);
        if (!frame || !available_.wait_for(lock, std::chrono::milliseconds(500), [this] { return closed_ || !frame_; }) || closed_)
        {
            return false;
        }
        frame_ = std::move(frame);
        deliver_first();
        return !closed_;
    }

    std::shared_ptr<media_frame> take()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        if (frame_)
        {
            available_.notify_one();
        }
        return std::move(frame_);
    }

    void close()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        closed_ = true;
        first_ = {};
        frame_.reset();
        available_.notify_one();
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
            available_.notify_one();
        }
    }

    first_sink first_;
    int64_t target_ = AV_NOPTS_VALUE;
    std::atomic<bool> sent_{false};
    std::mutex mutex_;
    std::condition_variable available_;
    std::shared_ptr<media_frame> frame_;
    std::atomic<bool> closed_{false};
};

#endif
