#ifndef DECODER_H
#define DECODER_H

#include <string>
#include <atomic>
#include <optional>
#include "safe_queue.h"
#include "media_objects.h"

extern "C"
{
#include <libavutil/hwcontext.h>
}

class cuda_download_pool
{
   public:
    cuda_download_pool() = default;
    ~cuda_download_pool() { reset(); }
    cuda_download_pool(const cuda_download_pool &) = delete;
    cuda_download_pool &operator=(const cuda_download_pool &) = delete;

    void reset() { av_buffer_pool_uninit(&pool_); }
    void prepare(AVFrame *dst, const AVHWFramesContext &surface, int width, int height);

   private:
    AVBufferPool *pool_ = nullptr;
    int bytes_ = 0;
};

class decoder
{
   public:
    decoder() = default;
    ~decoder();
    decoder(const decoder &) = delete;
    decoder &operator=(const decoder &) = delete;

   public:
    bool open(const AVCodecParameters *par,
              safe_queue<std::shared_ptr<media_packet>> *packet_queue,
              safe_queue<std::shared_ptr<media_frame>> *frame_queue,
              const std::string &name,
              bool try_hardware_decode = true,
              AVRational time_base = AVRational{0, 1});

    // 跳转后等 video 解码到目标再输出音频，避免声音先走、画面被判为落后而丢帧。
    void start_after(const decoder *video) { video_ = video; }

    void run();
    void stop();
    [[nodiscard]] bool using_hardware_decode() const { return using_hw_decode_; }

   private:
    static AVPixelFormat get_hw_format(AVCodecContext *ctx, const AVPixelFormat *pix_fmts);
    bool open_codec_context(bool try_hardware);
    bool reopen_software_decoder();
    void switch_stream(const media_packet &packet);
    void close_codec_context();
    [[nodiscard]] int64_t discard_target(std::optional<double> seconds) const;
    [[nodiscard]] bool precedes_target(media_frame &frame, int64_t target);
    [[nodiscard]] int64_t bridge_time_break(int64_t timestamp, int64_t target);
    [[nodiscard]] std::shared_ptr<media_frame> to_software_frame(const std::shared_ptr<media_frame> &frame);
    void wait_for_video(int serial) const;

   private:
    std::string name_;
    AVCodecContext *codec_ctx_ = nullptr;
    AVCodecParameters *codec_par_ = nullptr;
    safe_queue<std::shared_ptr<media_frame>> *frame_queue_ = nullptr;
    safe_queue<std::shared_ptr<media_packet>> *packet_queue_ = nullptr;
    cuda_download_pool downloads_;
    AVPixelFormat hw_pix_fmt_ = AV_PIX_FMT_NONE;
    AVHWDeviceType hw_device_type_ = AV_HWDEVICE_TYPE_NONE;
    AVRational time_base_{0, 1};
    // 换流后所用的流，未换过时为 -1。
    int stream_index_ = -1;
    // 以下三项仅用于跳转后丢弃目标之前的声音，单位为 time_base_。
    int64_t audio_shift_ = 0;
    int64_t discarded_end_ = AV_NOPTS_VALUE;
    int64_t break_offset_ = 0;
    const decoder *video_ = nullptr;
    std::atomic<int> reached_serial_{0};
    bool video_decoder_ = false;
    // 显卡不支持这种编码或显存不足，须改用软件解码。
    bool hw_rejected_ = false;
    // 硬解失败后解码线程会切换到软解，界面可随时读取当前状态。
    std::atomic<bool> using_hw_decode_{false};
    std::atomic<bool> aborted_{false};
};

#endif
