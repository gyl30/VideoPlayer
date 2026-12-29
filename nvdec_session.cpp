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

void nvdec_session::open(AVBufferRef *) {}

#endif

nvdec_session::nvdec_session() = default;
nvdec_session::~nvdec_session() = default;

void nvdec_session::reset() { state_.reset(); }
