#ifndef MEDIA_OBJECTS_H
#define MEDIA_OBJECTS_H

#include <memory>
#include <optional>
#include <utility>

extern "C"
{
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
}

// 视频缺包时允许音频包积压到的数量，见 demuxer::push_audio。
constexpr size_t k_max_audio_backlog = 2000;

class media_packet
{
   public:
    media_packet() { pkt_ = av_packet_alloc(); }

    ~media_packet()
    {
        if (pkt_ != nullptr)
        {
            av_packet_free(&pkt_);
        }
    }

    static std::shared_ptr<media_packet> create_flush(std::optional<double> seek_target = std::nullopt)
    {
        auto pkt = std::make_shared<media_packet>();
        pkt->flush_ = true;
        pkt->seek_target_ = seek_target;
        return pkt;
    }

    [[nodiscard]] bool flush() const { return flush_; }
    [[nodiscard]] std::optional<double> seek_target() const { return seek_target_; }

    media_packet(const media_packet &) = delete;
    media_packet &operator=(const media_packet &) = delete;

    media_packet(media_packet &&other) noexcept
    {
        pkt_ = other.pkt_;
        flush_ = other.flush_;
        seek_target_ = other.seek_target_;
        serial_ = other.serial_;
        other.pkt_ = nullptr;
    }

    media_packet &operator=(media_packet &&other) noexcept
    {
        if (this != &other)
        {
            if (pkt_ != nullptr)
            {
                av_packet_free(&pkt_);
            }
            pkt_ = other.pkt_;
            flush_ = other.flush_;
            seek_target_ = other.seek_target_;
            serial_ = other.serial_;
            other.pkt_ = nullptr;
        }
        return *this;
    }

    [[nodiscard]] AVPacket *raw() const { return pkt_; }

    void set_serial(int s) { serial_ = s; }
    [[nodiscard]] int serial() const { return serial_; }

   private:
    bool flush_ = false;
    std::optional<double> seek_target_;
    int serial_ = 0;
    AVPacket *pkt_ = nullptr;
};

class media_frame
{
   public:
    media_frame() { frame_ = av_frame_alloc(); }

    ~media_frame()
    {
        if (frame_ != nullptr)
        {
            av_frame_free(&frame_);
        }
    }

    static std::shared_ptr<media_frame> create_flush()
    {
        auto frame = std::make_shared<media_frame>();
        frame->type_ = frame_type::flush;
        return frame;
    }

    static std::shared_ptr<media_frame> create_eof()
    {
        auto frame = std::make_shared<media_frame>();
        frame->type_ = frame_type::eof;
        return frame;
    }

    [[nodiscard]] bool flush() const { return type_ == frame_type::flush; }
    [[nodiscard]] bool eof() const { return type_ == frame_type::eof; }

    media_frame(const media_frame &) = delete;
    media_frame &operator=(const media_frame &) = delete;

    media_frame(media_frame &&other) noexcept
    {
        frame_ = other.frame_;
        type_ = other.type_;
        serial_ = other.serial_;
        other.frame_ = nullptr;
    }

    media_frame &operator=(media_frame &&other) noexcept
    {
        if (this != &other)
        {
            if (frame_ != nullptr)
            {
                av_frame_free(&frame_);
            }
            frame_ = other.frame_;
            type_ = other.type_;
            serial_ = other.serial_;
            other.frame_ = nullptr;
        }
        return *this;
    }

    [[nodiscard]] AVFrame *raw() const { return frame_; }

    [[nodiscard]] int64_t timestamp() const { return frame_->pts != AV_NOPTS_VALUE ? frame_->pts : frame_->best_effort_timestamp; }
    void set_timestamp(int64_t timestamp)
    {
        frame_->pts = timestamp;
        frame_->best_effort_timestamp = timestamp;
    }

    void set_serial(int s) { serial_ = s; }
    [[nodiscard]] int serial() const { return serial_; }

   private:
    enum class frame_type { data, flush, eof };
    frame_type type_ = frame_type::data;
    int serial_ = 0;
    AVFrame *frame_ = nullptr;
};

#endif
