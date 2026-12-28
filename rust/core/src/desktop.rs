use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::path::{Path, PathBuf};

pub fn is_wayland(window: &(impl HasWindowHandle + ?Sized)) -> bool {
    window
        .window_handle()
        .is_ok_and(|h| matches!(h.as_raw(), RawWindowHandle::Wayland(_)))
}

#[cfg(unix)]
struct Instance {
    _lock: std::fs::File,
    socket: std::os::unix::net::UnixDatagram,
    endpoint: PathBuf,
}
#[cfg(unix)]
impl Instance {
    fn acquire(dir: &Path, paths: &[PathBuf]) -> anyhow::Result<Self> {
        use std::{
            fs::{self, OpenOptions},
            os::unix::{fs::DirBuilderExt, net::UnixDatagram},
        };
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(dir.join("lock"))?;
        let endpoint = dir.join("open.sock");
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                let peer = UnixDatagram::unbound()?;
                peer.set_nonblocking(true)?;
                let bytes = serde_json::to_vec(paths)?;
                anyhow::ensure!(bytes.len() <= 65535, "启动参数过长");
                for _ in 0..20 {
                    if peer.send_to(&bytes, &endpoint).is_ok() {
                        std::process::exit(0)
                    }
                    std::thread::sleep(std::time::Duration::from_millis(25));
                }
                anyhow::bail!("实例未响应")
            }
            Err(e) => return Err(e.into()),
        }
        if endpoint.exists() {
            fs::remove_file(&endpoint)?
        }
        let socket = UnixDatagram::bind(&endpoint)?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            _lock: lock,
            socket,
            endpoint,
        })
    }
}
#[cfg(unix)]
impl Drop for Instance {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.endpoint);
    }
}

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
    #[cfg(unix)]
    instance: Instance,
}
impl Desktop {
    pub fn new(_id: &str, dir: &Path, paths: &[PathBuf]) -> Self {
        // 转发进程必须先退出，不能接管已运行窗口的总线名。
        #[cfg(unix)]
        let instance = Instance::acquire(dir, paths).unwrap_or_else(|e| {
            eprintln!("无法建立单实例连接 {e}");
            std::process::exit(1)
        });
        Self {
            #[cfg(unix)]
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
    pub fn drain(&self) -> Vec<Vec<PathBuf>> {
        let mut out = vec![];
        #[cfg(unix)]
        {
            let i = &self.instance;
            let mut buf = [0; 65536];
            for _ in 0..8 {
                let Ok(n) = i.socket.recv(&mut buf) else {
                    break;
                };
                if n < buf.len()
                    && let Ok(paths) = serde_json::from_slice::<Vec<PathBuf>>(&buf[..n])
                    && paths.iter().all(|p| p.is_absolute())
                {
                    out.push(paths)
                }
            }
        }
        out
    }
}
