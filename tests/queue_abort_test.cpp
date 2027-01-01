#include <atomic>
#include <chrono>
#include <cstdio>
#include <dlfcn.h>
#include <thread>
#include "safe_queue.h"

#ifdef __GLIBC__

#ifdef VP_QUEUE_TSAN
// 直接调用 glibc 会绕过 TSan 对等待期间解锁与重新加锁的跟踪。
extern "C" int __interceptor_pthread_cond_wait(pthread_cond_t *, pthread_mutex_t *);
constexpr auto real_wait = __interceptor_pthread_cond_wait;
#else
using wait_function = int (*)(pthread_cond_t *, pthread_mutex_t *);
wait_function real_wait = nullptr;
#endif
std::atomic<bool> gate{true};
std::atomic<bool> entering_wait{false};
std::atomic<bool> release_wait{false};

extern "C" int pthread_cond_wait(pthread_cond_t *condition, pthread_mutex_t *mutex)
{
    // 卡在条件检查之后、原子解锁等待之前，复现取消通知丢失。
    if (gate.exchange(false))
    {
        entering_wait.store(true);
        while (!release_wait.load())
        {
            std::this_thread::yield();
        }
    }
    return real_wait(condition, mutex);
}

bool abort_wakes_waiter(int capacity, bool producer)
{
    safe_queue<int> queue(static_cast<size_t>(capacity));
    if (producer)
    {
        for (int i = 0; i < capacity; ++i)
        {
            queue.push(i);
        }
    }
    gate.store(true);
    entering_wait.store(false);
    release_wait.store(false);
    std::atomic<bool> cancelled{false};
    std::atomic<bool> aborted{false};
    std::thread waiter([&]()
    {
        int value = 0;
        cancelled.store(producer ? !queue.push(0) : !queue.pop(value));
    });
    while (!entering_wait.load())
    {
        std::this_thread::yield();
    }
    std::thread canceller([&]()
    {
        queue.abort();
        aborted.store(true);
    });
    const auto limit = std::chrono::steady_clock::now() + std::chrono::milliseconds(50);
    while (!aborted.load() && std::chrono::steady_clock::now() < limit)
    {
        std::this_thread::yield();
    }
    release_wait.store(true);
    std::this_thread::sleep_for(std::chrono::milliseconds(100));
    const bool woke = cancelled.load();
    queue.abort();
    canceller.join();
    waiter.join();
    return woke && queue.size() == (producer ? static_cast<size_t>(capacity) : 0);
}

bool seek_replaces_pending_packets(safe_queue<int> &queue)
{
    queue.push(1);
    release_wait.store(true);
    entering_wait.store(false);
    gate.store(true);
    bool written = false;
    std::thread producer([&]() { written = queue.push(2); });
    while (!entering_wait.load())
    {
        std::this_thread::yield();
    }
    queue.begin_seek();
    producer.join();
    if (written || queue.push(3, true))
    {
        return false;
    }

    entering_wait.store(false);
    gate.store(true);
    std::atomic<bool> done{false};
    int received = 0;
    std::thread reader([&]()
    {
        if (!queue.pop(received))
        {
            received = -1;
        }
        done.store(true);
    });
    while (!entering_wait.load() && !done.load())
    {
        std::this_thread::yield();
    }
    queue.begin_seek();
    queue.finish_seek(4);
    reader.join();
    return received == 4 && queue.serial() == 2 && queue.empty();
}

// 等待空位的一方须被取走、跳转和停止分别唤醒，且只有取走后才可继续写入。
bool space_waiter_wakes()
{
    enum class action { pop, seek, abort };
    for (const action each : {action::pop, action::seek, action::abort})
    {
        safe_queue<int> queue(1);
        queue.push(1);
        release_wait.store(true);
        entering_wait.store(false);
        gate.store(true);
        bool available = false;
        std::thread producer([&]() { available = queue.wait_for_space(); });
        while (!entering_wait.load())
        {
            std::this_thread::yield();
        }
        int value = 0;
        if (each == action::pop && !queue.pop(value))
        {
            return false;
        }
        if (each == action::seek)
        {
            queue.begin_seek();
        }
        if (each == action::abort)
        {
            queue.abort();
        }
        producer.join();
        if (available != (each == action::pop))
        {
            return false;
        }
    }
    return true;
}

bool abort_during_seek_is_final()
{
    safe_queue<int> queue(1);
    queue.begin_seek();
    queue.abort();
    queue.finish_seek(1);
    int value = 0;
    return !queue.push(2, true) && !queue.pop(value);
}

bool byte_limit_follows_contents()
{
    safe_queue<int> queue(10, 8, [](const int &value) { return static_cast<size_t>(value); });
    int value = 0;
    if (!queue.push(2) || !queue.push(6) || !queue.full() || !queue.pop(value) || value != 2 || queue.full())
    {
        return false;
    }
    queue.discard_while([](int n) { return n == 6; });
    if (!queue.push(12) || !queue.full())
    {
        return false;
    }
    queue.begin_seek();
    queue.finish_seek(3);
    if (queue.full() || !queue.push(5) || !queue.full())
    {
        return false;
    }
    queue.clear();
    return queue.push(7) && !queue.full();
}

bool discard_preserves_new_frames()
{
    safe_queue<int> frames(3);
    frames.push(1);
    frames.push(2);
    frames.push(2);
    frames.discard_while([](int serial) { return serial != 2; });
    int first = 0;
    int second = 0;
    return frames.size() == 2 && frames.pop(first) && frames.pop(second) && first == 2 && second == 2;
}

int main()
{
#ifndef VP_QUEUE_TSAN
    real_wait = reinterpret_cast<wait_function>(dlvsym(RTLD_NEXT, "pthread_cond_wait", "GLIBC_2.3.2"));
#endif
    for (int capacity : {1, 3, 100})
    {
        for (bool producer : {false, true})
        {
            if (!abort_wakes_waiter(capacity, producer))
            {
                std::printf("取消未唤醒等待线程，容量 %d，操作 %s\n", capacity, producer ? "push" : "pop");
                return 1;
            }
        }
    }
    safe_queue<int> one_packet(1);
    safe_queue<int> two_bytes(10, 2, [](const int &value) { return static_cast<size_t>(value); });
    if (!seek_replaces_pending_packets(one_packet) || !seek_replaces_pending_packets(two_bytes) || !abort_during_seek_is_final())
    {
        std::printf("跳转未丢弃旧包或覆盖了停止状态\n");
        return 1;
    }
    if (!space_waiter_wakes())
    {
        std::printf("等待空位的线程未被正确唤醒\n");
        return 1;
    }
    if (!byte_limit_follows_contents())
    {
        std::printf("队列字节预算与实际内容不一致\n");
        return 1;
    }
    if (!discard_preserves_new_frames())
    {
        std::printf("跳转后未正确保留新帧\n");
        return 1;
    }
    return 0;
}

#else
int main() { return 77; }
#endif
