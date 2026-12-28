//! 两个 WebView 端共用的画布事件和二进制帧格式。文件路径只接受原生拖放事件。
use player_core::{Action, Control, Frame, Player, State, ui};

pub const WINDOW_SIZE: (u16, u16) = (1080, 680);

#[derive(serde::Deserialize)]
pub enum Input {
    Seek(f64),
    Volume(u32),
    Resize(u32, u32),
    Pointer(f64, f64),
    Surface(ui::SurfaceEvent, f64, f64),
    ControlsHover(bool),
    ControlsFocus(bool),
    Scrub(f64),
    CommitSeek,
    CancelSeek,
    Hover(f64),
    Leave,
    Scroll(f64),
    VolumeStep(f64),
    Key(String, String),
}

impl Input {
    pub fn apply(self, player: &mut Player) {
        let action = match self {
            Self::Seek(x) => Action::Seek(x.clamp(0., 1.)),
            Self::Volume(x) => Action::Volume(x.min(150)),
            Self::Resize(w, h) => return player.resize(w.clamp(1, 8192), h.clamp(1, 8192)),
            Self::Pointer(x, y) => Action::Pointer(x.clamp(0., 1.), y.clamp(0., 1.)),
            Self::Surface(event, x, y) => Action::Surface(event, x.clamp(0., 1.), y.clamp(0., 1.)),
            Self::ControlsHover(inside) => Action::ControlsHover(inside),
            Self::ControlsFocus(focused) => Action::ControlsFocus(focused),
            Self::Scrub(x) => Action::Scrub(x.clamp(0., 1.)),
            Self::CommitSeek => Action::CommitSeek,
            Self::CancelSeek => Action::CancelSeek,
            Self::Hover(x) => Action::Hover(x.clamp(0., 1.)),
            Self::Leave => Action::Leave,
            Self::Scroll(y) => Action::Scroll(y),
            Self::VolumeStep(y) => Action::VolumeStep(y),
            Self::Key(_, text) if player.text_input() && !text.is_empty() => Action::Text(text),
            Self::Key(key, _) => Action::Key(key),
        };
        player.dispatch(action);
    }
}

// 帧尾两个小端 u32 为宽和高，直接复用 RGBA 缓冲区。
pub fn pixels(frame: Option<Frame>) -> Vec<u8> {
    let Some(mut f) = frame else {
        return Vec::new();
    };
    f.rgba.extend_from_slice(&f.width.to_le_bytes());
    f.rgba.extend_from_slice(&f.height.to_le_bytes());
    f.rgba
}

#[derive(serde::Serialize)]
pub struct Button {
    pub control: Control,
    pub title: String,
    pub pressed: Option<bool>,
    pub enabled: bool,
    pub svg: Option<String>,
    pub icon_size: u32,
}

pub fn toolbar(s: &State) -> [Vec<Button>; 3] {
    ui::GROUPS.map(|group| {
        group
            .iter()
            .map(|&control| Button {
                control,
                title: control.tooltip(s),
                pressed: (control == Control::Playlist).then_some(s.playlist_open),
                enabled: control.enabled(s),
                svg: control.icon(s).map(ui::Icon::svg),
                icon_size: control.icon_size(),
            })
            .collect()
    })
}

pub fn theme(name: &str) -> String {
    let ui::ControlsStyle {
        top,
        bottom,
        edge,
        hover,
        fill,
        handle,
        percent,
        boost,
    } = ui::ControlsStyle::for_theme(name);
    let ui::Colors {
        slider_groove,
        text,
        accent,
        selected,
        on_accent,
        warning,
        ..
    } = ui::Colors::for_theme(name);
    format!(
        "--base:#{bottom:06x};--seek-row:#{top:06x};--bar-edge:#{edge:06x};--bar-hover:#{hover:06x};--groove:#{slider_groove:06x};--fg:#{text:06x};--accent:#{accent:06x};--hover:#{selected:06x};--button-text:#{on_accent:06x};--warning:#{warning:06x};--volume-fill:#{fill:06x};--volume-handle:#{handle:06x};--volume-text:#{percent:06x};--boost-color:#{boost:06x}"
    )
}

/// 透明标记层与原生 range 共用同一宽度，不占用滑杆的指针区域。
pub fn marks(state: &State) -> String {
    if !state.can_seek {
        return String::new();
    }
    let mut layers = Vec::new();
    for (fraction, label) in state.timeline.markers() {
        let (color, edge, height) = if label.is_empty() {
            ("currentColor", "bottom", "3px")
        } else {
            ("var(--accent)", "top", "100%")
        };
        layers.push(format!(
            "linear-gradient({color},{color}) {}% {edge}/2px {height} no-repeat",
            fraction * 100.
        ));
    }
    if let Some((a, b)) = state.timeline.a.zip(state.timeline.b) {
        layers.push(format!(
            "linear-gradient(to right,transparent {0}%,var(--accent) {0}% {1}%,transparent {1}%) top/100% 2px no-repeat",
            a * 100., b * 100.
        ));
    }
    layers.join(",")
}

#[derive(serde::Deserialize)]
pub enum WindowAction {
    Drag,
    Minimize,
    Maximize,
    Close,
}

#[derive(serde::Serialize, PartialEq)]
pub struct Caption {
    pub frame: String,
    pub style: String,
    pub app: String,
    pub buttons: [CaptionButton; 3],
}

#[derive(serde::Serialize, PartialEq)]
pub struct CaptionButton {
    pub action: &'static str,
    pub label: &'static str,
    pub icon: String,
}

fn title_background(theme: &str, active: bool, fallback: u32) -> String {
    let Some(rows) = ui::title::gradient(theme, active) else {
        return format!("#{fallback:06x}");
    };
    let stops = rows
        .enumerate()
        .map(|(y, rgb)| format!("#{rgb:06x} {y}.5px"))
        .collect::<Vec<_>>();
    format!("linear-gradient({})", stops.join(","))
}

pub fn caption(theme: &str, maximized: bool) -> Caption {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use ui::title::{self, Button, Style};
    let Style {
        background,
        text,
        border,
        hover,
        pressed,
        close_hover,
        close_pressed,
    } = Style::for_theme(theme);
    let active = title_background(theme, true, background);
    let inactive = title_background(theme, false, background);
    let layout = title::Layout::for_theme(theme);
    let (start, end) = layout.media_insets();
    let edge = layout.inset;
    let height = layout.height;
    let button = layout.button_width(Button::Minimize);
    let close = layout.button_width(Button::Close);
    let buttons = layout.buttons.map(|button| CaptionButton {
        action: match button {
            Button::Minimize => "Minimize",
            Button::Maximize => "Maximize",
            Button::Close => "Close",
        },
        label: button.label(maximized),
        icon: STANDARD.encode(button.icon(theme, maximized).rgba(if theme == "macos" {
            10
        } else {
            14
        })),
    });
    let frame = |active| {
        title::WindowState {
            active,
            maximized,
            ..Default::default()
        }
        .frame(theme, false)
    };
    let normal = frame(true);
    Caption {
        frame: format!(
            "--frame:{}px;--frame-color:#{:06x};--inactive-frame:#{:06x}",
            normal.width,
            normal.color,
            frame(false).color
        ),
        style: format!(
            "--height:{height}px;--edge:{edge}px;--button:{button}px;--close-width:{close}px;--start:{start}px;--end:{end}px;--caption:{active};--inactive:{inactive};color:#{text:06x};--line:#{border:06x};--hover:#{hover:06x};--pressed:#{pressed:06x};--close:#{close_hover:06x};--close-pressed:#{close_pressed:06x}"
        ),
        app: STANDARD.encode(title::app_rgba(22)),
        buttons,
    }
}
