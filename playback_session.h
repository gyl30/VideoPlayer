#ifndef PLAYBACK_SESSION_H
#define PLAYBACK_SESSION_H

#include <QList>
#include <QObject>
#include <QString>
#include <algorithm>
#include <chrono>
#include <future>
#include <memory>
#include <optional>
#include <string>
#include <thread>
#include <vector>
#include "thumbnail_reader.h"
#include "av_clock.h"
#include "decoder.h"
#include "demuxer.h"
#include "media_objects.h"
#include "safe_queue.h"
#include "sdl_audio_backend.h"
#include "stream_name.h"
#include "subtitle_track.h"
#include "video_sync_thread.h"

struct playback_resources
{
    nvdec_session video;
    std::unique_ptr<sdl_audio_backend> audio;
};

struct playback_options
{
    bool hardware_decode = false;
    double rate = 1.0;
    int volume = 0;
    // 影片有多条音轨时希望使用的一条，找不到时自动选择。
    track_label audio = {};
    bool deinterlace = true;
    bool cuda_output = false;
};

struct playback_statistics
{
    quint64 output_frames = 0;
    quint64 late_frames = 0;
    struct queue_usage
    {
        size_t count;
        size_t capacity;
    };
    queue_usage video;
    queue_usage audio;
};

struct audio_track
{
    int stream_index = -1;
    track_label label;
    // 没有名称时用序号代替，并附上编码和声道数。
    QString description;
};

// 一次播放所需的队列、解码器、时钟和线程，析构时全部停止。
// 信号总在所属线程发出，对象销毁后不会再有残留的画面或跳转通知。
class playback_session : public QObject
{
    Q_OBJECT

   public:
    playback_session() = default;
    // 切片时只探测输入，等上一部影片交回设备后再开解码器。冷启动可直接指定解码方式。
    explicit playback_session(const std::string &path, std::optional<bool> hardware_decode = std::nullopt);
    ~playback_session() override;

    [[nodiscard]] bool probing(std::chrono::milliseconds budget) const;
    void cancel_probe();
    [[nodiscard]] bool prepared_for(const std::string &path, bool hardware_decode) const;

    bool open(const std::string &path, const playback_options &options, playback_resources resources = {});
    [[nodiscard]] playback_resources release_resources();

    [[nodiscard]] const demuxer &media() const { return demuxer_; }
    [[nodiscard]] bool has_video() const { return demuxer_.video_index() >= 0; }
    [[nodiscard]] bool using_hardware_decode() const { return video_decoder_.using_hardware_decode(); }
    [[nodiscard]] double position() const { return std::min(clock_.get(), k_max_media_seconds); }
    [[nodiscard]] bool finished() const;
    [[nodiscard]] playback_statistics statistics() const;
    // 可切换的音轨，没有声音输出时为空。
    [[nodiscard]] QList<audio_track> audio_tracks() const;
    // 同名的字幕文件在前，内嵌的字幕在后。
    [[nodiscard]] const std::vector<std::unique_ptr<subtitle_track>> &subtitles() const { return subtitles_; }
    // 载入一个字幕文件并返回它的序号，已载入过的重新读取，无法读取时返回 -1。
    int load_subtitle(const QString &path);

    void use_host_frames() { video_decoder_.set_cuda_output(false); }
    void set_paused(bool paused);
    void set_rate(double rate);
    void set_volume(int percent);
    void set_deinterlace(bool enabled);
    // 暂停时逐帧前进；后退须跳转到当前画面开始之前。
    void step_forward();
    [[nodiscard]] bool replay_previous();
    // 紧挨当前画面之前的时刻，跳转尚未完成时为空。
    [[nodiscard]] std::optional<double> previous_frame_position() const;
    enum class seek_mode { direct, browse };
    void prepare_preview(double target);
    void cancel_preparation();
    seek_mode seek(double target, seek_mode mode = seek_mode::direct);
    // 换用另一条音轨，随后须跳转到要继续播放的位置才会生效。
    void select_audio(int stream_index)
    {
        demuxer_.select_audio(stream_index);
        audio_sync_ = audio_sync::reload;
    }
    // 声音相对画面推后的秒数，负数为提前，同样在跳转后生效。
    void set_audio_delay(double seconds)
    {
        demuxer_.set_audio_delay(seconds);
        audio_sync_ = audio_sync::reload;
    }

   signals:
    void frame_ready(std::shared_ptr<media_frame> frame);
    void seek_finished(bool success, double position);

   private:
    void stop_threads();
    bool open_input(const std::string &path);
    bool open_video(bool hardware_decode, nvdec_session *previous);
    bool open_audio(const playback_options &options, std::unique_ptr<sdl_audio_backend> output);
    [[nodiscard]] QList<audio_track> playable_audio_tracks() const;
    void open_subtitles(const std::string &path);
    void start_threads(const playback_options &options);
    void queue_latest_video_frame(std::shared_ptr<media_frame> frame);
    void deliver_video_frame();

   private:
    safe_queue<std::shared_ptr<media_packet>> video_packets_{
        100, 16 * 1024 * 1024, [](const auto &packet) -> size_t { return packet && packet->raw() ? std::max(0, packet->raw()->size) : 0; }};
    safe_queue<std::shared_ptr<media_packet>> audio_packets_{100};
    safe_queue<std::shared_ptr<media_frame>> video_frames_{16, video_budget::host_bytes, video_budget::host_size};
    std::shared_ptr<media_frame> pending_video_frame_;
    enum class audio_sync { aligned, video_advanced, reload };
    audio_sync audio_sync_ = audio_sync::aligned;
    std::optional<int64_t> buffered_target_;
    std::optional<int> pending_seek_serial_;
    struct prepared_picture
    {
        double target;
        std::shared_ptr<seek_preview> frames;
    };
    std::unique_ptr<thumbnail_reader> preview_reader_;
    std::optional<prepared_picture> prepared_picture_;
    std::shared_ptr<seek_preview> browsing_;
    safe_queue<std::shared_ptr<media_frame>> audio_frames_{64};
    av_clock clock_;
    demuxer demuxer_;
    // 编译时没有 libass 则为空，ASS 字幕退回纯文字。
    std::shared_ptr<ass_engine> ass_engine_;
    // 仅所属线程使用，读取线程另有内嵌字幕的列表。
    std::vector<std::unique_ptr<subtitle_track>> subtitles_;
    decoder video_decoder_;
    decoder audio_decoder_;
    // 没有对应的流或设备不可用时为空。
    std::unique_ptr<sdl_audio_backend> audio_backend_;
    std::unique_ptr<video_sync_thread> sync_thread_;
    std::thread demux_thread_;
    std::thread video_decoder_thread_;
    std::thread audio_decoder_thread_;

    struct startup_input
    {
        std::string path;
        std::optional<bool> hardware_decode;
        std::future<bool> ready;
    };
    std::optional<startup_input> startup_;
};

#endif
