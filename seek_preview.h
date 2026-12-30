#ifndef SEEK_PREVIEW_H
#define SEEK_PREVIEW_H

#include <atomic>
#include <chrono>
#include <condition_variable>
#include <mutex>
#include "media_objects.h"

class seek_preview
{
   public:
    [[nodiscard]] bool closed() const { return closed_.load(); }

    [[nodiscard]] bool publish(std::shared_ptr<media_frame> frame)
    {
        std::unique_lock<std::mutex> lock(mutex_);
        if (!frame || !available_.wait_for(lock, std::chrono::milliseconds(500), [this] { return closed_ || !frame_; }) || closed_)
        {
            return false;
        }
        frame_ = std::move(frame);
        return true;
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
        frame_.reset();
        available_.notify_one();
    }

   private:
    std::mutex mutex_;
    std::condition_variable available_;
    std::shared_ptr<media_frame> frame_;
    std::atomic<bool> closed_{false};
};

#endif
