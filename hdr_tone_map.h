#ifndef HDR_TONE_MAP_H
#define HDR_TONE_MAP_H

#include <QImage>
#include <QMatrix3x3>

extern "C"
{
#include <libavutil/frame.h>
}

// 把 HDR 画面换算到普通显示器的亮度和色域。
struct hdr_parameters
{
    enum class curve
    {
        none = 0,
        pq = 1,
        hlg = 2,
    };

    curve transfer = curve::none;
    // 影片最高亮度与普通白色的比值。
    float peak = 1.0F;
    // 影片色域到 BT.709 的线性转换。
    QMatrix3x3 gamut;
};

[[nodiscard]] bool is_hdr_transfer(AVColorTransferCharacteristic transfer);
[[nodiscard]] hdr_parameters read_hdr_parameters(const AVFrame *frame);

// 着色器中的同一套换算：提供 vec3 tone_map(vec3)，并需要 hdrTransfer、hdrPeak、hdrGamut 三个参数。
extern const char *const k_tone_map_shader;

// 逐像素换算 RGBA64 图像，用于截图。
void tone_map_image(QImage &image, const hdr_parameters &parameters);

#endif
