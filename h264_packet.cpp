#include "h264_packet.h"

namespace
{
constexpr int k_first_slice = 1;
constexpr int k_idr_slice = 5;

bool is_slice(int type) { return type >= k_first_slice && type <= k_idr_slice; }

// MP4 和 MKV 在每个单元前写明长度。长度须恰好占满整个包，且全部分片都属于 IDR，否则按不能识别处理。
bool only_idr_with_lengths(const uint8_t *data, int64_t size, int length_size)
{
    bool found = false;
    while (size > 0)
    {
        if (size <= length_size)
        {
            return false;
        }
        int64_t length = 0;
        for (int i = 0; i < length_size; ++i)
        {
            length = length << 8 | data[i];
        }
        data += length_size;
        size -= length_size;
        if (length <= 0 || length > size)
        {
            return false;
        }
        if (const int type = data[0] & 0x1F; is_slice(type))
        {
            if (type != k_idr_slice)
            {
                return false;
            }
            found = true;
        }
        data += length;
        size -= length;
    }
    return found;
}

// TS 等以 00 00 01 分隔各单元。只查首个分片，不核对其后的内容。
// 同一画面的分片类型必须一致。场编码的第二场可以不是 IDR，但只会引用第一场。
bool first_is_idr_with_start_codes(const uint8_t *data, int64_t size)
{
    for (int64_t i = 0; i + 3 < size; ++i)
    {
        if (data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1)
        {
            if (const int type = data[i + 3] & 0x1F; is_slice(type))
            {
                return type == k_idr_slice;
            }
            i += 3;
        }
    }
    return false;
}
}    // namespace

bool starts_with_idr(const AVPacket &packet, const uint8_t *extradata, int extradata_size)
{
    // 参数随包更换后，外部看到的 extradata 可能已经过时。
    if (packet.data == nullptr || packet.size <= 0 || (packet.flags & AV_PKT_FLAG_CORRUPT) != 0 ||
        av_packet_get_side_data(&packet, AV_PKT_DATA_NEW_EXTRADATA, nullptr) != nullptr)
    {
        return false;
    }
    const bool with_lengths = extradata != nullptr && extradata_size >= 7 && extradata[0] == 1;
    return with_lengths ? only_idr_with_lengths(packet.data, packet.size, (extradata[4] & 3) + 1)
                        : first_is_idr_with_start_codes(packet.data, packet.size);
}
