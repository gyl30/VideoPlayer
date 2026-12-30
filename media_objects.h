#ifndef MEDIA_OBJECTS_H
#define MEDIA_OBJECTS_H

#include <limits>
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

// 超出这两个范围的跳变是时间戳断裂而非真实空洞，此时音视频都接着连续播放，两者须用同一标准才能保持同步。
constexpr double k_max_gap_seconds = 600.0;
constexpr double k_max_overlap_seconds = 1.0;

// 界面以 int 秒表示时间，更大的值只会来自损坏的文件。
constexpr double k_max_media_seconds = std::numeric_limits<int>::max();

class seek_preview;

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
        avcodec_parameters_free(&codec_par_);
    }

    static std::shared_ptr<media_packet> create_flush(std::optional<double> seek_target = std::nullopt, double audio_shift = 0.0,
                                                       std::shared_ptr<seek_preview> preview = {})
    {
        auto pkt = std::make_shared<media_packet>();
        pkt->flush_ = true;
        pkt->seek_target_ = seek_target;
        pkt->audio_shift_ = audio_shift;
        pkt->preview_ = std::move(preview);
        return pkt;
    }

    [[nodiscard]] std::shared_ptr<seek_preview> take_preview() { return std::move(preview_); }
    [[nodiscard]] bool flush() const { return flush_; }
    [[nodiscard]] std::optional<double> seek_target() const { return seek_target_; }
    // 声音包的时间戳已推后的秒数。
    [[nodiscard]] double audio_shift() const { return audio_shift_; }

    media_packet(const media_packet &) = delete;
    media_packet &operator=(const media_packet &) = delete;

    [[nodiscard]] AVPacket *raw() const { return pkt_; }

    // 换流后随清空包送达解码器，流序号记录在包中。
    bool set_stream(const AVStream *stream)
    {
        pkt_->stream_index = stream->index;
        codec_par_ = avcodec_parameters_alloc();
        return codec_par_ != nullptr && avcodec_parameters_copy(codec_par_, stream->codecpar) >= 0;
    }
    [[nodiscard]] const AVCodecParameters *codec_par() const { return codec_par_; }

    void set_serial(int s) { serial_ = s; }
    [[nodiscard]] int serial() const { return serial_; }

   private:
    std::shared_ptr<seek_preview> preview_;
    bool flush_ = false;
    std::optional<double> seek_target_;
    double audio_shift_ = 0.0;
    int serial_ = 0;
    AVPacket *pkt_ = nullptr;
    AVCodecParameters *codec_par_ = nullptr;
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

    [[nodiscard]] AVFrame *raw() const { return frame_; }

    [[nodiscard]] int64_t timestamp() const { return frame_->pts != AV_NOPTS_VALUE ? frame_->pts : frame_->best_effort_timestamp; }
    void set_timestamp(int64_t timestamp)
    {
        frame_->pts = timestamp;
        frame_->best_effort_timestamp = timestamp;
    }

    // 跳转后首帧的时间改为目标时刻，这里保留它原本的开始时间。
    void retime(int64_t timestamp)
    {
        start_offset_ = this->timestamp() != AV_NOPTS_VALUE ? timestamp - this->timestamp() : 0;
        set_timestamp(timestamp);
    }
    [[nodiscard]] int64_t start_offset() const { return start_offset_; }

    void set_serial(int s) { serial_ = s; }
    [[nodiscard]] int serial() const { return serial_; }

   private:
    enum class frame_type { data, flush, eof };
    frame_type type_ = frame_type::data;
    int serial_ = 0;
    int64_t start_offset_ = 0;
    AVFrame *frame_ = nullptr;
};

#endif
