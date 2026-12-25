#include <algorithm>
#include <cmath>
#include <vector>
#include "hdr_tone_map.h"

extern "C"
{
#include <libavutil/mastering_display_metadata.h>
}

namespace
{
// 普通白色对应的亮度，取自 ITU-R BT.2408。
constexpr double k_white_nits = 203.0;
constexpr double k_default_peak_nits = 1000.0;
constexpr double k_max_nits = 10000.0;
constexpr double k_hlg_gamma = 1.2;
constexpr float k_output_gamma = 1.0F / 2.2F;
// 低于此值的亮度保持原样，以上平滑压缩到白色以内。
constexpr float k_linear_limit = 0.3F;

double read_peak_nits(const AVFrame *frame)
{
    if (const AVFrameSideData *side = av_frame_get_side_data(frame, AV_FRAME_DATA_CONTENT_LIGHT_LEVEL); side != nullptr)
    {
        if (const auto *light = reinterpret_cast<const AVContentLightMetadata *>(side->data); light->MaxCLL > 0)
        {
            return light->MaxCLL;
        }
    }
    if (const AVFrameSideData *side = av_frame_get_side_data(frame, AV_FRAME_DATA_MASTERING_DISPLAY_METADATA); side != nullptr)
    {
        const auto *display = reinterpret_cast<const AVMasteringDisplayMetadata *>(side->data);
        if (display->has_luminance != 0 && display->max_luminance.num > 0 && display->max_luminance.den > 0)
        {
            return av_q2d(display->max_luminance);
        }
    }
    return k_default_peak_nits;
}

float pq_to_linear(float value)
{
    const float power = std::pow(value, 1.0F / 78.84375F);
    const float ratio = std::max(power - 0.8359375F, 0.0F) / (18.8515625F - 18.6875F * power);
    return std::pow(ratio, 1.0F / 0.1593017578125F) * static_cast<float>(k_max_nits / k_white_nits);
}

float hlg_to_scene(float value)
{
    return value <= 0.5F ? value * value / 3.0F : (std::exp((value - 0.55991073F) / 0.17883277F) + 0.28466892F) / 12.0F;
}

float compress(float level, float peak)
{
    if (level <= k_linear_limit || peak <= 1.0F)
    {
        return level;
    }
    constexpr float j = k_linear_limit;
    const float a = -j * j * (peak - 1.0F) / (j * j - 2.0F * j + peak);
    const float b = (j * j - 2.0F * j * peak + peak) / std::max(peak - 1.0F, 0.000001F);
    return (b * b + 2.0F * b * j + j * j) / (b - a) * (level + a) / (level + b);
}
}    // namespace

const char *const k_tone_map_shader =
    "uniform int hdrTransfer;\n"
    "uniform float hdrPeak;\n"
    "uniform mat3 hdrGamut;\n"
    "vec3 pq_to_linear(vec3 value) {\n"
    "    vec3 power = pow(value, vec3(1.0 / 78.84375));\n"
    "    vec3 ratio = max(power - 0.8359375, 0.0) / (18.8515625 - 18.6875 * power);\n"
    "    return pow(ratio, vec3(1.0 / 0.1593017578125)) * (10000.0 / 203.0);\n"
    "}\n"
    "vec3 hlg_to_linear(vec3 value) {\n"
    "    vec3 low = value * value / 3.0;\n"
    "    vec3 high = (exp((value - 0.55991073) / 0.17883277) + 0.28466892) / 12.0;\n"
    "    vec3 scene = mix(low, high, step(0.5, value));\n"
    "    float luminance = max(dot(scene, vec3(0.2627, 0.6780, 0.0593)), 0.000001);\n"
    "    return scene * pow(luminance, 0.2) * hdrPeak;\n"
    "}\n"
    "float compress(float level) {\n"
    "    const float j = 0.3;\n"
    "    if (level <= j || hdrPeak <= 1.0) return level;\n"
    "    float a = -j * j * (hdrPeak - 1.0) / (j * j - 2.0 * j + hdrPeak);\n"
    "    float b = (j * j - 2.0 * j * hdrPeak + hdrPeak) / max(hdrPeak - 1.0, 0.000001);\n"
    "    return (b * b + 2.0 * b * j + j * j) / (b - a) * (level + a) / (level + b);\n"
    "}\n"
    "vec3 tone_map(vec3 value) {\n"
    "    if (hdrTransfer == 0) return value;\n"
    "    vec3 linear = hdrTransfer == 1 ? pq_to_linear(value) : hlg_to_linear(value);\n"
    "    linear = max(hdrGamut * linear, 0.0);\n"
    "    float level = max(max(linear.r, linear.g), linear.b);\n"
    "    if (level > 0.0) linear *= compress(level) / level;\n"
    "    return pow(clamp(linear, 0.0, 1.0), vec3(1.0 / 2.2));\n"
    "}\n";

bool is_hdr_transfer(AVColorTransferCharacteristic transfer)
{
    return transfer == AVCOL_TRC_SMPTE2084 || transfer == AVCOL_TRC_ARIB_STD_B67;
}

hdr_parameters read_hdr_parameters(const AVFrame *frame)
{
    hdr_parameters result;
    if (!is_hdr_transfer(frame->color_trc))
    {
        return result;
    }
    // HLG 的亮度随显示器而定，按标称的 1000 尼特换算。
    const bool pq = frame->color_trc == AVCOL_TRC_SMPTE2084;
    result.transfer = pq ? hdr_parameters::curve::pq : hdr_parameters::curve::hlg;
    result.peak = static_cast<float>((pq ? std::clamp(read_peak_nits(frame), k_white_nits, k_max_nits) : k_default_peak_nits) / k_white_nits);
    // 没有标记色域的 HDR 影片按标准的 BT.2020 处理。
    if (frame->color_primaries == AVCOL_PRI_BT2020 || frame->color_primaries == AVCOL_PRI_UNSPECIFIED)
    {
        constexpr float values[] = {1.6605F, -0.5876F, -0.0728F, -0.1246F, 1.1329F, -0.0083F, -0.0182F, -0.1006F, 1.1187F};
        result.gamut = QMatrix3x3(values);
    }
    return result;
}

void tone_map_image(QImage &image, const hdr_parameters &parameters)
{
    if (parameters.transfer == hdr_parameters::curve::none)
    {
        return;
    }
    const bool pq = parameters.transfer == hdr_parameters::curve::pq;
    constexpr int k_levels = 65536;
    std::vector<float> table(k_levels);
    for (int level = 0; level < k_levels; ++level)
    {
        const float value = static_cast<float>(level) / (k_levels - 1);
        table[static_cast<size_t>(level)] = pq ? pq_to_linear(value) : hlg_to_scene(value);
    }

    const QMatrix3x3 &gamut = parameters.gamut;
    for (int y = 0; y < image.height(); ++y)
    {
        auto *pixel = reinterpret_cast<quint16 *>(image.scanLine(y));
        for (int x = 0; x < image.width(); ++x, pixel += 4)
        {
            float source[3] = {table[pixel[0]], table[pixel[1]], table[pixel[2]]};
            if (!pq)
            {
                const float luminance = std::max(0.2627F * source[0] + 0.6780F * source[1] + 0.0593F * source[2], 0.000001F);
                const float scale = std::pow(luminance, static_cast<float>(k_hlg_gamma - 1.0)) * parameters.peak;
                std::for_each(std::begin(source), std::end(source), [scale](float &value) { value *= scale; });
            }
            float linear[3];
            for (int row = 0; row < 3; ++row)
            {
                linear[row] = std::max(gamut(row, 0) * source[0] + gamut(row, 1) * source[1] + gamut(row, 2) * source[2], 0.0F);
            }
            const float level = std::max({linear[0], linear[1], linear[2]});
            const float scale = level > 0.0F ? compress(level, parameters.peak) / level : 0.0F;
            for (int channel = 0; channel < 3; ++channel)
            {
                const float value = std::pow(std::clamp(linear[channel] * scale, 0.0F, 1.0F), k_output_gamma);
                pixel[channel] = static_cast<quint16>(std::lround(value * (k_levels - 1)));
            }
        }
    }
}
