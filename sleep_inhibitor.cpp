#include "log.h"
#include "sleep_inhibitor.h"

#if defined(Q_OS_WIN)
#include <windows.h>
#elif defined(Q_OS_MACOS)
#include <IOKit/pwr_mgt/IOPMLib.h>
#else
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#endif

sleep_inhibitor::~sleep_inhibitor() { set_active(false); }

void sleep_inhibitor::set_active(bool active)
{
    if (active == active_)
    {
        return;
    }
    LOG_INFO("sleep inhibitor active {}", active);
    active_ = active;
    active ? acquire() : release();
}

#if defined(Q_OS_WIN)
void sleep_inhibitor::acquire() { SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED); }

void sleep_inhibitor::release() { SetThreadExecutionState(ES_CONTINUOUS); }
#elif defined(Q_OS_MACOS)
void sleep_inhibitor::acquire()
{
    IOPMAssertionID id = kIOPMNullAssertionID;
    if (IOPMAssertionCreateWithName(kIOPMAssertionTypePreventUserIdleDisplaySleep, kIOPMAssertionLevelOn, CFSTR("Playing video"), &id) ==
        kIOReturnSuccess)
    {
        cookie_ = id;
    }
}

void sleep_inhibitor::release()
{
    if (cookie_ != 0)
    {
        IOPMAssertionRelease(cookie_);
        cookie_ = 0;
    }
}
#else
namespace
{
QDBusMessage screen_saver_call(const QString &method)
{
    return QDBusMessage::createMethodCall("org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver", "org.freedesktop.ScreenSaver", method);
}
}    // namespace

void sleep_inhibitor::acquire()
{
    if (pending_ || cookie_ != 0)
    {
        return;
    }
    QDBusMessage message = screen_saver_call("Inhibit");
    message << QString("VideoPlayer") << QString("正在播放视频");
    pending_ = true;
    auto *watcher = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(message), this);
    connect(watcher,
            &QDBusPendingCallWatcher::finished,
            this,
            [this, watcher]()
            {
                const QDBusPendingReply<uint> reply = *watcher;
                watcher->deleteLater();
                pending_ = false;
                if (reply.isError())
                {
                    LOG_WARN("screen saver cannot be inhibited {}", reply.error().message().toStdString());
                    return;
                }
                cookie_ = reply.value();
                // 等待期间可能已经暂停或停止。
                if (!active_)
                {
                    release();
                }
            });
}

void sleep_inhibitor::release()
{
    if (cookie_ != 0)
    {
        QDBusConnection::sessionBus().send(screen_saver_call("UnInhibit") << cookie_);
        cookie_ = 0;
    }
}
#endif
