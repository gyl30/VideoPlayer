#[derive(Default)]
pub(crate) struct Inhibitor {
    active: bool,
    #[cfg(target_os = "linux")]
    sender: Option<std::sync::mpsc::Sender<bool>>,
    #[cfg(target_os = "macos")]
    process: Option<std::process::Child>,
}

impl Inhibitor {
    pub(crate) fn set_active(&mut self, active: bool) {
        if self.active == active {
            return;
        }
        self.active = active;
        #[cfg(target_os = "linux")]
        {
            let sender = self.sender.get_or_insert_with(screen_saver);
            if sender.send(active).is_err() {
                self.sender = None;
            }
        }
        #[cfg(target_os = "windows")]
        {
            use windows_sys::Win32::System::Power::{
                ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
            };
            let flags = if active {
                ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
            } else {
                0
            };
            // 播放器在窗口线程内更新并释放执行状态。
            unsafe {
                SetThreadExecutionState(ES_CONTINUOUS | flags);
            }
        }
        #[cfg(target_os = "macos")]
        if active {
            self.process = std::process::Command::new("/usr/bin/caffeinate")
                .args(["-d", "-w", &std::process::id().to_string()])
                .spawn()
                .ok();
        } else if let Some(mut child) = self.process.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Inhibitor {
    fn drop(&mut self) {
        self.set_active(false);
    }
}

#[cfg(target_os = "linux")]
fn screen_saver() -> std::sync::mpsc::Sender<bool> {
    const SAVER: &str = "org.freedesktop.ScreenSaver";
    let (sender, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let Ok(bus) = zbus::blocking::Connection::session() else {
            return;
        };
        let mut cookie: Option<u32> = None;
        let call = |method: &str, body: &(u32,)| {
            bus.call_method(
                Some(SAVER),
                "/org/freedesktop/ScreenSaver",
                Some(SAVER),
                method,
                body,
            )
        };
        while let Ok(active) = rx.recv() {
            let active = rx.try_iter().last().unwrap_or(active);
            if active && cookie.is_none() {
                cookie = bus
                    .call_method(
                        Some(SAVER),
                        "/org/freedesktop/ScreenSaver",
                        Some(SAVER),
                        "Inhibit",
                        &("VideoPlayer", "正在播放视频"),
                    )
                    .ok()
                    .and_then(|m| m.body().deserialize().ok());
            } else if !active && let Some(id) = cookie.take() {
                let _ = call("UnInhibit", &(id,));
            }
        }
        if let Some(id) = cookie {
            let _ = call("UnInhibit", &(id,));
        }
    });
    sender
}
