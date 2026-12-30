#ifndef THUMBNAIL_READER_H
#define THUMBNAIL_READER_H

#include <QCache>
#include <QImage>
#include <QObject>
#include <QSize>
#include <atomic>
#include <condition_variable>
#include <mutex>
#include <optional>
#include <string>
#include <thread>
#include "image_buffer_pool.h"
#include "video_scaler.h"
#include "seek_preview.h"

extern "C"
{
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
}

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
    [[nodiscard]] static bool supports_exact(const AVCodecParameters *par);
    void request_exact(double seconds, std::shared_ptr<seek_preview> preview);
    void cancel_exact();

   signals:
    void ready(const QImage &image);

   private:
    struct request_slot
    {
        std::optional<double> pending;
        std::atomic<quint64> serial{0};
    };
    void submit(request_slot &slot, double seconds, std::shared_ptr<seek_preview> preview = {});
    void run();
    void release_decoder();
    [[nodiscard]] bool superseded() const { return stopped_.load() || processing_ != active_->serial.load(); }
    [[nodiscard]] bool open();
    [[nodiscard]] QImage read(double seconds);
    void read_exact(double seconds, seek_preview &preview);
    [[nodiscard]] bool read_keyframe(AVPacket *packet) const;
    [[nodiscard]] bool prepare_thumbnail_decoder();
    [[nodiscard]] QImage decode(const AVPacket *packet);
    [[nodiscard]] QImage render(const AVFrame *frame);

   private:
    const source source_;
    const QSize box_;
    std::thread thread_;
    std::mutex mutex_;
    std::condition_variable condition_;
    request_slot thumbnail_;
    request_slot exact_;
    std::shared_ptr<seek_preview> preview_;
    std::atomic<bool> stopped_{false};
    // 以下仅后台线程使用。
    request_slot *active_ = nullptr;
    quint64 processing_ = 0;
    AVFormatContext *format_ = nullptr;
    AVCodecContext *codec_ = nullptr;
    // 有效时 codec_ 和文件读头都停在同一次精确预览的解码序列中。
    int64_t exact_pts_ = AV_NOPTS_VALUE;
    image_buffer_pool exact_buffers_;
    video_scaler scaler_;
    // 不同目标时间可以落在同一关键帧，图片只按实际占用计费一次。
    QCache<int64_t, int64_t> keyframes_{4096};
    QCache<int64_t, QImage> images_{20 * 1024 * 1024};
};

#endif
