#ifndef VIDEO_BUDGET_H
#define VIDEO_BUDGET_H

#include <algorithm>
#include "media_objects.h"

namespace video_budget
{
constexpr size_t host_bytes = 96 * 1024 * 1024;
constexpr size_t history_bytes = host_bytes * 2 / 3;
constexpr size_t history_frames = 4;
constexpr size_t preview_frames = 2;

inline int software_thread_limit(const AVCodecParameters &stream, AVRational rate)
{
    const bool h264 = stream.codec_id == AV_CODEC_ID_H264;
    const int64_t pixels = static_cast<int64_t>(stream.width) * stream.height;
    constexpr int k_uhd_pixels = 3840 * 2160;
    if ((h264 || stream.codec_id == AV_CODEC_ID_HEVC) && pixels > 0 && pixels <= k_uhd_pixels &&
        (stream.format == AV_PIX_FMT_YUV420P || stream.format == AV_PIX_FMT_YUV420P10LE) &&
        rate.num > 0 && rate.den > 0 && rate.num <= 30LL * rate.den)
    {
        return pixels <= 1920 * 1080 ? 4 : (h264 ? 6 : 8);
    }
    return h264 && pixels >= k_uhd_pixels ? 8 : 0;
}

inline size_t host_size(const std::shared_ptr<media_frame> &frame)
{
    if (!frame || !frame->raw() || frame->raw()->format == AV_PIX_FMT_CUDA)
    {
        return 0;
    }
    size_t bytes = 0;
    for (const auto *buffer : frame->raw()->buf)
    {
        if (buffer)
        {
            bytes += buffer->size;
        }
    }
    return bytes;
}

inline size_t history_limit(size_t queued, size_t frame_bytes)
{
    // 队列可能还留有暂停前的预读画面。至少为下一张和预览槽各留一张。
    const auto reserve = std::max(queued, std::min(frame_bytes, host_bytes) * preview_frames);
    return reserve >= host_bytes ? 0 : std::min(history_bytes, host_bytes - reserve);
}
}    // namespace video_budget

#endif
