#ifndef SDL_AUDIO_BACKEND_H
#define SDL_AUDIO_BACKEND_H

#include <SDL.h>
#include <atomic>
#include <condition_variable>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <memory>
#include <mutex>
#include <thread>
#include <string>
#include <vector>
#include <cmath>
#include "av_clock.h"
#include "safe_queue.h"
#include "media_objects.h"

extern "C"
{
#include <libavfilter/avfilter.h>
}

class sdl_audio_backend
{
   public:
    sdl_audio_backend() = default;

    ~sdl_audio_backend();

   public:
    bool init(safe_queue<std::shared_ptr<media_frame>> *frame_queue,
              safe_queue<std::shared_ptr<media_packet>> *packet_queue,
              AVRational tb,
              av_clock *clk);
    void pause(bool p) const;
    void set_playback_rate(double rate);
    // 超过 100 时放大，过响的部分平滑压低。
    void set_volume(int percent);
    [[nodiscard]] bool align_paused(double target);
    // 在解复用器更新包序号后调用，暂停时也要唤醒等待空间的处理线程。
    void discard_stale_audio();
    void detach();
    void close();
    [[nodiscard]] bool finished();

   private:
    struct pcm_chunk
    {
        std::vector<uint8_t> data;
        size_t offset = 0;
        double pts = 0.0;
        int serial = -1;
        double playback_rate = 1.0;
    };

    bool open_device();
    static void audio_callback_static(void *userdata, Uint8 *stream, int len);
    void audio_callback(Uint8 *stream, int len);
    void drop_stale_chunks();
    void locate_playback_position(const pcm_chunk &chunk, double buffer_seconds);
    void process_audio();
    void process_frame(AVFrame *frame, int serial);
    bool advance_timeline(const AVFrame *frame);
    void finish_stream(int serial);
    void reset_timeline();
    void wait_for_frame();
    void drain_filter_graph(int serial);
    void queue_filtered_frames(int serial);
    void queue_pcm(const AVFrame *frame, int serial);
    void clear_pcm_queue();
    void destroy_filter_graph();
    void configure_filter_graph(const AVFrame *frame);
    bool create_filter_graph(const std::string &source_args, const std::string &filters);
    void update_filter_playback_rate(double playback_rate);

   private:
    static constexpr int k_output_sample_rate = 44100;
    static constexpr int k_output_channels = 2;
    static constexpr int k_output_bytes_per_frame = 4;
    static constexpr int k_output_chunk_frames = 512;
    // 已入队的 PCM 倍速不可再变，队列长度决定了切换倍速的生效延迟；解码后的帧另有上游队列缓冲。
    static constexpr size_t k_max_pcm_queue_bytes = static_cast<size_t>(k_output_sample_rate * k_output_bytes_per_frame * 15 / 100);

    // 约两个设备缓冲区，低于此值即视为断粮。
    static constexpr size_t k_starving_pcm_bytes = static_cast<size_t>(2048 * k_output_bytes_per_frame);

    AVRational time_base_{0, 1};
    av_clock *clock_ = nullptr;
    SDL_AudioDeviceID audio_dev_ = 0;
    std::thread process_thread_;
    std::atomic<bool> stop_{false};
    std::atomic<int> finished_serial_{-1};
    std::atomic<double> finished_pts_{0.0};
    std::atomic<double> playback_rate_{1.0};
    std::atomic<float> gain_{1.0F};
    std::mutex pcm_mutex_;
    std::condition_variable pcm_cond_;
    std::deque<pcm_chunk> pcm_queue_;
    size_t queued_pcm_bytes_ = 0;
    // 下一个写入设备的采样所对应的媒体时间，受 pcm_mutex_ 保护。
    double position_ = 0.0;
    int position_serial_ = -1;
    // 以下时间轴与滤镜状态仅处理线程使用。atempo 会滞留采样，输入与输出的媒体时间需分别记录。
    bool timeline_valid_ = false;
    int timeline_serial_ = -1;
    double input_end_ = 0.0;
    double output_end_ = 0.0;
    AVFilterGraph *filter_graph_ = nullptr;
    AVFilterContext *buffersrc_ctx_ = nullptr;
    AVFilterContext *buffersink_ctx_ = nullptr;
    std::string filter_source_args_;
    double filter_playback_rate_ = 1.0;
    safe_queue<std::shared_ptr<media_frame>> *frame_queue_ = nullptr;
    safe_queue<std::shared_ptr<media_packet>> *packet_queue_ = nullptr;
};

#endif
