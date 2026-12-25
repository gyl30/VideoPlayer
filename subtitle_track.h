#ifndef SUBTITLE_TRACK_H
#define SUBTITLE_TRACK_H

#include <QString>
#include <memory>
#include <mutex>
#include <optional>
#include <vector>
#include "ass_renderer.h"
#include "picture_subtitle.h"
#include "stream_name.h"

extern "C"
{
#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
}

// 一条字幕，可以是文本、带特效的 ASS 或图片。内嵌字幕随播放在读取线程中逐条解码，界面线程同时按时间查询。
class subtitle_track
{
   public:
    ~subtitle_track();
    subtitle_track(const subtitle_track &) = delete;
    subtitle_track &operator=(const subtitle_track &) = delete;

    // 不是字幕或无法解码时返回空。engine 为空时 ASS 字幕只显示文字。
    static std::unique_ptr<subtitle_track> from_stream(const AVStream *stream, const std::shared_ptr<ass_engine> &engine = nullptr);
    // 读入整个 srt 或 ass 文件，没有可显示的内容时返回空。
    static std::unique_ptr<subtitle_track> from_file(const QString &path,
                                                     const track_label &label,
                                                     const std::shared_ptr<ass_engine> &engine = nullptr);

    // 包的时间以媒体起点为零。跳转后会重复收到同一条字幕，只保留一份。
    void decode(AVPacket *packet);
    // 指定时刻应显示的文字，多条同时出现时按顺序换行。
    [[nodiscard]] QString text_at(double position) const;
    // 以图像形式显示的字幕，此时 text_at 的文字只供辅助功能使用。
    [[nodiscard]] bool is_drawn() const { return script_ != nullptr || is_picture_; }
    [[nodiscard]] subtitle_image image_at(double position, const subtitle_layout &layout);

    [[nodiscard]] const track_label &label() const { return label_; }
    // 内嵌字幕为空。
    [[nodiscard]] const QString &path() const { return path_; }
    // 来自文件时为 -1。
    [[nodiscard]] int stream_index() const { return stream_index_; }
    [[nodiscard]] bool is_default() const { return is_default_; }

   private:
    struct cue
    {
        double start;
        double end;
        QString text;
    };

    subtitle_track() = default;
    bool open_decoder(const AVStream *stream, const std::shared_ptr<ass_engine> &engine);
    // 图片和 ASS 事件直接保存，返回其中的文字。
    std::optional<cue> decode_cue(AVPacket *packet);

   private:
    track_label label_;
    QString path_;
    int stream_index_ = -1;
    bool is_default_ = false;
    AVCodecContext *codec_ctx_ = nullptr;
    mutable std::mutex mutex_;
    // 按开始时间排列，时间相同的保持原有顺序。
    std::vector<cue> cues_;
    std::unique_ptr<ass_script> script_;
    bool is_picture_ = false;
    picture_subtitle pictures_;
};

#endif
