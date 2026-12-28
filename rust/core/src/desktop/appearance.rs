use crate::library::Library;
use mundy::{ColorScheme, Interest, Preferences, Subscription};
use std::sync::mpsc::{self, Receiver};

pub(crate) struct Appearance {
    _subscription: Subscription,
    updates: Receiver<bool>,
}

impl Appearance {
    pub fn subscribe() -> Self {
        let (send, updates) = mpsc::channel();
        let subscription = Preferences::subscribe(Interest::ColorScheme, move |prefs| {
            let dark = match prefs.color_scheme {
                ColorScheme::Dark => true,
                ColorScheme::Light => false,
                ColorScheme::NoPreference if desktop_default_is_light() => false,
                ColorScheme::NoPreference => return,
            };
            let _ = send.send(dark);
        });
        Self {
            _subscription: subscription,
            updates,
        }
    }

    pub fn poll(&self, lib: &mut Library) -> bool {
        self.updates
            .try_iter()
            .last()
            .is_some_and(|dark| lib.follow_system_theme(dark))
    }
}

// mundy 在门户不可用和桌面退出深色时都可能返回 NoPreference。
// 只在订阅线程确认桌面服务存在，避免无桌面会话时覆盖已保存的主题。
#[cfg(target_os = "linux")]
fn desktop_default_is_light() -> bool {
    use zbus::blocking::{Connection, fdo::DBusProxy};
    let Ok(bus) = Connection::session() else {
        return false;
    };
    let Ok(proxy) = DBusProxy::new(&bus) else {
        return false;
    };
    proxy
        .name_has_owner("org.freedesktop.portal.Desktop".try_into().unwrap())
        .unwrap_or(false)
}

#[cfg(not(target_os = "linux"))]
fn desktop_default_is_light() -> bool {
    false
}
