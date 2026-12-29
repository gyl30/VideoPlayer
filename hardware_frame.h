#ifndef HARDWARE_FRAME_H
#define HARDWARE_FRAME_H

#include "media_objects.h"

extern "C"
{
#include <libavutil/hwcontext.h>
}

[[nodiscard]] bool is_cuda_nv12(const AVFrame *frame);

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

#endif
