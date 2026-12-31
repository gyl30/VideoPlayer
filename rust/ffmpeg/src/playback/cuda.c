#include <stdio.h>
#include <ffnvcodec/dynlink_loader.h>
#include <libavutil/frame.h>
#include <libavutil/hwcontext.h>
#include <libavutil/hwcontext_cuda.h>

typedef struct {
    CudaFunctions *api;
    AVBufferRef *device;
    CUgraphicsResource planes[2];
} Upload;

static const AVHWFramesContext *surface(const AVFrame *frame)
{
    if (frame->format != AV_PIX_FMT_CUDA || !frame->hw_frames_ctx ||
        !frame->data[0] || !frame->data[1] || frame->linesize[0] < frame->width ||
        frame->linesize[1] < frame->width || ((frame->width | frame->height) & 1) ||
        frame->crop_top || frame->crop_bottom || frame->crop_left || frame->crop_right)
        return NULL;
    const AVHWFramesContext *s = (const AVHWFramesContext *)frame->hw_frames_ctx->data;
    if (!s || s->format != AV_PIX_FMT_CUDA || s->sw_format != AV_PIX_FMT_NV12 ||
        frame->width > s->width || frame->height > s->height || !s->device_ref ||
        !s->device_ctx || s->device_ctx->type != AV_HWDEVICE_TYPE_CUDA || !s->device_ctx->hwctx)
        return NULL;
    return s;
}

int vp_cuda_nv12(const AVFrame *frame)
{
    return surface(frame) != NULL;
}

void vp_cuda_close(Upload *upload)
{
    if (!upload)
        return;
    CudaFunctions *api = upload->api;
    AVHWDeviceContext *device = (AVHWDeviceContext *)upload->device->data;
    AVCUDADeviceContext *cuda = device->hwctx;
    if (api->cuCtxPushCurrent(cuda->cuda_ctx) == CUDA_SUCCESS) {
        for (int i = 0; i < 2; i++)
            if (upload->planes[i])
                api->cuGraphicsUnregisterResource(upload->planes[i]);
        CUcontext previous;
        api->cuCtxPopCurrent(&previous);
    }
    av_buffer_unref(&upload->device);
    cuda_free_functions(&upload->api);
    free(upload);
}

static int copy_planes(Upload *upload, const AVFrame *frame, CUstream stream)
{
    CudaFunctions *api = upload->api;
    for (int i = 0; i < 2; i++) {
        CUDA_MEMCPY2D copy = {0};
        copy.srcMemoryType = CU_MEMORYTYPE_DEVICE;
        copy.srcDevice = (CUdeviceptr)frame->data[i];
        copy.srcPitch = frame->linesize[i];
        copy.dstMemoryType = CU_MEMORYTYPE_ARRAY;
        copy.WidthInBytes = frame->width;
        copy.Height = frame->height >> i;
        if (api->cuGraphicsSubResourceGetMappedArray(&copy.dstArray, upload->planes[i], 0, 0) != CUDA_SUCCESS ||
            api->cuMemcpy2DAsync(&copy, stream) != CUDA_SUCCESS)
            return 0;
    }
    return 1;
}

int vp_cuda_upload(Upload **state, const AVFrame *frame, const unsigned textures[2])
{
    const AVHWFramesContext *s = surface(frame);
    if (!s)
        return 0;
    if (*state && (*state)->device->data != s->device_ref->data) {
        vp_cuda_close(*state);
        *state = NULL;
    }
    if (!*state) {
        Upload *fresh = calloc(1, sizeof(*fresh));
        if (!fresh)
            return 0;
        fresh->device = av_buffer_ref(s->device_ref);
        if (!fresh->device || cuda_load_functions(&fresh->api, NULL) < 0) {
            av_buffer_unref(&fresh->device);
            free(fresh);
            return 0;
        }
        *state = fresh;
    }

    Upload *upload = *state;
    CudaFunctions *api = upload->api;
    AVCUDADeviceContext *cuda = s->device_ctx->hwctx;
    if (api->cuCtxPushCurrent(cuda->cuda_ctx) != CUDA_SUCCESS)
        return 0;
    int ok = 0;
    CUcontext previous;
    for (int i = 0; i < 2; i++) {
        if (!upload->planes[i] &&
            api->cuGraphicsGLRegisterImage(&upload->planes[i], textures[i], 0x0DE1 /* GL_TEXTURE_2D */,
                                           CU_GRAPHICS_REGISTER_FLAGS_WRITE_DISCARD) != CUDA_SUCCESS)
            goto done;
    }
    if (api->cuGraphicsMapResources(2, upload->planes, cuda->stream) == CUDA_SUCCESS) {
        ok = copy_planes(upload, frame, cuda->stream);
        if (api->cuGraphicsUnmapResources(2, upload->planes, cuda->stream) != CUDA_SUCCESS)
            ok = 0;
        if (api->cuStreamSynchronize(cuda->stream) != CUDA_SUCCESS)
            ok = 0;
    }
done:
    return api->cuCtxPopCurrent(&previous) == CUDA_SUCCESS && ok;
}
