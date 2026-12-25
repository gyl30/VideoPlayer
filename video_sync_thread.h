#ifndef VIDEO_SYNC_THREAD_H
#define VIDEO_SYNC_THREAD_H

#include <QThread>
#include "av_clock.h"
#include "deinterlacer.h"
#include "safe_queue.h"
#include "video_scaler.h"
#include "media_objects.h"

class video_sync_thread : public QThread
{
    Q_OBJECT

   public:
    video_sync_thread(safe_queue<std::shared_ptr<media_frame>> *frame_queue,
                      safe_queue<std::shared_ptr<media_packet>> *packet_queue,
                      AVRational tb,
                      av_clock *clk,
                      QObject *parent = nullptr);

   public:
    void stop();
    void paused(bool p);
    // 去除隔行画面的梳齿纹，从下一帧起生效。
    void set_deinterlace(bool enabled) { deinterlace_.store(enabled); }
    [[nodiscard]] bool finished() const;

   protected:
    void run() override;

   signals:
    void frame_ready(std::shared_ptr<media_frame> frame);

   private:
    double frame_position(const media_frame &frame);

   private:
    std::atomic<int> finished_serial_{-1};
    video_scaler scaler_;
    deinterlacer deinterlacer_;
    std::atomic<bool> deinterlace_{true};
    av_clock *clock_ = nullptr;
    AVRational time_base_{0, 1};
    std::atomic<bool> paused_{false};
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
