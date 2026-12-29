#include "hardware_frame.h"
#include "deinterlacer.h"
#include <array>
#include <limits>

extern "C"
{
#include <libavutil/imgutils.h>
}

bool is_cuda_nv12(const AVFrame *frame)
{
    if (frame->format != AV_PIX_FMT_CUDA || !frame->hw_frames_ctx || !frame->data[0] || !frame->data[1] ||
        frame->width <= 0 || frame->height <= 0 || frame->width % 2 || frame->height % 2 ||
        frame->linesize[0] < frame->width || frame->linesize[1] < frame->width || deinterlacer::is_interlaced(frame))
    {
        return false;
    }
    const auto *surface = reinterpret_cast<const AVHWFramesContext *>(frame->hw_frames_ctx->data);
    return surface && surface->format == AV_PIX_FMT_CUDA && surface->sw_format == AV_PIX_FMT_NV12 &&
           surface->width == frame->width && surface->height == frame->height && surface->device_ref &&
           surface->device_ctx && surface->device_ctx->type == AV_HWDEVICE_TYPE_CUDA && surface->device_ctx->hwctx;
}

void cuda_download_pool::prepare(AVFrame *dst, const AVHWFramesContext &surface, int width, int height)
{
    if (surface.format != AV_PIX_FMT_CUDA || surface.sw_format != AV_PIX_FMT_NV12 || width != surface.width || height != surface.height ||
        width <= 0 || height <= 0 || width % 2 != 0 || height % 2 != 0)
    {
        reset();
        return;
    }

    constexpr int k_alignment = 64;
    const int bytes = av_image_get_buffer_size(AV_PIX_FMT_NV12, width, height, k_alignment);
    if (bytes <= 0 || bytes > std::numeric_limits<int>::max() - AV_INPUT_BUFFER_PADDING_SIZE)
    {
        return;
    }
    if (pool_ == nullptr || bytes_ != bytes)
    {
        reset();
        pool_ = av_buffer_pool_init(bytes + AV_INPUT_BUFFER_PADDING_SIZE, nullptr);
        bytes_ = bytes;
    }
    if (pool_ == nullptr || (dst->buf[0] = av_buffer_pool_get(pool_)) == nullptr)
    {
        return;
    }
    if (av_image_fill_arrays(dst->data, dst->linesize, dst->buf[0]->data, AV_PIX_FMT_NV12, width, height, k_alignment) < 0)
    {
        av_frame_unref(dst);
        return;
    }
    dst->format = AV_PIX_FMT_NV12;
    dst->width = width;
    dst->height = height;
}

std::shared_ptr<media_frame> cuda_download_pool::download(const AVFrame *src)
{
    auto software_frame = std::make_shared<media_frame>();
    AVFrame *dst = software_frame->raw();
    const auto *surface = reinterpret_cast<const AVHWFramesContext *>(src->hw_frames_ctx->data);
    prepare(dst, *surface, src->width, src->height);
    int result = av_hwframe_transfer_data(dst, src, 0);
    if (result < 0 && dst->buf[0] != nullptr)
    {
        av_frame_unref(dst);
        result = av_hwframe_transfer_data(dst, src, 0);
    }
    if (result < 0 || av_frame_copy_props(dst, src) < 0)
    {
        return nullptr;
    }
    return software_frame;
}

bool cuda_frame_pool::prepare(const AVHWFramesContext &surface)
{
    if (frames_ != nullptr)
    {
        const auto *frames = reinterpret_cast<const AVHWFramesContext *>(frames_->data);
        if (frames->device_ref->data == surface.device_ref->data && frames->width == surface.width && frames->height == surface.height)
        {
            return true;
        }
        reset();
    }
    frames_ = av_hwframe_ctx_alloc(surface.device_ref);
    if (frames_ == nullptr)
    {
        return false;
    }
    auto *frames = reinterpret_cast<AVHWFramesContext *>(frames_->data);
    frames->format = surface.format;
    frames->sw_format = surface.sw_format;
    frames->width = surface.width;
    frames->height = surface.height;
    bool ready = av_hwframe_ctx_init(frames_) >= 0;
    // 队列两张，解码、同步、待交付和正在显示各一张。先备齐，不足时立即归还，以免播放中途占满显存而挤占窗口纹理。
    std::array<media_frame, 6> reserved;
    for (auto &frame : reserved)
    {
        ready = ready && av_hwframe_get_buffer(frames_, frame.raw(), 0) >= 0;
    }
    if (!ready)
    {
        reset();
    }
    return ready;
}

std::shared_ptr<media_frame> cuda_frame_pool::copy(const AVFrame *src)
{
    const auto *surface = reinterpret_cast<const AVHWFramesContext *>(src->hw_frames_ctx->data);
    auto frame = std::make_shared<media_frame>();
    // 复制与 NVDEC 后处理、纹理上传使用同一条 CUDA 流，按提交顺序执行，无需在此等待。
    if (!prepare(*surface) || av_hwframe_get_buffer(frames_, frame->raw(), 0) < 0 || av_hwframe_transfer_data(frame->raw(), src, 0) < 0 ||
        av_frame_copy_props(frame->raw(), src) < 0)
    {
        return nullptr;
    }
    return frame;
}
