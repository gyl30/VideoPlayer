use cxx_qt::CxxQtType;
use player_core::{Action, Control, Player, State, ui};
use std::pin::Pin;

#[cxx_qt::bridge]
mod ffi {
    struct Button {
        label: String,
        text: String,
        icon: Vec<u8>,
        enabled: bool,
        primary: bool,
        width: u32,
        group: usize,
    }
    struct Snapshot {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        elapsed: String,
        duration: String,
        title: String,
        buttons: Vec<Button>,
        background: u32,
        foreground: u32,
        accent: u32,
        hover: u32,
        progress: f64,
        volume: u32,
        can_seek: bool,
        compact: bool,
        menu_open: bool,
        controls: bool,
        editing: bool,
        fullscreen: bool,
        on_top: bool,
        raise: bool,
        quit: bool,
    }

    enum Command {
        Menu,
        Fullscreen,
        Motion,
        Leave,
        Hover,
        Seek,
        Volume,
        Pointer,
        Scroll,
    }

    extern "RustQt" {
        #[qobject]
        type Controller = super::Session;
        fn update_ui(
            self: Pin<&mut Controller>,
            width: u32,
            height: u32,
            wayland: bool,
        ) -> Snapshot;
        fn activate(self: Pin<&mut Controller>, index: usize);
        fn dispatch(self: Pin<&mut Controller>, command: Command, x: f64, y: f64);
        fn files(self: Pin<&mut Controller>, paths: Vec<String>);
        fn key(self: Pin<&mut Controller>, name: String, text: String);
    }

    unsafe extern "C++" {
        include!("window.h");
        fn run_window() -> i32;
    }
}

pub struct Session(Player, State);

impl Default for Session {
    fn default() -> Self {
        Self(Player::new("cxx-qt"), State::default())
    }
}

impl ffi::Controller {
    fn update_ui(self: Pin<&mut Self>, width: u32, height: u32, wayland: bool) -> ffi::Snapshot {
        let Session(player, last) = self.rust_mut().get_mut();
        player.resize(width, height);
        player.tick();
        if wayland && player.state().on_top {
            player.on_top_failed();
        }
        let request = player.take_window_request();
        let (width, height, pixels) = player
            .frame()
            .map(|f| (f.width, f.height, f.rgba))
            .unwrap_or_default();
        let state = player.state();
        let (background, foreground, accent, hover) = player_core::palette(&state.theme);
        let mut buttons = Vec::new();
        if state.toolbar_changed(last) {
            for (group, controls) in ui::GROUPS.into_iter().enumerate() {
                for &c in controls {
                    let icon = c.icon(state);
                    buttons.push(ffi::Button {
                        group,
                        width: c.width(),
                        primary: c == Control::Toggle,
                        enabled: c.enabled(state),
                        label: c.tooltip(state),
                        text: if icon.is_none() {
                            state.rate.clone()
                        } else {
                            String::new()
                        },
                        icon: icon.map(|i| i.rgba(22)).unwrap_or_default(),
                    });
                }
            }
            last.clone_from(state);
        }
        let (elapsed, duration) = state.times();
        ffi::Snapshot {
            width,
            height,
            pixels,
            elapsed: elapsed.into(),
            duration: duration.into(),
            title: state.title.clone(),
            buttons,
            background,
            foreground,
            accent,
            hover,
            progress: state.progress,
            volume: state.volume,
            can_seek: state.can_seek,
            compact: state.compact,
            menu_open: state.menu_open,
            controls: state.controls,
            editing: state.editing,
            fullscreen: state.fullscreen,
            on_top: state.on_top,
            raise: request == Some(player_core::WindowRequest::Raise),
            quit: request == Some(player_core::WindowRequest::Quit),
        }
    }

    fn activate(self: Pin<&mut Self>, index: usize) {
        if let Some(c) = ui::controls().nth(index)
            && c.enabled(self.rust().0.state())
        {
            self.rust_mut().0.dispatch(c.into());
        }
    }

    fn dispatch(self: Pin<&mut Self>, command: ffi::Command, x: f64, y: f64) {
        use ffi::Command as C;
        let action = match command {
            C::Menu => Action::Menu,
            C::Fullscreen => Action::Fullscreen,
            C::Motion => Action::Motion,
            C::Leave => Action::Leave,
            C::Hover => Action::Hover(x),
            C::Seek => Action::Seek(x),
            C::Volume => Action::Volume(x as u32),
            C::Pointer => Action::Pointer(x, y),
            C::Scroll => Action::Scroll(x),
            _ => return,
        };
        self.rust_mut().0.dispatch(action);
    }

    fn files(self: Pin<&mut Self>, paths: Vec<String>) {
        self.rust_mut()
            .0
            .dispatch(Action::Files(paths.into_iter().map(Into::into).collect()));
    }

    fn key(self: Pin<&mut Self>, name: String, text: String) {
        let action = if self.rust().0.text_input() && !text.is_empty() {
            Action::Text(text)
        } else {
            Action::Key(name)
        };
        self.rust_mut().0.dispatch(action);
    }
}

fn main() -> std::process::ExitCode {
    cxx_qt::init_crate!(cxx_qt);
    std::process::ExitCode::from(ffi::run_window() as u8)
}
