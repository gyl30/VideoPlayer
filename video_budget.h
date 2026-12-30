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
