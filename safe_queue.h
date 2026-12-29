#ifndef SAFE_QUEUE_H
#define SAFE_QUEUE_H

#include <algorithm>
#include <queue>
#include <mutex>
#include <atomic>
#include <condition_variable>

template <typename T>
class safe_queue
{
   public:
    explicit safe_queue(size_t max_size = 100) : max_size_(max_size) {}

    safe_queue(const safe_queue &) = delete;
    safe_queue &operator=(const safe_queue &) = delete;

    ~safe_queue() { abort(); }

    // force 允许越过容量上限，由调用方自行约束总量。
    bool push(T value, bool force = false)
    {
        std::unique_lock<std::mutex> lock(mutex_);

        cond_not_full_.wait(lock, [this, force] { return force || !full_locked() || abort_flag_.load(); });

        if (abort_flag_.load())
        {
            return false;
        }

        queue_.push(std::move(value));
        cond_not_empty_.notify_one();
        return true;
    }

    [[nodiscard]] bool pop(T &out_value)
    {
        std::unique_lock<std::mutex> lock(mutex_);

        cond_not_empty_.wait(lock, [this] { return !queue_.empty() || abort_flag_.load(); });

        if (abort_flag_.load())
        {
            return false;
        }

        out_value = std::move(queue_.front());
        queue_.pop();
        cond_not_full_.notify_one();

        return true;
    }

    void clear()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        std::queue<T> empty;
        std::swap(queue_, empty);
        cond_not_full_.notify_all();
    }

    void abort()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        abort_flag_.store(true);
        cond_not_empty_.notify_all();
        cond_not_full_.notify_all();
    }

    void reset() { abort_flag_.store(false); }

    void limit_capacity(size_t limit)
    {
        std::lock_guard<std::mutex> lock(mutex_);
        max_size_ = std::min(max_size_, std::max(size_t{1}, limit));
    }

    void set_prefetch(bool enabled)
    {
        std::lock_guard<std::mutex> lock(mutex_);
        prefetch_ = enabled;
        if (enabled)
        {
            cond_not_full_.notify_all();
        }
    }

    [[nodiscard]] size_t capacity() const
    {
        std::lock_guard<std::mutex> lock(mutex_);
        return max_size_;
    }

    [[nodiscard]] size_t size() const
    {
        std::lock_guard<std::mutex> lock(mutex_);
        return queue_.size();
    }

    [[nodiscard]] bool empty()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        return queue_.empty();
    }

    [[nodiscard]] bool full()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        return full_locked();
    }

    [[nodiscard]] int serial() const { return serial_.load(); }

    void add_serial() { serial_.fetch_add(1); }

   private:
    [[nodiscard]] bool full_locked() const { return queue_.size() >= max_size_ || (!prefetch_ && !queue_.empty()); }

    std::queue<T> queue_;
    mutable std::mutex mutex_;
    size_t max_size_{0};
    bool prefetch_{true};
    std::atomic<bool> abort_flag_{false};
    std::condition_variable cond_not_full_;
    std::condition_variable cond_not_empty_;
    std::atomic<int> serial_{0};
};

#endif
