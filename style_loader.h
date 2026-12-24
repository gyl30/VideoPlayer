#pragma once

#include <QString>

// 读取样式表并追加当前主题的覆盖规则。
QString load_stylesheet_resource(const char *resource_path);
