#ifndef IMAGE_BUFFER_POOL_H
#define IMAGE_BUFFER_POOL_H

#include <mutex>
extern "C"
{
#include <libavutil/frame.h>
}

// 缓冲按整张图分配。池重置后，已交给显示和历史队列的画面仍由 AVFrame 持有。
class image_buffer_pool
{
   public:
    image_buffer_pool() = default;
    ~image_buffer_pool() { reset(); }
    image_buffer_pool(const image_buffer_pool &) = delete;
    image_buffer_pool &operator=(const image_buffer_pool &) = delete;

    static constexpr int alignment = 64;
    [[nodiscard]] bool acquire(AVFrame *dst, AVPixelFormat format, int width, int height);
    void reset();

   private:
    std::mutex mutex_;
    AVBufferPool *pool_ = nullptr;
    int bytes_ = 0;
};

#endif
