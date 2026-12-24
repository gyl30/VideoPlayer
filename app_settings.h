#ifndef APP_SETTINGS_H
#define APP_SETTINGS_H

#include <QSettings>

// 每个 QSettings 对象析构时都会重写整个配置文件，一次保存应共用同一个对象。
inline QSettings open_settings() { return QSettings("gyl30", "VideoPlayer"); }

#endif
