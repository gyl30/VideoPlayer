#include "system_appearance.h"
#include <QApplication>
#include <QEvent>
#include <QPalette>
#include <QSettings>
#include <QStyleHints>

system_appearance::system_appearance(QObject *parent) : QObject(parent)
{
    retry_.setSingleShot(true);
    connect(&retry_, &QTimer::timeout, this, &system_appearance::publish);
}

void system_appearance::update(bool dark)
{
    if (dark_ != dark)
    {
        dark_ = dark;
        publish();
    }
}

void system_appearance::publish()
{
    // 主题可能改变窗口边框和按钮位置。等菜单或模态窗口关闭后再应用最新偏好。
    if (QApplication::activePopupWidget() || QApplication::activeModalWidget())
    {
        retry_.start(200);
        return;
    }
    retry_.stop();
    emit changed(*dark_);
}

#ifdef QT_DBUS_LIB
#include <QDBusConnection>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>

namespace
{
constexpr auto k_service = "org.freedesktop.portal.Desktop";
constexpr auto k_path = "/org/freedesktop/portal/desktop";
constexpr auto k_interface = "org.freedesktop.portal.Settings";
constexpr auto k_group = "org.freedesktop.appearance";
constexpr auto k_scheme = "color-scheme";
}    // namespace

void system_appearance::start()
{
    auto bus = QDBusConnection::sessionBus();
    if (!bus.isConnected())
    {
        return;
    }
    // Qt 6.2 需要在订阅前注册槽参数类型。
    qRegisterMetaType<QDBusVariant>();
    if (!bus.connect(k_service, k_path, k_interface, "SettingChanged", this, SLOT(setting_changed(QString,QString,QDBusVariant))))
    {
        qWarning() << "无法监听系统外观" << bus.lastError();
    }
    auto request = QDBusMessage::createMethodCall(k_service, k_path, k_interface, "Read");
    request << QString(k_group) << QString(k_scheme);
    auto *watcher = new QDBusPendingCallWatcher(bus.asyncCall(request), this);
    connect(watcher,
            &QDBusPendingCallWatcher::finished,
            this,
            [this, watcher]()
            {
                const QDBusPendingReply<QDBusVariant> reply = *watcher;
                watcher->deleteLater();
                // 订阅后收到的变更比启动时发出的读取请求更新。
                if (!dark_.has_value() && reply.isValid())
                {
                    read_scheme(reply.value().variant());
                }
            });
}

void system_appearance::setting_changed(const QString &group, const QString &key, const QDBusVariant &value)
{
    if (group == k_group && key == k_scheme)
    {
        read_scheme(value.variant());
    }
}

void system_appearance::read_scheme(QVariant value)
{
    // 旧版门户的 Read 会多包一层 variant。
    if (value.metaType() == QMetaType::fromType<QDBusVariant>())
    {
        value = value.value<QDBusVariant>().variant();
    }
    if (value.metaType() == QMetaType::fromType<uint>() && value.toUInt() <= 2)
    {
        update(value.toUInt() == 1);
    }
}
#else
void system_appearance::start()
{
#if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0)
    connect(qApp->styleHints(), &QStyleHints::colorSchemeChanged, this, [this]() { read_scheme(); });
#else
    qApp->installEventFilter(this);
#endif
    read_scheme();
}

bool system_appearance::eventFilter(QObject *object, QEvent *event)
{
    if (event->type() == QEvent::ApplicationPaletteChange || event->type() == QEvent::ThemeChange)
    {
        read_scheme();
    }
    return QObject::eventFilter(object, event);
}

void system_appearance::read_scheme()
{
#if QT_VERSION >= QT_VERSION_CHECK(6, 5, 0)
    const auto scheme = qApp->styleHints()->colorScheme();
    if (scheme != Qt::ColorScheme::Unknown)
    {
        update(scheme == Qt::ColorScheme::Dark);
    }
#elif defined(Q_OS_WIN)
    const QSettings settings(R"(HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize)", QSettings::NativeFormat);
    const QVariant light = settings.value("AppsUseLightTheme");
    if (light.isValid())
    {
        update(!light.toBool());
    }
#else
    update(qApp->palette().window().color().lightness() < 128);
#endif
}
#endif
