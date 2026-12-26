use cxx_qt::CxxQtType;
use player_core::{Action, Player};
use std::pin::Pin;

#[cxx_qt::bridge]
mod ffi {
    struct Snapshot {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        time: String,
        title: String,
        rate: String,
        background: u32,
        foreground: u32,
        accent: u32,
        hover: u32,
        progress: f64,
        volume: u32,
        playing: bool,
        controls: bool,
        editing: bool,
        fullscreen: bool,
        on_top: bool,
        raise: bool,
        quit: bool,
    }

    enum Command {
        Open,
        Previous,
        Back,
        Toggle,
        Forward,
        Next,
        Stop,
        Mute,
        Speed,
        Playlist,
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
        fn update_ui(self: Pin<&mut Controller>, width: u32, height: u32) -> Snapshot;
        fn dispatch(self: Pin<&mut Controller>, command: Command, x: f64, y: f64);
        fn files(self: Pin<&mut Controller>, paths: Vec<String>);
        fn key(self: Pin<&mut Controller>, name: String, text: String);
    }

    unsafe extern "C++" {
        include!("window.h");
        fn run_window() -> i32;
    }
}

pub struct Session(Player);

impl Default for Session {
    fn default() -> Self {
        Self(Player::new("cxx-qt"))
    }
}

impl ffi::Controller {
    fn update_ui(self: Pin<&mut Self>, width: u32, height: u32) -> ffi::Snapshot {
        let player = &mut self.rust_mut().get_mut().0;
        player.resize(width, height);
        player.tick();
        let request = player.take_window_request();
        let (width, height, pixels) = player
            .frame()
            .map(|f| (f.width, f.height, f.rgba))
            .unwrap_or_default();
        let state = player.state();
        let (background, foreground, accent, hover) = player_core::palette(&state.theme);
        ffi::Snapshot {
            width,
            height,
            pixels,
            time: state.time.clone(),
            title: state.title.clone(),
            rate: state.rate.clone(),
            background,
            foreground,
            accent,
            hover,
            progress: state.progress,
            volume: state.volume,
            playing: state.playing && !state.paused,
            controls: state.controls,
            editing: state.editing,
            fullscreen: state.fullscreen,
            on_top: state.on_top,
            raise: request == Some(player_core::WindowRequest::Raise),
            quit: request == Some(player_core::WindowRequest::Quit),
        }
    }

    fn dispatch(self: Pin<&mut Self>, command: ffi::Command, x: f64, y: f64) {
        use ffi::Command as C;
        let action = match command {
            C::Open => Action::Open,
            C::Previous => Action::Previous,
            C::Back => Action::Back,
            C::Toggle => Action::Toggle,
            C::Forward => Action::Forward,
            C::Next => Action::Next,
            C::Stop => Action::Stop,
            C::Mute => Action::Mute,
            C::Speed => Action::Speed,
            C::Playlist => Action::Playlist,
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
