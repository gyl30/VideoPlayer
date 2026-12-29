#ifndef THUMBNAIL_READER_H
#define THUMBNAIL_READER_H

#include <QCache>
#include <QImage>
#include <QObject>
#include <QSize>
#include <atomic>
#include <condition_variable>
#include <mutex>
#include <string>
#include <thread>
#include "video_scaler.h"

extern "C"
{
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
}

// 为进度条提供小图。另行打开文件并在后台线程解码，与播放互不影响；只解码关键帧，画面可能略早于所指时间。
class thumbnail_reader : public QObject
{
    Q_OBJECT

   public:
    struct source
    {
        std::string path;
        int stream_index = -1;
        int rotation = 0;
        AVRational sample_aspect{0, 1};
    };

    // box 为小图的最大尺寸，按画面比例缩放到其中。
    thumbnail_reader(source media, const QSize &box) : source_(std::move(media)), box_(box) {}
    ~thumbnail_reader() override;

    // 来不及处理的旧请求会被新请求取代，首次请求时才打开文件。
    void request(double seconds);

   signals:
    void ready(const QImage &image);

   private:
    void run();
    [[nodiscard]] bool superseded() const { return stopped_.load() || processing_ != requested_.load(); }
    [[nodiscard]] bool open();
    [[nodiscard]] QImage read(double seconds);
    [[nodiscard]] bool read_keyframe(AVPacket *packet) const;
    [[nodiscard]] QImage decode(const AVPacket *packet);
    [[nodiscard]] QImage render(const AVFrame *frame);

   private:
    const source source_;
    const QSize box_;
    std::thread thread_;
    std::mutex mutex_;
    std::condition_variable condition_;
    double seconds_ = 0.0;
    std::atomic<quint64> requested_{0};
    std::atomic<bool> stopped_{false};
    // 以下仅后台线程使用。
    quint64 processing_ = 0;
    AVFormatContext *format_ = nullptr;
    AVCodecContext *codec_ = nullptr;
    video_scaler scaler_;
    // 不同目标时间可以落在同一关键帧，图片只按实际占用计费一次。
    QCache<int64_t, int64_t> keyframes_{4096};
    QCache<int64_t, QImage> images_{20 * 1024 * 1024};
};

#endif
