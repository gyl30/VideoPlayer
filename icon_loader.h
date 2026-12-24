#ifndef ICON_LOADER_H
#define ICON_LOADER_H

#include <QIcon>
#include <QString>
#include "theme.h"

// 图标颜色取自当前主题的哪一项，切换主题后重绘即更新。
using icon_color = QColor theme_colors::*;

// 按文件名加载图标，当前主题有专用图标时优先使用，禁用时变淡。
QIcon load_icon(const QString &name, icon_color color = &theme_colors::icon);
// 勾选时改用强调色。
QIcon load_checkable_icon(const QString &name);

#endif
