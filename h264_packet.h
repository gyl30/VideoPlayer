#ifndef H264_PACKET_H
#define H264_PACKET_H

extern "C"
{
#include <libavcodec/avcodec.h>
}

// 首个画面分片属于 IDR 时，其后的画面都不引用此前的内容。无法识别时返回 false。
[[nodiscard]] bool starts_with_idr(const AVPacket &packet, const uint8_t *extradata, int extradata_size);

#endif
