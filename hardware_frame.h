#ifndef HARDWARE_FRAME_H
#define HARDWARE_FRAME_H

#include "media_objects.h"

extern "C"
{
#include <libavutil/hwcontext.h>
}

class QSemaphore;

[[nodiscard]] bool is_cuda_nv12(const AVFrame *frame);

// 只能在 get_format 回调中使用。画面离开解码线程前都会复制，不必按 FFmpeg 的默认数量为外部引用预留解码表面。
void limit_nvdec_surfaces(AVCodecContext *context);

class cuda_download_pool
{
   public:
    cuda_download_pool() = default;
    ~cuda_download_pool() { reset(); }
    cuda_download_pool(const cuda_download_pool &) = delete;
    cuda_download_pool &operator=(const cuda_download_pool &) = delete;

    [[nodiscard]] std::shared_ptr<media_frame> download(const AVFrame *src);
    void reset() { av_buffer_pool_uninit(&pool_); }
    void prepare(AVFrame *dst, const AVHWFramesContext &surface, int width, int height);

   private:
    AVBufferPool *pool_ = nullptr;
    int bytes_ = 0;
};

// 解码器输出的画面占用解码表面，并让跳转前的旧解码器无法释放。复制到单独的显存后两者可立即归还。
class cuda_frame_pool
{
   public:
    cuda_frame_pool() = default;
    ~cuda_frame_pool() { reset(); }
    cuda_frame_pool(const cuda_frame_pool &) = delete;
    cuda_frame_pool &operator=(const cuda_frame_pool &) = delete;

    // src 须满足 is_cuda_nv12，显存不足时返回空。
    [[nodiscard]] std::shared_ptr<media_frame> copy(const AVFrame *src, cuda_download_pool &downloads);
    [[nodiscard]] bool in_use() const { return frames_ != nullptr; }
    void reset()
    {
        permits_.reset();
        av_buffer_unref(&frames_);
    }

   private:
    [[nodiscard]] bool prepare(const AVHWFramesContext &surface);

   private:
    AVBufferRef *frames_ = nullptr;
    std::shared_ptr<QSemaphore> permits_;
};

#endif
