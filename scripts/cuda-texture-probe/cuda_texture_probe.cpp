#define GL_GLEXT_PROTOTYPES
#include <QGuiApplication>
#include <QOffscreenSurface>
#include <QOpenGLContext>
#include <QOpenGLFramebufferObject>
#include <QOpenGLShaderProgram>
#include <QScopeGuard>
#include <chrono>
#include <cstring>
#include <ctime>
#include <string>
#include <iostream>
#include <stdexcept>
#include <vector>

extern "C"
{
#include <ffnvcodec/dynlink_cuda.h>
#include <libavformat/avformat.h>
#include <libavutil/hwcontext_cuda.h>
    extern tcuCtxPushCurrent_v2 cuCtxPushCurrent_v2;
    extern tcuCtxPopCurrent_v2 cuCtxPopCurrent_v2;
    extern tcuGraphicsGLRegisterImage cuGraphicsGLRegisterImage;
    extern tcuGraphicsUnregisterResource cuGraphicsUnregisterResource;
    extern tcuGraphicsMapResources cuGraphicsMapResources;
    extern tcuGraphicsUnmapResources cuGraphicsUnmapResources;
    extern tcuGraphicsSubResourceGetMappedArray cuGraphicsSubResourceGetMappedArray;
    extern tcuMemcpy2DAsync_v2 cuMemcpy2DAsync_v2;
}

namespace
{
using timer = std::chrono::steady_clock;
constexpr int width = 3840, height = 2160;
constexpr int warmup = 8, frames = 30;

void check(bool ok, const char* operation)
{
    if (!ok)
        throw std::runtime_error(operation);
}

void cuda(CUresult status, const char* operation)
{
    if (status != CUDA_SUCCESS)
        throw std::runtime_error(std::string(operation) + " CUDA " + std::to_string(int(status)));
}

void next_frame(AVFormatContext* input, int stream, AVCodecContext* decoder, AVFrame* dst)
{
    AVPacket* pkt = av_packet_alloc();
    check(pkt, "av_packet_alloc");
    const auto cleanup = qScopeGuard([&] { av_packet_free(&pkt); });
    av_frame_unref(dst);
    int ret;
    while ((ret = avcodec_receive_frame(decoder, dst)) == AVERROR(EAGAIN))
    {
        check(av_read_frame(input, pkt) == 0, "样片不足 38 帧");
        if (pkt->stream_index == stream)
            check(avcodec_send_packet(decoder, pkt) == 0, "avcodec_send_packet");
        av_packet_unref(pkt);
    }
    check(ret == 0 && dst->format == AV_PIX_FMT_CUDA && dst->hw_frames_ctx && dst->width == width && dst->height == height &&
              dst->linesize[0] >= width && dst->linesize[1] >= width &&
              reinterpret_cast<AVHWFramesContext*>(dst->hw_frames_ctx->data)->sw_format == AV_PIX_FMT_NV12,
          "需要 CUDA 解码的 3840×2160 NV12 画面");
}

void gpu_upload(const AVFrame* src, CUgraphicsResource* planes, CUstream stream)
{
    cuda(cuGraphicsMapResources(2, planes, stream), "cuGraphicsMapResources");
    auto unmap = qScopeGuard([&] { cuGraphicsUnmapResources(2, planes, stream); });
    for (int i = 0; i < 2; ++i)
    {
        CUDA_MEMCPY2D copy{};
        copy.srcMemoryType = CU_MEMORYTYPE_DEVICE;
        copy.srcDevice = reinterpret_cast<CUdeviceptr>(src->data[i]);
        copy.srcPitch = src->linesize[i];
        copy.dstMemoryType = CU_MEMORYTYPE_ARRAY;
        cuda(cuGraphicsSubResourceGetMappedArray(&copy.dstArray, planes[i], 0, 0), "cuGraphicsSubResourceGetMappedArray");
        copy.WidthInBytes = width;
        copy.Height = height >> i;
        cuda(cuMemcpy2DAsync_v2(&copy, stream), "cuMemcpy2DAsync");
    }
    unmap.dismiss();
    cuda(cuGraphicsUnmapResources(2, planes, stream), "cuGraphicsUnmapResources");
}

void host_upload(const AVFrame* src, AVFrame* dst)
{
    check(av_hwframe_transfer_data(dst, src, 0) == 0, "av_hwframe_transfer_data");
    for (int i = 0; i < 2; ++i)
    {
        glActiveTexture(GL_TEXTURE0 + i);
        glPixelStorei(GL_UNPACK_ROW_LENGTH, dst->linesize[i] >> i);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, width >> i, height >> i, i ? GL_RG : GL_RED, GL_UNSIGNED_BYTE, dst->data[i]);
    }
    glPixelStorei(GL_UNPACK_ROW_LENGTH, 0);
}

void verify_planes(const AVFrame* ref)
{
    std::vector<uint8_t> raw(width * height);
    for (int i = 0; i < 2; ++i)
    {
        glActiveTexture(GL_TEXTURE0 + i);
        glGetTexImage(GL_TEXTURE_2D, 0, i ? GL_RG : GL_RED, GL_UNSIGNED_BYTE, raw.data());
        for (int row = 0; row < (height >> i); ++row)
            check(std::memcmp(raw.data() + width * row, ref->data[i] + ref->linesize[i] * row, width) == 0, "NV12 纹理内容不同");
    }
    check(glGetError() == GL_NO_ERROR, "读取纹理失败");
}

double cpu_ms()
{
    timespec t{};
    check(clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &t) == 0, "clock_gettime");
    return 1000.0 * t.tv_sec + t.tv_nsec / 1e6;
}

void run(const char* filename)
{
    AVFormatContext* input = nullptr;
    check(avformat_open_input(&input, filename, nullptr, nullptr) == 0, "avformat_open_input");
    const auto close = qScopeGuard([&] { avformat_close_input(&input); });
    check(avformat_find_stream_info(input, nullptr) >= 0, "avformat_find_stream_info");
    const int stream = av_find_best_stream(input, AVMEDIA_TYPE_VIDEO, -1, -1, nullptr, 0);
    check(stream >= 0, "缺少视频轨道");
    const auto* par = input->streams[stream]->codecpar;
    check(par->codec_id == AV_CODEC_ID_H264, "需要 H.264 样片");
    auto* decoder = avcodec_alloc_context3(avcodec_find_decoder(par->codec_id));
    auto* frame = av_frame_alloc();
    auto* host = av_frame_alloc();
    const auto release = qScopeGuard(
        [&]
        {
            av_frame_free(&frame);
            av_frame_free(&host);
            avcodec_free_context(&decoder);
        });
    check(decoder && frame && host && avcodec_parameters_to_context(decoder, par) == 0, "创建解码器失败");
    check(av_hwdevice_ctx_create(&decoder->hw_device_ctx, AV_HWDEVICE_TYPE_CUDA, nullptr, nullptr, 0) == 0, "无法启用 CUDA");
    decoder->get_format = [](AVCodecContext*, const AVPixelFormat* formats)
    {
        for (; *formats != AV_PIX_FMT_NONE; ++formats)
            if (*formats == AV_PIX_FMT_CUDA)
                return AV_PIX_FMT_CUDA;
        return AV_PIX_FMT_NONE;
    };
    check(avcodec_open2(decoder, decoder->codec, nullptr) == 0, "avcodec_open2");
    host->format = AV_PIX_FMT_NV12;
    host->width = width;
    host->height = height;
    check(av_frame_get_buffer(host, 64) == 0, "av_frame_get_buffer");

    auto* device = reinterpret_cast<AVHWDeviceContext*>(decoder->hw_device_ctx->data);
    auto* ctx = static_cast<AVCUDADeviceContext*>(device->hwctx);
    cuda(cuCtxPushCurrent_v2(ctx->cuda_ctx), "cuCtxPushCurrent");
    const auto pop = qScopeGuard(
        []
        {
            CUcontext tmp;
            cuCtxPopCurrent_v2(&tmp);
        });

    QOpenGLFramebufferObject output(1280, 720);
    check(output.isValid() && output.bind(), "建立 FBO 失败");
    QOpenGLShaderProgram shader;
    check(shader.addShaderFromSourceCode(QOpenGLShader::Vertex, R"(#version 330 core
        out vec2 uv;
        void main() {
            uv = vec2((gl_VertexID << 1) & 2, gl_VertexID & 2);
            gl_Position = vec4(2.0 * uv - 1.0, 0, 1);
        })") &&
              shader.addShaderFromSourceCode(QOpenGLShader::Fragment, R"(#version 330 core
        uniform sampler2D luma, chroma;
        in vec2 uv;
        out vec4 color;
        void main() {
            float y = (texture(luma, uv).r * 255.0 - 16.0) / 219.0;
            vec2 c = (texture(chroma, uv).rg * 255.0 - 128.0) / 224.0;
            color = vec4(y + 1.5748*c.y, y - 0.1873*c.x - 0.4681*c.y, y + 1.8556*c.x, 1);
        })") &&
              shader.link() && shader.bind(),
          "建立着色器失败");
    shader.setUniformValue("luma", 0);
    shader.setUniformValue("chroma", 1);
    glViewport(0, 0, output.width(), output.height());
    GLuint vao{}, textures[4]{};
    CUgraphicsResource resources[2]{};
    glGenVertexArrays(1, &vao);
    glBindVertexArray(vao);
    glGenTextures(4, textures);
    const auto detach = qScopeGuard(
        [&]
        {
            for (auto resource : resources)
                if (resource)
                    cuGraphicsUnregisterResource(resource);
            glDeleteTextures(4, textures);
            glDeleteVertexArrays(1, &vao);
        });
    for (int i = 0; i < 4; ++i)
    {
        const int p = i % 2;
        glBindTexture(GL_TEXTURE_2D, textures[i]);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexImage2D(GL_TEXTURE_2D, 0, p ? GL_RG8 : GL_R8, width >> p, height >> p, 0, p ? GL_RG : GL_RED, GL_UNSIGNED_BYTE, nullptr);
        if (i >= 2)
            cuda(cuGraphicsGLRegisterImage(&resources[p], textures[i], GL_TEXTURE_2D, CU_GRAPHICS_REGISTER_FLAGS_WRITE_DISCARD),
                 "cuGraphicsGLRegisterImage");
    }

    for (int round = 0; round <= 5; ++round)
    {
        std::vector<std::vector<uint8_t>> reference;
        std::vector<int64_t> timestamps;
        for (bool gpu : {false, true})
        {
            check(av_seek_frame(input, stream, 0, AVSEEK_FLAG_BACKWARD) == 0, "av_seek_frame");
            avcodec_flush_buffers(decoder);
            for (int i = 0; i < 2; ++i)
            {
                glActiveTexture(GL_TEXTURE0 + i);
                glBindTexture(GL_TEXTURE_2D, textures[(gpu ? 2 : 0) + i]);
            }
            double upload = 0, total = 0, cpu = 0;
            for (int i = -warmup; i < frames; ++i)
            {
                const auto cpu_start = cpu_ms();
                const auto start = timer::now();
                next_frame(input, stream, decoder, frame);
                const auto decoded = timer::now();
                if (gpu)
                    gpu_upload(frame, resources, ctx->stream);
                else
                    host_upload(frame, host);
                glDrawArrays(GL_TRIANGLES, 0, 3);
                glFinish();
                const auto end = timer::now();
                check(glGetError() == GL_NO_ERROR, "绘制失败");
                if (i >= 0)
                {
                    cpu += cpu_ms() - cpu_start;
                    total += std::chrono::duration<double, std::milli>(end - start).count();
                    upload += std::chrono::duration<double, std::milli>(end - decoded).count();
                    if (gpu)
                        check(timestamps[i] == frame->pts, "帧时间不匹配");
                    else
                    {
                        check(frame->pts != AV_NOPTS_VALUE && (i == 0 || frame->pts > timestamps.back()), "帧时间未推进");
                        timestamps.push_back(frame->pts);
                    }
                }
                if (i == frames - 1 || (round == 0 && i >= 0))
                {
                    if (gpu && round == 0)
                        check(av_hwframe_transfer_data(host, frame, 0) == 0, "验证下载失败");
                    verify_planes(host);
                    std::vector<uint8_t> pixels(output.width() * output.height() * 4);
                    glReadPixels(0, 0, output.width(), output.height(), GL_RGBA, GL_UNSIGNED_BYTE, pixels.data());
                    check(glGetError() == GL_NO_ERROR, "读取 FBO 失败");
                    if (!gpu)
                        reference.push_back(std::move(pixels));
                    else
                        check(pixels == reference[round == 0 ? i : 0], "FBO 颜色不同");
                }
            }
            if (round == 0)
                check(reference.front() != reference.back(), "样片首尾画面相同，无法确认画面更新");
            std::cout << "{\"round\":" << round << ",\"mode\":\"" << (gpu ? "gpu" : "host") << "\",\"upload_ms\":" << upload / frames
                      << ",\"decode_draw_ms\":" << total / frames << ",\"cpu_ms\":" << cpu / frames << ",\"verified_frames\":" << reference.size()
                      << ",\"frames\":" << frames << "}" << std::endl;
        }
    }
}
}    // namespace

int main(int argc, char** argv)
{
    QGuiApplication app(argc, argv);
    try
    {
        check(argc == 2, "需要样片路径");
        QOpenGLContext gl;
        QSurfaceFormat format;
        format.setVersion(3, 3);
        format.setProfile(QSurfaceFormat::CoreProfile);
        gl.setFormat(format);
        QOffscreenSurface surface;
        surface.setFormat(format);
        surface.create();
        check(gl.create() && gl.makeCurrent(&surface), "无法创建 OpenGL 上下文");
        std::cerr << glGetString(GL_RENDERER) << std::endl;
        run(argv[1]);
    }
    catch (const std::exception& e)
    {
        std::cerr << e.what() << std::endl;
        return 1;
    }
}
