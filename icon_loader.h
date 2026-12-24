#ifndef ICON_LOADER_H
#define ICON_LOADER_H

#include <QIcon>
#include <QString>
#include "theme.h"

// 图标颜色取自当前主题的哪一项，切换主题后重绘即更新。
using icon_color = QColor theme_colors::*;

// 绘制单色 SVG 图标，禁用时变暗。
QIcon load_icon(const QString &path, icon_color color = &theme_colors::icon);
// 勾选时改用强调色。
QIcon load_checkable_icon(const QString &path);

#endif
