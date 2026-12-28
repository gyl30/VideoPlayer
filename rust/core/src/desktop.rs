use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::{Path, PathBuf};

mod inhibit;

pub fn is_wayland(window: &(impl HasWindowHandle + ?Sized)) -> bool {
    window
        .window_handle()
        .is_ok_and(|h| matches!(h.as_raw(), RawWindowHandle::Wayland(_)))
}

#[cfg(any(unix, windows))]
mod instance;
#[cfg(any(unix, windows))]
use instance::Instance;

pub fn x11_id(window: &(impl HasWindowHandle + ?Sized)) -> Option<u32> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok(),
        _ => None,
    }
}

impl crate::Player {
    #[cfg(target_os = "linux")]
    pub(crate) fn x11_parent(&self) -> Option<u32> {
        self.desktop.window_id
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn help_parent(&self) -> Option<u32> {
        self.desktop
            .window_id
            .filter(|_| !self.desktop.frontend_help)
    }

    pub fn use_frontend_help(&mut self) {
        #[cfg(target_os = "linux")]
        {
            self.desktop.frontend_help = true;
        }
    }

    pub fn attach_winit_window(&mut self, id: Option<u32>) {
        #[cfg(target_os = "linux")]
        if self.desktop.window_id == id {
            return;
        }
        self.attach_x11_window(id);
        #[cfg(target_os = "linux")]
        if let Some(id) = id {
            self.watch_winit_buttons(id);
        }
    }

    #[cfg(target_os = "linux")]
    pub fn watch_winit_buttons(&self, window: u32) {
        if let Some(tracker) = &self.desktop.tracker
            && let Err(error) = tracker.watch_winit_buttons(window)
        {
            eprintln!("无法跟踪 X11 滚轮按键 {error}");
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn accept_scroll(&mut self, up: bool) -> bool {
        if self.track_window() {
            self.persist();
        }
        self.desktop
            .tracker
            .as_mut()
            .is_none_or(|tracker| tracker.accept_scroll(up))
    }

    pub fn attach_x11_window_with_minimum(&mut self, id: u32) {
        #[cfg(target_os = "linux")]
        if self.desktop.window_id == Some(id) {
            return;
        }
        self.attach_x11_window(Some(id));
        #[cfg(target_os = "linux")]
        if let Some(tracker) = &mut self.desktop.tracker
            && let Err(error) = tracker.set_minimum_size(
                player_ui::layout::MIN_WIDTH as u16,
                player_ui::layout::MIN_HEIGHT as u16,
            )
        {
            eprintln!("设置窗口最小尺寸失败 {error}");
        }
    }

    pub fn attach_x11_window(&mut self, id: Option<u32>) {
        self.attach_x11_window_with_size(id, None);
    }

    pub fn attach_x11_window_with_size(&mut self, id: Option<u32>, requested: Option<(u16, u16)>) {
        #[cfg(target_os = "linux")]
        if let Some(id) = id
            && self.desktop.window_id != Some(id)
        {
            self.desktop.window_id = Some(id);
            self.desktop.tracker = player_x11::WindowTracker::watch(id)
                .map(|mut tracker| {
                    if let Some(size) = requested {
                        tracker.set_requested_size(size);
                    }
                    tracker
                })
                .map_err(|e| eprintln!("无法跟踪窗口位置 {e}"))
                .ok();
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (id, requested);
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn track_window(&mut self) -> bool {
        if let Some(tracker) = &mut self.desktop.tracker {
            match tracker.poll(&mut self.lib.window) {
                Ok(changed) => return changed,
                Err(e) => {
                    eprintln!("读取窗口位置失败 {e}");
                    self.desktop.tracker = None;
                }
            }
        }
        false
    }
}

pub struct Desktop {
    pub(crate) inhibitor: inhibit::Inhibitor,
    #[cfg(target_os = "linux")]
    window_id: Option<u32>,
    #[cfg(target_os = "linux")]
    frontend_help: bool,
    #[cfg(target_os = "linux")]
    pub(crate) popup: crate::view::ToolbarPopup,
    #[cfg(target_os = "linux")]
    tracker: Option<player_x11::WindowTracker>,
    #[cfg(target_os = "linux")]
    pub service: Option<crate::mpris::Service>,
    #[cfg(any(unix, windows))]
    instance: Instance,
}
impl Desktop {
    pub fn new(_id: &str, dir: &Path, paths: &[PathBuf]) -> Self {
        // 转发进程必须先退出，不能接管已运行窗口的总线名。
        #[cfg(any(unix, windows))]
        let instance = Instance::acquire(dir, paths).unwrap_or_else(|e| {
            eprintln!("无法建立单实例连接 {e}");
            std::process::exit(1)
        });
        Self {
            inhibitor: Default::default(),
            #[cfg(any(unix, windows))]
            instance,
            #[cfg(target_os = "linux")]
            window_id: None,
            #[cfg(target_os = "linux")]
            frontend_help: false,
            #[cfg(target_os = "linux")]
            popup: Default::default(),
            #[cfg(target_os = "linux")]
            tracker: None,
            #[cfg(target_os = "linux")]
            service: crate::mpris::Service::new(_id).ok(),
        }
    }
    #[cfg(any(unix, windows))]
    pub(crate) fn next_launch(&mut self) -> Option<(Vec<PathBuf>, instance::Reply)> {
        self.instance.poll()
    }
}
