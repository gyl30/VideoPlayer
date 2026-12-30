#include "nvdec_session.h"

#if defined(__linux__) && __has_include(<ffnvcodec/dynlink_loader.h>) && __has_include(<libavutil/hwcontext_cuda.h>)

#include "log.h"

extern "C"
{
#include <ffnvcodec/dynlink_loader.h>
#include <libavutil/hwcontext.h>
#include <libavutil/hwcontext_cuda.h>
}

struct nvdec_session::state
{
    AVBufferRef *device;
    CudaFunctions *cuda = nullptr;
    CuvidFunctions *cuvid = nullptr;
    CUvideodecoder decoder = nullptr;

    explicit state(AVBufferRef *source) : device(av_buffer_ref(source)) {}

    ~state()
    {
        if (decoder != nullptr)
        {
            with_context([this] { return cuvid->cuvidDestroyDecoder(decoder); });
        }
        cuvid_free_functions(&cuvid);
        cuda_free_functions(&cuda);
        av_buffer_unref(&device);
    }

    template <typename Action>
    bool with_context(Action action)
    {
        const auto *hw = reinterpret_cast<const AVHWDeviceContext *>(device->data);
        if (cuda->cuCtxPushCurrent(static_cast<const AVCUDADeviceContext *>(hw->hwctx)->cuda_ctx) != CUDA_SUCCESS)
        {
            return false;
        }
        const bool succeeded = action() == CUDA_SUCCESS;
        CUcontext previous;
        cuda->cuCtxPopCurrent(&previous);
        return succeeded;
    }

    bool create()
    {
        if (device == nullptr || cuda_load_functions(&cuda, nullptr) < 0 || cuvid_load_functions(&cuvid, nullptr) < 0)
        {
            return false;
        }
        constexpr int k_size = 48;
        CUVIDDECODECREATEINFO info{};
        info.CodecType = cudaVideoCodec_H264;
        info.ChromaFormat = cudaVideoChromaFormat_420;
        info.OutputFormat = cudaVideoSurfaceFormat_NV12;
        info.ulWidth = info.ulHeight = info.ulTargetWidth = info.ulTargetHeight = k_size;
        info.ulNumDecodeSurfaces = info.ulNumOutputSurfaces = 1;
        return with_context([&] { return cuvid->cuvidCreateDecoder(&decoder, &info); });
    }
};

std::optional<size_t> nvdec_session::free_bytes(AVBufferRef *device)
{
    state context(device);
    if (context.device == nullptr || cuda_load_functions(&context.cuda, nullptr) < 0)
    {
        return std::nullopt;
    }
    using memory_info = CUresult(CUDAAPI *)(size_t *, size_t *);
    const auto query = reinterpret_cast<memory_info>(FFNV_SYM_FUNC(context.cuda->lib, "cuMemGetInfo_v2"));
    size_t available, total;
    if (query && context.with_context([&] { return query(&available, &total); }))
    {
        return available;
    }
    return std::nullopt;
}

AVBufferRef *nvdec_session::device_ref() const { return state_ ? av_buffer_ref(state_->device) : nullptr; }

void nvdec_session::open(AVBufferRef *device)
{
    if (state_ != nullptr)
    {
        return;
    }
    state_ = std::make_unique<state>(device);
    if (!state_->create())
    {
        LOG_WARN("NVDEC session unavailable, seeking may be slower");
        state_.reset();
    }
}

#else

struct nvdec_session::state
{
};

AVBufferRef *nvdec_session::device_ref() const { return nullptr; }
void nvdec_session::open(AVBufferRef *) {}
std::optional<size_t> nvdec_session::free_bytes(AVBufferRef *) { return std::nullopt; }

#endif

nvdec_session::nvdec_session() = default;
nvdec_session::~nvdec_session() = default;
nvdec_session::nvdec_session(nvdec_session &&) noexcept = default;
nvdec_session &nvdec_session::operator=(nvdec_session &&) noexcept = default;

void nvdec_session::reset() { state_.reset(); }
