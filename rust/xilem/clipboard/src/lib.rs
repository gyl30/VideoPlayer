//! Masonry 0.4 初始化时固定调用无参数的 ClipboardContext::new。
pub use native::*;

#[cfg(target_os = "linux")]
pub use linux::ClipboardContext;

#[cfg(target_os = "linux")]
mod linux {
    use native::{ClipboardProvider, wayland_clipboard};
    use std::cell::Cell;
    use winit::{
        event_loop::OwnedDisplayHandle,
        raw_window_handle::{HasDisplayHandle, RawDisplayHandle},
    };
    type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

    thread_local! {
        static PENDING: Cell<Option<ClipboardContext>> = const { Cell::new(None) };
    }

    pub struct ClipboardContext {
        provider: Box<dyn ClipboardProvider>,
        display: Option<OwnedDisplayHandle>,
    }

    impl ClipboardContext {
        pub fn prepare(display: OwnedDisplayHandle) {
            let Ok(handle) = display.display_handle() else {
                return;
            };
            if let RawDisplayHandle::Wayland(wl) = handle.as_raw() {
                // SAFETY: OwnedDisplayHandle 保持连接有效，字段顺序确保剪贴板线程先退出。
                let (_, clipboard) = unsafe {
                    wayland_clipboard::create_clipboards_from_external(wl.display.as_ptr())
                };
                PENDING.set(Some(Self {
                    provider: Box::new(clipboard),
                    display: Some(display),
                }));
            }
        }

        pub fn new() -> Result<Self> {
            if let Some(context) = PENDING.take() {
                return Ok(context);
            }
            Ok(Self {
                provider: Box::new(native::ClipboardContext::new()?),
                display: None,
            })
        }
    }

    impl ClipboardProvider for ClipboardContext {
        fn get_contents(&mut self) -> Result<String> {
            let value = self.provider.get_contents();
            if self.display.is_some() {
                Ok(value.unwrap_or_default())
            } else {
                value
            }
        }
        fn set_contents(&mut self, data: String) -> Result<()> {
            self.provider.set_contents(data)
        }
    }
}
