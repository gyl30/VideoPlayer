#include "cuda_texture.h"

#if defined(__linux__) && __has_include(<ffnvcodec/dynlink_loader.h>) && __has_include(<libavutil/hwcontext_cuda.h>)

#include <QOpenGLContext>
#include <QOpenGLFunctions>
#include <QPointer>
#include <QScopeGuard>
#include "playback_profile.h"

extern "C"
{
#include <ffnvcodec/dynlink_loader.h>
#include <libavutil/frame.h>
#include <libavutil/hwcontext.h>
#include <libavutil/hwcontext_cuda.h>
}

struct cuda_texture::state
{
    QPointer<QOpenGLContext> owner{QOpenGLContext::currentContext()};
    AVBufferRef *device;
    int width;
    int height;
    CudaFunctions *cuda = nullptr;
    GLuint textures[3]{};
    CUgraphicsResource planes[2]{};
    bool failed = false;

    state(AVBufferRef *source, int w, int h) : device(av_buffer_ref(source)), width(w), height(h) {}

    CUcontext context() const
    {
        auto *hw = reinterpret_cast<AVHWDeviceContext *>(device->data);
        return static_cast<AVCUDADeviceContext *>(hw->hwctx)->cuda_ctx;
    }

    ~state()
    {
        release();
        av_buffer_unref(&device);
    }

    void release()
    {
        if ((planes[0] || planes[1]) && cuda->cuCtxPushCurrent(context()) == CUDA_SUCCESS)
        {
            for (auto plane : planes)
            {
                if (plane)
                {
                    cuda->cuGraphicsUnregisterResource(plane);
                }
            }
            CUcontext previous;
            cuda->cuCtxPopCurrent(&previous);
        }
        if (textures[0] && owner && owner == QOpenGLContext::currentContext())
        {
            owner->functions()->glDeleteTextures(2, textures);
        }
        planes[0] = planes[1] = nullptr;
        textures[0] = textures[1] = 0;
        cuda_free_functions(&cuda);
    }

    bool allocate()
    {
        QOpenGLFunctions *gl = owner->functions();
        GLint previous;
        gl->glGetIntegerv(GL_TEXTURE_BINDING_2D, &previous);
        const auto restore = qScopeGuard([&] { gl->glBindTexture(GL_TEXTURE_2D, static_cast<GLuint>(previous)); });
        gl->glGenTextures(2, textures);
        for (int i = 0; i < 2; ++i)
        {
            gl->glBindTexture(GL_TEXTURE_2D, textures[i]);
            gl->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
            gl->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
            gl->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
            gl->glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
            gl->glTexImage2D(GL_TEXTURE_2D, 0, i ? GL_RG8 : GL_R8, width >> i, height >> i, 0, i ? GL_RG : GL_RED, GL_UNSIGNED_BYTE, nullptr);
            if (gl->glGetError() != GL_NO_ERROR ||
                cuda->cuGraphicsGLRegisterImage(&planes[i], textures[i], GL_TEXTURE_2D, CU_GRAPHICS_REGISTER_FLAGS_WRITE_DISCARD) != CUDA_SUCCESS)
            {
                return false;
            }
        }
        return true;
    }

    bool copy_planes(const AVFrame *frame, CUstream stream)
    {
        for (int i = 0; i < 2; ++i)
        {
            CUDA_MEMCPY2D copy{};
            copy.srcMemoryType = CU_MEMORYTYPE_DEVICE;
            copy.srcDevice = reinterpret_cast<CUdeviceptr>(frame->data[i]);
            copy.srcPitch = frame->linesize[i];
            copy.dstMemoryType = CU_MEMORYTYPE_ARRAY;
            copy.WidthInBytes = width;
            copy.Height = height >> i;
            if (cuda->cuGraphicsSubResourceGetMappedArray(&copy.dstArray, planes[i], 0, 0) != CUDA_SUCCESS ||
                cuda->cuMemcpy2DAsync(&copy, stream) != CUDA_SUCCESS)
            {
                return false;
            }
        }
        return true;
    }

    bool upload(const AVFrame *frame, CUstream stream)
    {
        if (!device || (!cuda && cuda_load_functions(&cuda, nullptr) < 0) || cuda->cuCtxPushCurrent(context()) != CUDA_SUCCESS)
        {
            return false;
        }
        const auto pop = qScopeGuard(
            [&]
            {
                CUcontext previous;
                cuda->cuCtxPopCurrent(&previous);
            });
        if ((!textures[0] && !allocate()) || cuda->cuGraphicsMapResources(2, planes, stream) != CUDA_SUCCESS)
        {
            return false;
        }
        const bool copied = copy_planes(frame, stream);
        const auto unmapped = cuda->cuGraphicsUnmapResources(2, planes, stream);
        const auto ready = cuda->cuStreamSynchronize(stream);
        return copied && unmapped == CUDA_SUCCESS && ready == CUDA_SUCCESS;
    }
};

bool cuda_texture::supported() { return true; }

bool cuda_texture::upload(const AVFrame *frame)
{
    const auto *frames = reinterpret_cast<const AVHWFramesContext *>(frame->hw_frames_ctx->data);
    auto *gl = QOpenGLContext::currentContext();
    if (!gl || gl->isOpenGLES())
    {
        return false;
    }
    if (!state_ || state_->owner != gl || state_->width != frame->width || state_->height != frame->height ||
        (state_->device && state_->device->data != frames->device_ref->data))
    {
        state_ = std::make_unique<state>(frames->device_ref, frame->width, frame->height);
    }
    if (state_->failed)
    {
        return false;
    }
    const bool first = !state_->textures[0];
    auto *device = static_cast<AVCUDADeviceContext *>(frames->device_ctx->hwctx);
    const playback_profile upload;
    if (!state_->upload(frame, device->stream))
    {
        state_->release();
        state_->failed = true;
        LOG_WARN("CUDA OpenGL texture upload failed, using host transfer");
        return false;
    }
    upload.record("texture_upload");
    if (first)
    {
        LOG_INFO("CUDA OpenGL texture upload enabled {}x{}", frame->width, frame->height);
    }
    return true;
}

#else

struct cuda_texture::state
{
    GLuint textures[3]{};
};

bool cuda_texture::supported() { return false; }

bool cuda_texture::upload(const AVFrame *) { return false; }

#endif

cuda_texture::cuda_texture() = default;
cuda_texture::~cuda_texture() = default;

const GLuint (&cuda_texture::textures() const)[3]
{
    static const GLuint empty[3]{};
    return state_ ? state_->textures : empty;
}

void cuda_texture::reset() { state_.reset(); }
