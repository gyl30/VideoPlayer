#ifndef NVDEC_SESSION_H
#define NVDEC_SESSION_H

#include <memory>
#include <optional>

struct AVBufferRef;

// 驱动关闭最后一个 NVDEC 会话约需 200 毫秒，而 H.264 每次跳转都会重建解码器。
// 直传播放首次清空解码器或切换影片时另开一个最小的会话，占用约 5 MiB 显存，避免每次跳转都等待。
class nvdec_session
{
   public:
    nvdec_session();
    ~nvdec_session();
    nvdec_session(nvdec_session &&) noexcept;
    nvdec_session &operator=(nvdec_session &&) noexcept;
    [[nodiscard]] AVBufferRef *device_ref() const;

    // 已打开时不重复创建。创建失败时跳转仍可用，只是较慢。
    void open(AVBufferRef *device);
    [[nodiscard]] static std::optional<size_t> free_bytes(AVBufferRef *device);
    void reset();

   private:
    struct state;
    std::unique_ptr<state> state_;
};

#endif
