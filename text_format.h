#ifndef TEXT_FORMAT_H
#define TEXT_FORMAT_H

#include <QChar>
#include <QString>
#include <algorithm>
#include <cmath>

inline QString format_time(double seconds)
{
    const int total = std::max(0, static_cast<int>(seconds));
    return QString("%1:%2:%3").arg(total / 3600, 2, 10, QChar('0')).arg(total / 60 % 60, 2, 10, QChar('0')).arg(total % 60, 2, 10, QChar('0'));
}

// 最多保留两位小数，去掉末尾的零。
inline QString format_decimal(double value) { return QString::number(std::round(value * 100.0) / 100.0); }

inline QString format_playback_rate(double rate) { return format_decimal(rate) + "x"; }

#endif
