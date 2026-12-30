#ifndef VIDEO_SYNC_THREAD_H
#define VIDEO_SYNC_THREAD_H

#include <QThread>
#include <atomic>
#include <condition_variable>
#include <mutex>
#include <optional>
#include "av_clock.h"
#include "deinterlacer.h"
#include "frame_history.h"
#include "safe_queue.h"
#include "video_scaler.h"
#include "media_objects.h"

class video_sync_thread : public QThread
{
    Q_OBJECT

   public:
    enum class clock_source { video, audio };

    video_sync_thread(safe_queue<std::shared_ptr<media_frame>> *frame_queue,
                      safe_queue<std::shared_ptr<media_packet>> *packet_queue,
                      AVRational tb,
                      av_clock *clk,
                      clock_source source,
                      QObject *parent = nullptr);

   public:
    void stop();
    void paused(bool p);
    // 去除隔行画面的梳齿纹，从下一帧起生效。
    void set_deinterlace(bool enabled) { deinterlace_.store(enabled); }
    // 暂停时再显示一帧。
    void step();
    [[nodiscard]] std::shared_ptr<media_frame> replay_step(bool forward);
    [[nodiscard]] bool rewound() const;
    void clock_changed();
    // 仅在暂停且目标时间戳已预读时复用画面，不移动解复用器。
    [[nodiscard]] std::optional<int64_t> try_seek_buffered(double target);
    // 当前画面的开始时间，跳转后的画面尚未显示时为空。
    [[nodiscard]] std::optional<double> shown_frame_start() const;
    [[nodiscard]] bool finished() const;

    // 按播放会话累计。跳转淘汰的旧帧、刷新和结束标记都不参与统计。
    [[nodiscard]] quint64 output_frames() const { return output_frames_.load(std::memory_order_relaxed); }
    [[nodiscard]] quint64 late_frames() const { return late_frames_.load(std::memory_order_relaxed); }

   protected:
    void run() override;

   signals:
    void frame_ready(std::shared_ptr<media_frame> frame);

   private:
    double frame_position(const media_frame &frame);

   private:
    std::atomic<quint64> output_frames_{0};
    std::atomic<quint64> late_frames_{0};
    std::atomic<int> finished_serial_{-1};
    mutable std::mutex control_;
    std::condition_variable changed_;
    // 已有画面输出的序号；与包队列不一致说明跳转后的首帧还没显示，暂停时也要放行这一帧。
    int shown_serial_ = -1;
    double shown_start_ = 0.0;
    frame_history history_;
    int pending_steps_ = 0;
    int64_t pending_seek_pts_ = AV_NOPTS_VALUE;
    video_scaler scaler_;
    deinterlacer deinterlacer_;
    std::atomic<bool> deinterlace_{true};
    av_clock *clock_ = nullptr;
    const clock_source source_;
    AVRational time_base_{0, 1};
    bool paused_ = false;
    safe_queue<std::shared_ptr<media_frame>> *frame_queue_ = nullptr;
    safe_queue<std::shared_ptr<media_packet>> *packet_queue_ = nullptr;

    // 上一帧的原始时间、换算后的播放时间、声明的时长和与前一帧的间隔，均以秒为单位。
    bool timeline_valid_ = false;
    double last_timestamp_ = 0.0;
    double last_position_ = 0.0;
    double last_duration_ = 0.0;
    double last_interval_ = 0.0;
};

#endif
