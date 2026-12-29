#ifndef SAFE_QUEUE_H
#define SAFE_QUEUE_H

#include <algorithm>
#include <deque>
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

        cond_not_full_.wait(lock, [this, force] { return force || !full_locked() || state_ != state::running; });

        if (state_ != state::running)
        {
            return false;
        }

        queue_.push_back(std::move(value));
        cond_not_empty_.notify_one();
        return true;
    }

    // 供唯一的写入者在准备数据前等待空位，避免数据做好后闲置。跳转或停止时返回 false。
    [[nodiscard]] bool wait_for_space()
    {
        std::unique_lock<std::mutex> lock(mutex_);
        cond_not_full_.wait(lock, [this] { return !full_locked() || state_ != state::running; });
        return state_ == state::running;
    }

    [[nodiscard]] bool pop(T &out_value)
    {
        std::unique_lock<std::mutex> lock(mutex_);

        cond_not_empty_.wait(lock, [this] { return state_ == state::aborted || (state_ == state::running && !queue_.empty()); });

        if (state_ == state::aborted)
        {
            return false;
        }

        out_value = std::move(queue_.front());
        queue_.pop_front();
        cond_not_full_.notify_one();

        return true;
    }

    void clear()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        std::deque<T> empty;
        std::swap(queue_, empty);
        cond_not_full_.notify_all();
    }

    template <typename Predicate>
    [[nodiscard]] bool any_of(Predicate matches) const
    {
        std::lock_guard<std::mutex> lock(mutex_);
        return std::any_of(queue_.begin(), queue_.end(), matches);
    }

    template <typename Predicate>
    void discard_while(Predicate discard)
    {
        std::lock_guard<std::mutex> lock(mutex_);
        while (!queue_.empty() && discard(queue_.front()))
        {
            queue_.pop_front();
        }
        cond_not_full_.notify_all();
    }

    void abort()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        state_ = state::aborted;
        cond_not_empty_.notify_all();
        cond_not_full_.notify_all();
    }

    // 旧包的写入立即取消，读者继续等待新序号的第一项。
    void begin_seek()
    {
        std::lock_guard<std::mutex> lock(mutex_);
        if (state_ != state::aborted)
        {
            serial_.fetch_add(1);
            state_ = state::seeking;
            cond_not_full_.notify_all();
        }
    }

    void finish_seek(T first)
    {
        std::deque<T> fresh;
        fresh.push_back(std::move(first));
        std::lock_guard<std::mutex> lock(mutex_);
        if (state_ == state::seeking)
        {
            queue_.swap(fresh);
            state_ = state::running;
            cond_not_empty_.notify_one();
        }
    }

    void set_capacity(size_t limit)
    {
        std::lock_guard<std::mutex> lock(mutex_);
        max_size_ = std::max(size_t{1}, limit);
        cond_not_full_.notify_all();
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

   private:
    [[nodiscard]] bool full_locked() const { return queue_.size() >= max_size_ || (!prefetch_ && !queue_.empty()); }

    std::deque<T> queue_;
    mutable std::mutex mutex_;
    size_t max_size_{0};
    bool prefetch_{true};
    enum class state { running, seeking, aborted };
    state state_{state::running};
    std::condition_variable cond_not_full_;
    std::condition_variable cond_not_empty_;
    std::atomic<int> serial_{0};
};

#endif
