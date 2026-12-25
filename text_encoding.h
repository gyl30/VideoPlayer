#ifndef TEXT_ENCODING_H
#define TEXT_ENCODING_H

#include <QByteArray>
#include <QString>

// 依次按字节序标记、UTF-8 识别文本编码，都不符合时按中文 GB18030（兼容 GBK）处理。
QString decode_text(const QByteArray &data);

#endif
