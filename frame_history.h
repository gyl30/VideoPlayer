#ifndef FRAME_HISTORY_H
#define FRAME_HISTORY_H

#include <deque>
#include "media_objects.h"

namespace video_budget
{
constexpr size_t host_bytes = 96 * 1024 * 1024;
// 暂停时仍为正在交付和下一张预读画面各留一份空间。
constexpr size_t history_bytes = host_bytes * 2 / 3;
constexpr size_t history_frames = 4;
}    // namespace video_budget

class frame_history
{
   public:
    struct entry
    {
        std::shared_ptr<media_frame> frame;
        double position;
        double start;
        size_t bytes;
    };

    [[nodiscard]] bool empty() const { return entries_.empty(); }
    [[nodiscard]] bool rewound() const { return offset_ != 0; }

    void clear()
    {
        entries_.clear();
        offset_ = 0;
        bytes_ = 0;
    }

    void append(entry item)
    {
        if (!item.frame || !item.bytes || item.bytes > video_budget::history_bytes)
        {
            clear();
            return;
        }
        if (!empty() && (rewound() || item.frame->serial() != entries_.front().frame->serial() || item.start <= entries_.front().start))
        {
            clear();
        }
        while (entries_.size() >= video_budget::history_frames || bytes_ + item.bytes > video_budget::history_bytes)
        {
            bytes_ -= entries_.back().bytes;
            entries_.pop_back();
        }
        bytes_ += item.bytes;
        entries_.push_front(std::move(item));
    }

    [[nodiscard]] const entry *step(bool forward, int serial)
    {
        if (empty() || entries_.front().frame->serial() != serial || (forward ? !rewound() : offset_ + 1 >= entries_.size()))
        {
            return nullptr;
        }
        offset_ = forward ? offset_ - 1 : offset_ + 1;
        return &entries_[offset_];
    }

    [[nodiscard]] const entry *seek(int64_t pts, int serial)
    {
        for (size_t i = 0; i < entries_.size(); ++i)
        {
            const auto &item = entries_[i];
            if (item.frame->serial() == serial && item.frame->timestamp() == pts && item.start == item.position)
            {
                offset_ = i;
                return &item;
            }
        }
        return nullptr;
    }

   private:
    std::deque<entry> entries_;
    size_t bytes_ = 0;
    size_t offset_ = 0;
};

#endif
