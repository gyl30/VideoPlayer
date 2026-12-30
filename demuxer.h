#ifndef DEMUXER_H
#define DEMUXER_H

#include <condition_variable>
#include <deque>
#include <string>
#include <vector>
#include <atomic>
#include <functional>
#include <mutex>
#include <QList>
#include <QString>
#include "safe_queue.h"
#include "media_objects.h"

struct media_chapter
{
    double start = 0.0;
    // 没有标题时用序号代替。
    QString title;
};

class demuxer
{
   public:
    demuxer() = default;
    ~demuxer();
    demuxer(const demuxer &) = delete;
    demuxer &operator=(const demuxer &) = delete;

   public:
    bool open(const std::string &url, safe_queue<std::shared_ptr<media_packet>> *v_q, 
              safe_queue<std::shared_ptr<media_packet>> *a_q);
    void seek(double seconds, std::shared_ptr<seek_preview> preview = {});

    void stop();
    void run();

    // 音频无法播放时调用，须在 run 之前；此后音频流视同不存在，避免无人消费的队列堵住读取。
    void disable_audio();
    // 指定开始播放时的音频流，须在 run 之前调用。
    void set_initial_audio(int stream_index);
    // 换用另一条音频流，在下一次跳转时生效。
    void select_audio(int stream_index);
    // 声音相对画面推后的秒数，负数为提前，在下一次跳转时生效。
    void set_audio_delay(double seconds) { audio_delay_.store(seconds); }

    void set_seek_cb(std::function<void(bool, double, int)> cb);
    // 在读取线程中收到全部字幕流的包，须在 run 之前设置。
    void set_subtitle_cb(std::function<void(AVPacket *)> cb);

   public:
    [[nodiscard]] int video_index() const;
    [[nodiscard]] int audio_index() const;
    [[nodiscard]] int stream_count() const;
    [[nodiscard]] const AVStream *stream(int stream_index) const;
    [[nodiscard]] bool is_attached_picture(int stream_index) const;
    [[nodiscard]] double duration() const;
    // 按时间排列的章节。
    [[nodiscard]] QList<media_chapter> chapters() const;
    [[nodiscard]] QString format_name() const;
    [[nodiscard]] AVRational time_base(int stream_index) const;
    [[nodiscard]] AVRational frame_rate(int stream_index) const;
    // 顺时针旋转角度，取值为 0、90、180、270。
    [[nodiscard]] int rotation(int stream_index) const;
    // 容器记录的像素宽高比，没有记录时分子为 0。
    [[nodiscard]] AVRational sample_aspect_ratio(int stream_index) const;
    [[nodiscard]] AVCodecParameters *codec_par(int stream_index) const;
    [[nodiscard]] bool eof_reached() const;

   private:
    static int interrupt_cb(void *ctx);
    void remove_start_offset(AVPacket *packet) const;
    void shift_audio(AVPacket *packet) const;
    bool push_audio(const std::shared_ptr<media_packet> &pkt);
    int seek_file(int64_t position);
    int seek_to_keyframe(int64_t target);
    bool probe_keyframe(int64_t target, int64_t limit);

   private:
    std::string url_;
    int video_index_ = -1;
    std::atomic<int> audio_index_{-1};
    std::atomic<int> requested_audio_index_{-1};
    // 各音频流的包都换算到最初那条流的时间单位，换流后解码和输出无需改动。
    AVRational audio_time_base_{0, 1};
    bool audio_switched_ = false;
    std::atomic<double> audio_delay_{0.0};
    // 已生效的推后时间，仅读取线程使用。
    double audio_shift_ = 0.0;
    AVFormatContext *fmt_ctx_ = nullptr;
    int64_t start_time_ = 0;
    std::deque<std::shared_ptr<media_packet>> probed_packets_;
    std::atomic<double> seek_req_{-1.0};
    std::mutex seek_mutex_;
    std::shared_ptr<seek_preview> preview_;
    std::condition_variable seek_changed_;

    std::atomic<bool> abort_{false};
    std::atomic<bool> eof_reached_{false};
    safe_queue<std::shared_ptr<media_packet>> *video_queue_ = nullptr;
    safe_queue<std::shared_ptr<media_packet>> *audio_queue_ = nullptr;

    std::function<void(bool, double, int)> seek_cb_ = nullptr;
    std::function<void(AVPacket *)> subtitle_cb_ = nullptr;
};

#endif
