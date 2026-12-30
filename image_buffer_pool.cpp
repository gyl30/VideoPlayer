#include "image_buffer_pool.h"
#include <limits>
#ifdef __linux__
#include <sys/mman.h>
#include <new>
#endif

extern "C"
{
#include <libavcodec/avcodec.h>
#include <libavutil/imgutils.h>
}

namespace
{
#ifdef __linux__
// 大块预览缓冲释放时直接归还页面，避免改变整个播放器的堆分配策略。
void unmap_image(void *opaque, uint8_t *data)
{
    auto *length = static_cast<size_t *>(opaque);
    munmap(data, *length);
    delete length;
}

template <typename Size>
AVBufferRef *map_image(Size bytes)
{
    auto *length = new (std::nothrow) size_t(bytes);
    if (!length)
    {
        return nullptr;
    }
    void *region = mmap(nullptr, bytes, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (region == MAP_FAILED)
    {
        delete length;
        return av_buffer_alloc(bytes);
    }
    auto *data = static_cast<uint8_t *>(region);
    AVBufferRef *buffer = av_buffer_create(data, bytes, unmap_image, length, 0);
    if (!buffer)
    {
        unmap_image(length, data);
    }
    return buffer;
}
#endif

AVBufferPool *create_pool(int bytes, AVPixelFormat format)
{
#ifdef __linux__
    if (format == AV_PIX_FMT_YUV420P)
    {
        return av_buffer_pool_init(bytes, map_image);
    }
#endif
    return av_buffer_pool_init(bytes, nullptr);
}
}    // namespace

void image_buffer_pool::reset()
{
    const std::lock_guard<std::mutex> lock(mutex_);
    av_buffer_pool_uninit(&pool_);
}

bool image_buffer_pool::acquire(AVFrame *dst, AVPixelFormat format, int width, int height)
{
    const int bytes = av_image_get_buffer_size(format, width, height, alignment);
    if (bytes <= 0 || bytes > std::numeric_limits<int>::max() - AV_INPUT_BUFFER_PADDING_SIZE)
    {
        return false;
    }
    const std::lock_guard<std::mutex> lock(mutex_);
    if (!pool_ || bytes_ != bytes)
    {
        av_buffer_pool_uninit(&pool_);
        pool_ = create_pool(bytes + AV_INPUT_BUFFER_PADDING_SIZE, format);
        bytes_ = bytes;
    }
    if (!pool_ || !(dst->buf[0] = av_buffer_pool_get(pool_)))
    {
        return false;
    }
    if (av_image_fill_arrays(dst->data, dst->linesize, dst->buf[0]->data, format, width, height, alignment) < 0)
    {
        av_buffer_unref(&dst->buf[0]);
        return false;
    }
    dst->extended_data = dst->data;
    return true;
}
