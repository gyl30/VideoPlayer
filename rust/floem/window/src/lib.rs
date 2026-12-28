//! Floem 0.2 仅把 WindowId 交给视图，光标显隐需要原生 Window。
pub use native::*;

#[cfg(target_os = "linux")]
pub mod window {
    pub use native::window::*;
    use native::{
        dpi::{Position, Size},
        error::OsError,
        event_loop::EventLoopWindowTarget,
    };
    use raw_window_handle::{
        DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
    };
    use std::{
        cell::RefCell,
        collections::HashMap,
        ops::Deref,
        sync::{Arc, Weak},
    };

    thread_local! {
        static WINDOWS: RefCell<HashMap<WindowId, Weak<native::window::Window>>> = RefCell::default();
    }

    pub fn set_minimum_size(id: WindowId, size: native::dpi::LogicalSize<u32>) {
        if let Some(window) =
            WINDOWS.with_borrow(|windows| windows.get(&id).and_then(Weak::upgrade))
        {
            window.set_min_inner_size(Some(size));
        }
    }

    pub fn set_cursor_visible(id: WindowId, visible: bool) {
        if let Some(window) =
            WINDOWS.with_borrow(|windows| windows.get(&id).and_then(Weak::upgrade))
        {
            window.set_cursor_visible(visible);
        }
    }

    #[derive(Debug)]
    pub struct Window(Arc<native::window::Window>);

    impl Deref for Window {
        type Target = native::window::Window;

        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }

    impl Window {
        pub fn is_maximized(&self) -> bool {
            self.0.is_maximized()
        }
        pub fn scale_factor(&self) -> f64 {
            self.0.scale_factor()
        }
    }

    impl HasWindowHandle for Window {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            self.0.window_handle()
        }
    }

    impl HasDisplayHandle for Window {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            self.0.display_handle()
        }
    }

    #[derive(Default)]
    pub struct WindowBuilder(native::window::WindowBuilder);

    macro_rules! forward {
        ($($method:ident($arg:ty)),* $(,)?) => {
            $(pub fn $method(self, value: $arg) -> Self {
                Self(self.0.$method(value))
            })*
        };
    }

    impl WindowBuilder {
        pub fn new() -> Self {
            Self::default()
        }

        forward!(
            with_title(impl Into<String>),
            with_position(impl Into<Position>),
            with_inner_size(impl Into<Size>),
            with_decorations(bool),
            with_transparent(bool),
            with_fullscreen(Option<Fullscreen>),
            with_window_level(WindowLevel),
            with_window_icon(Option<Icon>),
            with_resizable(bool),
            with_enabled_buttons(WindowButtons),
        );

        pub fn build<T: 'static>(
            self,
            target: &EventLoopWindowTarget<T>,
        ) -> Result<Window, OsError> {
            let window = Arc::new(self.0.build(target)?);
            WINDOWS.with_borrow_mut(|windows| {
                windows.retain(|_, old| old.strong_count() > 0);
                windows.insert(window.id(), Arc::downgrade(&window));
            });
            Ok(Window(window))
        }
    }
}
