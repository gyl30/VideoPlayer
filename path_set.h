#ifndef PATH_SET_H
#define PATH_SET_H

#include <QString>
#include <set>

// 文件路径的集合。Qt 6.2 的 QSet 对开头相同的长路径算出同一个哈希值，会退化成逐个比较，列表较大时卡住界面。
using path_set = std::set<QString>;

#endif
