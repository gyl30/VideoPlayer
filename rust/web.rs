//! 两个 WebView 端共用的画布事件和二进制帧格式。文件路径只接受原生拖放事件。
use player_core::{Action, Control, Frame, Player, State, ui};

#[derive(serde::Deserialize)]
pub enum Input {
    Seek(f64),
    Volume(u32),
    Resize(u32, u32),
    Pointer(f64, f64),
    Motion,
    Hover(f64),
    Leave,
    Scroll(f64),
    Key(String, String),
    Menu,
    Fullscreen,
}

impl Input {
    pub fn apply(self, player: &mut Player) {
        let action = match self {
            Self::Seek(x) => Action::Seek(x.clamp(0., 1.)),
            Self::Volume(x) => Action::Volume(x.min(150)),
            Self::Resize(w, h) => return player.resize(w.clamp(1, 8192), h.clamp(1, 8192)),
            Self::Pointer(x, y) => Action::Pointer(x.clamp(0., 1.), y.clamp(0., 1.)),
            Self::Motion => Action::Motion,
            Self::Hover(x) => Action::Hover(x.clamp(0., 1.)),
            Self::Leave => Action::Leave,
            Self::Scroll(y) => Action::Scroll(y),
            Self::Key(_, text) if player.text_input() && !text.is_empty() => Action::Text(text),
            Self::Key(key, _) => Action::Key(key),
            Self::Menu => Action::Menu,
            Self::Fullscreen => Action::Fullscreen,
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
    pub enabled: bool,
    pub svg: Option<String>,
}

pub fn toolbar(s: &State) -> [Vec<Button>; 3] {
    ui::GROUPS.map(|group| {
        group
            .iter()
            .map(|&control| Button {
                control,
                title: control.tooltip(s),
                enabled: control.enabled(s),
                svg: control.icon(s).map(ui::Icon::svg),
            })
            .collect()
    })
}

pub fn theme(name: &str) -> String {
    let ui::Colors {
        background,
        text,
        accent,
        selected,
        on_accent,
        ..
    } = ui::Colors::for_theme(name);
    format!(
        "--base:#{background:06x};--fg:#{text:06x};--accent:#{accent:06x};--hover:#{selected:06x};--button-text:#{on_accent:06x}"
    )
}
