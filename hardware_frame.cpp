#include "hardware_frame.h"
#include "playback_profile.h"
#include "deinterlacer.h"
#include "nvdec_session.h"
#include <QSemaphore>
#include <algorithm>
#include <array>
#include <limits>
#include <memory>

extern "C"
{
#include <libavutil/imgutils.h>
}

namespace
{
bool fits_nv12(const AVHWFramesContext &surface, int width, int height)
{
    return surface.format == AV_PIX_FMT_CUDA && surface.sw_format == AV_PIX_FMT_NV12 &&
           width > 0 && height > 0 && width <= surface.width && height <= surface.height &&
           (width | height | surface.width | surface.height) % 2 == 0;
}
}    // namespace

bool is_cuda_nv12(const AVFrame *frame)
{
    if (frame->format != AV_PIX_FMT_CUDA || !frame->hw_frames_ctx || !frame->data[0] || !frame->data[1] ||
        frame->crop_top || frame->crop_left || frame->crop_bottom || frame->crop_right ||
        frame->linesize[0] < frame->width || frame->linesize[1] < frame->width || deinterlacer::is_interlaced(frame))
    {
        return false;
    }
    const auto *surface = reinterpret_cast<const AVHWFramesContext *>(frame->hw_frames_ctx->data);
    return surface && fits_nv12(*surface, frame->width, frame->height) && surface->device_ref &&
           surface->device_ctx && surface->device_ctx->type == AV_HWDEVICE_TYPE_CUDA && surface->device_ctx->hwctx;
}

namespace
{
AVBufferRef *create_cuda_frames(const AVHWFramesContext &surface)
{
    AVBufferRef *reference = av_hwframe_ctx_alloc(surface.device_ref);
    if (reference == nullptr)
    {
        return nullptr;
    }
    auto *frames = reinterpret_cast<AVHWFramesContext *>(reference->data);
    frames->format = surface.format;
    frames->sw_format = surface.sw_format;
    frames->width = surface.width;
    frames->height = surface.height;
    if (av_hwframe_ctx_init(reference) < 0)
    {
        av_buffer_unref(&reference);
    }
    return reference;
}

constexpr size_t k_texture_reserve = 2;

// 窗口随后要创建同尺寸的纹理。试占两张画面的显存并立即归还，其中一张是余量。
bool has_texture_space(const AVHWFramesContext &surface)
{
    AVBufferRef *frames = create_cuda_frames(surface);
    std::array<media_frame, k_texture_reserve> trial;
    const bool ready = frames != nullptr && std::all_of(trial.begin(), trial.end(),
                                                        [frames](media_frame &frame) { return av_hwframe_get_buffer(frames, frame.raw(), 0) >= 0; });
    av_buffer_unref(&frames);
    return ready;
}

// 缓冲可被同步线程和窗口继续引用，最后一个引用归还显存后才允许解码器取下一张。
struct cuda_lease
{
    std::shared_ptr<QSemaphore> permits;
    AVBufferRef *buffer;

    static void release(void *opaque, uint8_t *)
    {
        std::unique_ptr<cuda_lease> lease(static_cast<cuda_lease *>(opaque));
        av_buffer_unref(&lease->buffer);
        lease->permits->release();
    }
};
}    // namespace

#ifndef AV_HWACCEL_FLAG_UNSAFE_OUTPUT
namespace
{
#if LIBAVUTIL_VERSION_MAJOR < 57
using buffer_size = int;
#else
using buffer_size = size_t;
#endif

// 各缓冲指向同一张画面的显存，只作占位。画面由缓冲池持有，全部归还后才释放。
AVBufferRef *share_placeholder(void *opaque, buffer_size)
{
    const AVBufferRef *memory = static_cast<media_frame *>(opaque)->raw()->buf[0];
    return av_buffer_create(memory->data, memory->size, [](void *, uint8_t *) {}, nullptr, 0);
}

AVBufferPool *create_placeholder_pool(const AVHWFramesContext &surface)
{
    AVBufferRef *frames = create_cuda_frames(surface);
    auto frame = std::make_unique<media_frame>();
    const bool ready = frames != nullptr && av_hwframe_get_buffer(frames, frame->raw(), 0) >= 0;
    av_buffer_unref(&frames);
    if (!ready)
    {
        return nullptr;
    }
    AVBufferPool *pool = av_buffer_pool_init2(frame->raw()->buf[0]->size, frame.get(), share_placeholder,
                                              [](void *opaque) { delete static_cast<media_frame *>(opaque); });
    if (pool != nullptr)
    {
        frame.release();
    }
    return pool;
}
}    // namespace
#endif

void limit_nvdec_surfaces(AVCodecContext *context)
{
#ifndef AV_HWACCEL_FLAG_UNSAFE_OUTPUT
    // 旧版 FFmpeg 为每个解码表面另配一张输出表面，数量取自画面池。新版自行复制输出，不在此处理。
    AVBufferRef *reference = nullptr;
    if (avcodec_get_hw_frames_parameters(context, context->hw_device_ctx, AV_PIX_FMT_CUDA, &reference) < 0)
    {
        return;
    }
    auto *frames = reinterpret_cast<AVHWFramesContext *>(reference->data);
    // 解码线程最多同时持有刚输出的画面和目标之前的最后一帧，返回的数量只计入前者。
    ++frames->initial_pool_size;
    // 输出时 FFmpeg 会换成 NVDEC 的表面。池中仍须是有效显存，但不必每张各占一份。
    if (frames->pool == nullptr)
    {
        frames->pool = create_placeholder_pool(*frames);
        frames->free = [](AVHWFramesContext *owner) { av_buffer_pool_uninit(&owner->pool); };
    }
    if (frames->pool == nullptr || av_hwframe_ctx_init(reference) < 0)
    {
        av_buffer_unref(&reference);
        return;
    }
    context->hw_frames_ctx = reference;
#else
    (void)context;
#endif
}

void cuda_download_pool::prepare(AVFrame *dst, const AVHWFramesContext &surface, int width, int height)
{
    if (!fits_nv12(surface, width, height))
    {
        reset();
        return;
    }

    constexpr int k_alignment = 64;
    const int bytes = av_image_get_buffer_size(AV_PIX_FMT_NV12, surface.width, surface.height, k_alignment);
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
    if (av_image_fill_arrays(dst->data, dst->linesize, dst->buf[0]->data, AV_PIX_FMT_NV12, surface.width, surface.height, k_alignment) < 0)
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
    frames_ = create_cuda_frames(surface);
    // 以首张画面实际占用的字节数估算，包含驱动的行对齐开销。
    std::array<media_frame, 5> reserved;
    if (!frames_ || av_hwframe_get_buffer(frames_, reserved.front().raw(), 0) < 0)
    {
        reset();
        return false;
    }
    const auto available = nvdec_session::free_bytes(surface.device_ref);
    const size_t bytes = reserved.front().raw()->buf[0]->size;
    // 正常预留队列两张、同步、待交付和显示各一张。显存紧张时限制在途数量。
    size_t count = reserved.size();
    if (available && bytes > 0 && *available / bytes < count - 1 + k_texture_reserve)
    {
        // 首张已分配。扣除纹理余量后，至少还要能装下一张才可轮换。
        const size_t remaining = *available / bytes;
        if (remaining < 1 + k_texture_reserve)
        {
            reset();
            return false;
        }
        count = std::min<size_t>(3, 1 + remaining - k_texture_reserve);
    }
    const bool ready = std::all_of(reserved.begin() + 1, reserved.begin() + count,
                                   [this](media_frame &frame) { return av_hwframe_get_buffer(frames_, frame.raw(), 0) >= 0; });
    if (!ready || !has_texture_space(surface))
    {
        reset();
        return false;
    }
    // 五张是正常播放所需的预留量。额外持有的小画面按字节限量，按需分配。
    size_t limit = count;
    if (count == reserved.size() && bytes > 0)
    {
        constexpr size_t k_pool_bytes = 64 * 1024 * 1024;
        const size_t budget = available ? std::min(k_pool_bytes / bytes, 1 + *available / bytes - k_texture_reserve) : k_pool_bytes / bytes;
        limit = std::max(count, budget);
    }
    permits_ = std::make_shared<QSemaphore>(static_cast<int>(limit));
    return true;
}

std::shared_ptr<media_frame> cuda_frame_pool::copy(const AVFrame *src, cuda_download_pool &downloads)
{
    const auto *surface = reinterpret_cast<const AVHWFramesContext *>(src->hw_frames_ctx->data);
    auto frame = std::make_shared<media_frame>();
    // 复制与 NVDEC 后处理、纹理上传使用同一条 CUDA 流，按提交顺序执行，无需在此等待。
    if (!prepare(*surface))
    {
        return nullptr;
    }
    constexpr int k_wait_ms = 35;    // 约两帧 60 Hz 画面的时间
    const playback_profile wait;
    if (!permits_->tryAcquire(1, k_wait_ms))
    {
        // 暂停或窗口阻塞时仅此帧走主存，避免解码器等待 UI 而无法响应跳转。
        wait.record("host_fallback");
        return downloads.download(src);
    }
    wait.record("surface_wait");
    QSemaphoreReleaser permit(permits_.get());
    if (av_hwframe_get_buffer(frames_, frame->raw(), 0) < 0)
    {
        return nullptr;
    }
    auto &buffer = frame->raw()->buf[0];
    auto lease = std::make_unique<cuda_lease>(cuda_lease{permits_, buffer});
    auto *view = av_buffer_create(buffer->data, buffer->size, cuda_lease::release, lease.get(), 0);
    if (!view)
    {
        return nullptr;
    }
    buffer = view;
    lease.release();
    permit.cancel();
    // FFmpeg 要求两端分配尺寸相同，可见尺寸也相同。NVDEC 的高度可能包含对齐行。
    frame->raw()->width = src->width;
    frame->raw()->height = src->height;
    if (av_hwframe_transfer_data(frame->raw(), src, 0) < 0 || av_frame_copy_props(frame->raw(), src) < 0)
    {
        return nullptr;
    }
    return frame;
}
