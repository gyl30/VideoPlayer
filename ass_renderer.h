#ifndef ASS_RENDERER_H
#define ASS_RENDERER_H

#include <QByteArray>
#include <memory>
#include <mutex>
#include "subtitle_image.h"

struct ass_library;
struct ass_renderer;
struct ass_track;

// 同一媒体的 ASS 字幕共用的字体和绘制环境，编译时没有 libass 则无法创建。
class ass_engine
{
   public:
    static std::shared_ptr<ass_engine> create();
    ~ass_engine();
    ass_engine(const ass_engine &) = delete;
    ass_engine &operator=(const ass_engine &) = delete;

    // 影片附带的字体，须在首次绘制之前加入。
    void add_font(const QByteArray &name, const char *data, int size);

   private:
    friend class ass_script;
    ass_engine() = default;
    bool prepare_renderer();

   private:
    // libass 的各对象不能同时在多个线程中使用。
    std::mutex mutex_;
    ass_library *library_ = nullptr;
    ass_renderer *renderer_ = nullptr;
    // 上次绘制的字幕，换了一条时不能沿用“没有变化”的结论。
    const ass_track *last_track_ = nullptr;
};

// 一条带样式和特效的 ASS 字幕。
class ass_script
{
   public:
    ass_script(std::shared_ptr<ass_engine> engine, const QByteArray &header);
    ~ass_script();
    ass_script(const ass_script &) = delete;
    ass_script &operator=(const ass_script &) = delete;

    // 事件为解码器输出的格式，首个字段是读取序号，重复的序号会被忽略。
    void add_event(const char *event, double start, double duration);
    [[nodiscard]] const subtitle_image &render(double position, const subtitle_layout &layout);

   private:
    std::shared_ptr<ass_engine> engine_;
    ass_track *track_ = nullptr;
    subtitle_layout layout_;
    subtitle_image image_;
};

#endif
