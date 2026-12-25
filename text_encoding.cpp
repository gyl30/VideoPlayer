#include <QStringDecoder>
#include "text_encoding.h"

#ifdef Q_OS_WIN
#include <windows.h>
#else
#include <iconv.h>
#include <cerrno>
#endif

namespace
{
#ifdef Q_OS_WIN
QString decode_gb18030(const QByteArray &data)
{
    constexpr UINT code_page = 54936;
    const int size = static_cast<int>(data.size());
    const int length = MultiByteToWideChar(code_page, 0, data.constData(), size, nullptr, 0);
    QString text(length, Qt::Uninitialized);
    MultiByteToWideChar(code_page, 0, data.constData(), size, reinterpret_cast<wchar_t *>(text.data()), length);
    return text;
}
#else
QString decode_gb18030(const QByteArray &data)
{
    const iconv_t converter = iconv_open("UTF-8", "GB18030");
    if (converter == reinterpret_cast<iconv_t>(-1))
    {
        return QString::fromLatin1(data);
    }

    QByteArray source = data;
    char *input = source.data();
    auto input_left = static_cast<size_t>(source.size());
    QByteArray result;
    char buffer[4096];
    while (input_left > 0)
    {
        char *output = buffer;
        size_t output_left = sizeof(buffer);
        const size_t status = iconv(converter, &input, &input_left, &output, &output_left);
        const int error = errno;
        result.append(buffer, static_cast<qsizetype>(sizeof(buffer) - output_left));
        if (status == static_cast<size_t>(-1) && error != E2BIG)
        {
            // 跳过无法识别的字节，其余内容仍可显示。
            result.append('?');
            ++input;
            --input_left;
        }
    }
    iconv_close(converter);
    return QString::fromUtf8(result);
}
#endif
}    // namespace

QString decode_text(const QByteArray &data)
{
    QStringDecoder decoder(QStringConverter::encodingForData(data).value_or(QStringConverter::Utf8));
    const QString text = decoder(data);
    return decoder.hasError() ? decode_gb18030(data) : text;
}
