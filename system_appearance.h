#ifndef SYSTEM_APPEARANCE_H
#define SYSTEM_APPEARANCE_H

#include <QObject>
#include <QTimer>
#include <optional>

#ifdef QT_DBUS_LIB
#include <QDBusVariant>
#endif

// 桌面只提供明暗偏好，具体使用哪套亮色主题由播放器决定。
class system_appearance : public QObject
{
    Q_OBJECT

   public:
    explicit system_appearance(QObject *parent);
    void start();

   signals:
    void changed(bool dark);

   private:
    void update(bool dark);
    void publish();
    std::optional<bool> dark_;
    QTimer retry_;

#ifdef QT_DBUS_LIB
    Q_SLOT void setting_changed(const QString &group, const QString &key, const QDBusVariant &value);
    void read_scheme(QVariant value);
#else
    bool eventFilter(QObject *object, QEvent *event) override;
    void read_scheme();
#endif
};

#endif
