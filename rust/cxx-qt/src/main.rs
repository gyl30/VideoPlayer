use cxx_qt::CxxQtType;
use player_core::{Action, Control, Player, State, TitleBar, ui};
use std::pin::Pin;

#[cxx_qt::bridge]
mod ffi {
    struct Button {
        label: String,
        text: String,
        icon: Vec<u8>,
        icon_size: i32,
        enabled: bool,
        primary: bool,
        playlist: bool,
        pressed: bool,
        width: u32,
        group: usize,
    }
    struct CaptionButton {
        label: String,
        x: i32,
        width: u32,
    }
    #[derive(Default)]
    struct Caption {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        buttons: Vec<CaptionButton>,
    }
    struct WindowStatus {
        xid: u32,
        wayland: bool,
        active: bool,
        maximized: bool,
    }
    struct Snapshot {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        elapsed: String,
        duration: String,
        title: String,
        filename: String,
        accessible_text: String,
        chapters: Vec<f64>,
        loop_a: f64,
        loop_b: f64,
        buttons: Vec<Button>,
        frame_width: i32,
        frame_color: u32,
        background: u32,
        seek_row: u32,
        slider_groove: u32,
        warning: u32,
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
        Move,
        Down,
        Up,
        SurfaceLeave,
        Context,
        Toggle,
        Range,
        Double,
        ControlsHover,
        ControlsFocus,
        Scrub,
        CommitSeek,
        CancelSeek,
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
            window_width: u32,
            window: WindowStatus,
        ) -> Snapshot;
        fn app_icon(self: &Controller) -> Vec<u8>;
        fn caption(
            self: Pin<&mut Controller>,
            width: u32,
            active: bool,
            maximized: bool,
            hover: usize,
            pressed: usize,
        ) -> Caption;
        fn resize_edges(self: &Controller, x: f64, y: f64, width: f64, height: f64) -> u8;
        fn handle_close_request(self: Pin<&mut Controller>) -> bool;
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

pub struct Session {
    player: Player,
    last: State,
    title: TitleBar,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            player: Player::new("cxx-qt"),
            last: State::default(),
            title: TitleBar::default(),
        }
    }
}

impl ffi::Controller {
    fn update_ui(
        self: Pin<&mut Self>,
        width: u32,
        height: u32,
        window_width: u32,
        window: ffi::WindowStatus,
    ) -> ffi::Snapshot {
        let ffi::WindowStatus {
            xid,
            wayland,
            active,
            maximized,
        } = window;
        let Session { player, last, .. } = self.rust_mut().get_mut();
        player.resize_in_window(width, height, window_width);
        player.attach_x11_window((xid != 0).then_some(xid));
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
        let ui::Colors {
            background,
            text: foreground,
            accent,
            seek_row,
            slider_groove,
            ..
        } = state.colors();
        let mut buttons = Vec::new();
        if state.toolbar_changed(last) {
            for (group, controls) in ui::GROUPS.into_iter().enumerate() {
                for &c in controls {
                    let icon = c.icon(state);
                    buttons.push(ffi::Button {
                        group,
                        // 桥接窗口按固定 4px 排列，按钮宽度需含其余间距。
                        width: match c {
                            Control::Mute => 52,
                            Control::Stop => 58,
                            Control::Previous | Control::Toggle | Control::Next => 60,
                            Control::Playlist => 46,
                            _ => c.width(),
                        },
                        primary: false,
                        playlist: c == Control::Playlist,
                        pressed: c == Control::Playlist && state.playlist_open,
                        enabled: c.enabled(state),
                        label: c.tooltip(state),
                        text: if icon.is_none() {
                            state.rate_label()
                        } else {
                            String::new()
                        },
                        icon: icon.map(|i| i.rgba(c.icon_size())).unwrap_or_default(),
                        icon_size: c.icon_size() as i32,
                    });
                }
            }
            last.clone_from(state);
        }
        let (elapsed, duration) = state.times();
        let frame = ui::title::WindowState {
            active,
            maximized,
            ..Default::default()
        }
        .frame(&state.theme, state.fullscreen);
        ffi::Snapshot {
            frame_width: frame.width as i32,
            frame_color: frame.color,
            width,
            height,
            pixels,
            elapsed: elapsed.into(),
            duration: duration.into(),
            title: state.window_title(),
            filename: state.title.clone(),
            accessible_text: state.accessible_text.clone(),
            chapters: state.timeline.chapters.clone(),
            loop_a: state.timeline.a.unwrap_or(-1.),
            loop_b: state.timeline.b.unwrap_or(-1.),
            buttons,
            // 现有桥接窗口只支持两行纯色，分别采样对应梯度的中点。
            background: if state.theme == "macos" {
                0xbdbdbd
            } else {
                background
            },
            seek_row: if state.theme == "macos" {
                0xd0d0d0
            } else {
                seek_row
            },
            slider_groove,
            warning: state.controls_style().boost,
            foreground,
            accent,
            hover: state.controls_style().hover,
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

    fn app_icon(&self) -> Vec<u8> {
        ui::title::app_rgba(22)
    }

    fn caption(
        self: Pin<&mut Self>,
        width: u32,
        active: bool,
        maximized: bool,
        hover: usize,
        pressed: usize,
    ) -> ffi::Caption {
        use ui::title::{BUTTONS, Layout};
        let Session { player, title, .. } = self.rust_mut().get_mut();
        let state = player.state();
        let Some(frame) = title.update(
            state,
            width,
            ui::title::WindowState {
                active,
                maximized,
                hover: BUTTONS.get(hover).copied(),
                pressed: BUTTONS.get(pressed).copied(),
            },
        ) else {
            return ffi::Caption::default();
        };
        let layout = Layout::for_theme(&state.theme);
        let origin = layout.buttons_start(width.into()) as i32;
        let buttons = BUTTONS
            .into_iter()
            .map(|kind| {
                let preceding: u32 = layout
                    .buttons
                    .into_iter()
                    .take_while(|&button| button != kind)
                    .map(|button| layout.button_width(button))
                    .sum();
                ffi::CaptionButton {
                    label: kind.label(maximized).into(),
                    x: origin + preceding as i32,
                    width: layout.button_width(kind),
                }
            })
            .collect();
        ffi::Caption {
            width: frame.width,
            height: frame.height,
            pixels: frame.rgba,
            buttons,
        }
    }

    fn resize_edges(&self, x: f64, y: f64, width: f64, height: f64) -> u8 {
        use ui::title::Edge::*;
        match ui::title::resize_edge(x, y, width, height) {
            Some(North) => 1,
            Some(West) => 2,
            Some(East) => 4,
            Some(South) => 8,
            Some(NorthWest) => 3,
            Some(NorthEast) => 5,
            Some(SouthWest) => 10,
            Some(SouthEast) => 12,
            None => 0,
        }
    }

    fn handle_close_request(self: Pin<&mut Self>) -> bool {
        self.rust_mut().player.handle_close_request()
    }

    fn activate(self: Pin<&mut Self>, index: usize) {
        if let Some(c) = ui::controls().nth(index)
            && c.enabled(self.rust().player.state())
        {
            self.rust_mut().player.dispatch(c.into());
        }
    }

    fn dispatch(self: Pin<&mut Self>, command: ffi::Command, x: f64, y: f64) {
        use ffi::Command as C;
        use ui::SurfaceEvent as E;
        let surface = |event| Action::Surface(event, x, y);
        let action = match command {
            C::Move => surface(E::Move),
            C::Down => surface(E::Down),
            C::Up => surface(E::Up),
            C::SurfaceLeave => surface(E::Leave),
            C::Context => surface(E::Context),
            C::Toggle => surface(E::Toggle),
            C::Range => surface(E::Range),
            C::Double => surface(E::Double),
            C::ControlsHover => Action::ControlsHover(x != 0.),
            C::ControlsFocus => Action::ControlsFocus(x != 0.),
            C::Scrub => Action::Scrub(x),
            C::CommitSeek => Action::CommitSeek,
            C::CancelSeek => Action::CancelSeek,
            C::Leave => Action::Leave,
            C::Hover => Action::Hover(x),
            C::Seek => Action::Seek(x),
            C::Volume => Action::Volume(x as u32),
            C::Pointer => Action::Pointer(x, y),
            C::Scroll => Action::Scroll(x),
            _ => return,
        };
        self.rust_mut().player.dispatch(action);
    }

    fn files(self: Pin<&mut Self>, paths: Vec<String>) {
        self.rust_mut().player.dispatch(Action::DropFiles(
            paths.into_iter().map(Into::into).collect(),
        ));
    }

    fn key(self: Pin<&mut Self>, name: String, text: String) {
        let action = if self.rust().player.text_input() && !text.is_empty() {
            Action::Text(text)
        } else {
            Action::Key(name)
        };
        self.rust_mut().player.dispatch(action);
    }
}

fn main() -> std::process::ExitCode {
    cxx_qt::init_crate!(cxx_qt);
    std::process::ExitCode::from(ffi::run_window() as u8)
}
