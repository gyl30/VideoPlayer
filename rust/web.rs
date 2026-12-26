//! 两个 WebView 端共用的画布事件和二进制帧格式。文件路径只接受原生拖放事件。
use player_core::{Action, Frame, Player};

#[derive(serde::Deserialize)]
pub enum Input {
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

pub fn theme(name: &str) -> String {
    let (base, fg, accent, hover) = player_core::palette(name);
    let button_text = if name == "dark" { "#101915" } else { "#ffffff" };
    format!(
        "--base:#{base:06x};--fg:#{fg:06x};--accent:#{accent:06x};--hover:#{hover:06x};--button-text:{button_text}"
    )
}
