#ifndef ICON_LOADER_H
#define ICON_LOADER_H

#include <QColor>
#include <QIcon>
#include <QString>

inline const QColor k_accent_color(0x07, 0xc1, 0x60);
inline const QColor k_icon_color(0xf2, 0xf2, 0xf2);

// 用指定颜色绘制单色 SVG 图标，禁用时变暗。
QIcon load_icon(const QString &path, const QColor &color = k_icon_color);
// 勾选时改用强调色。
QIcon load_checkable_icon(const QString &path);

#endif
