#pragma once

#include <QString>

// 读取样式表并追加当前主题的覆盖规则。
QString load_stylesheet_resource(const char *resource_path);

// 先应用标题栏、按钮等共用样式，再应用窗口和主题样式。
QString load_dialog_stylesheet(const char *resource_path);
