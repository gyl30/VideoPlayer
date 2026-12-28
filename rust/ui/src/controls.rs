use crate::{Icon, State};
use serde::{Deserialize, Serialize};

/// 控制栏独立于菜单背景。渐变沿整个 96px 面板连续绘制。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControlsStyle {
    pub top: u32,
    pub bottom: u32,
    pub edge: u32,
    pub hover: u32,
    pub percent: u32,
    pub fill: u32,
    pub handle: u32,
    pub boost: u32,
}

impl ControlsStyle {
    pub fn for_theme(theme: &str) -> Self {
        let colors = crate::Colors::for_theme(theme);
        let (top, bottom) = if theme == "macos" {
            (0xd6d6d6, 0xb0b0b0)
        } else {
            (colors.background, colors.background)
        };
        let (edge, hover, percent, fill, boost) = match theme {
            "light" => (0xe1e4e7, 0xe9ebee, 0x303b45, 0x07843f, 0xa85f00),
            "xp" => (0xaca899, 0xfbfaf5, 0x212121, 0x21a121, 0xa85f00),
            "macos" => (0x6f6f6f, 0xfafafa, 0x242424, 0x5aa0e4, 0x9a5b00),
            _ => (0x2a3038, 0x333b45, 0xdae2ec, 0x41da98, 0xe5a83b),
        };
        Self {
            top,
            bottom,
            edge,
            hover,
            percent,
            fill,
            boost,
            handle: if theme == "light" { fill } else { 0xffffff },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Control {
    Stop,
    Speed,
    Mute,
    Previous,
    Back,
    Toggle,
    Forward,
    Next,
    Open,
    Playlist,
}
use Control::*;
pub const TOOLS: [Control; 1] = [Mute];
pub const TRANSPORT: [Control; 7] = [Stop, Previous, Back, Toggle, Forward, Next, Speed];
pub const WINDOW: [Control; 2] = [Open, Playlist];
pub const GROUPS: [&[Control]; 3] = [&TOOLS, &TRANSPORT, &WINDOW];
pub fn controls() -> impl Iterator<Item = Control> {
    GROUPS.into_iter().flatten().copied()
}
impl Control {
    pub const fn icon_size(self) -> u32 {
        match self {
            Speed => 14,
            Back | Forward => 26,
            Toggle => 30,
            _ => 22,
        }
    }

    pub const fn width(self) -> u32 {
        match self {
            Stop | Previous | Back | Forward | Next => 38,
            Speed => 58,
            Mute => 34,
            Toggle => 48,
            Open | Playlist => 38,
        }
    }
    pub const fn height(self) -> u32 {
        match self {
            Toggle => 48,
            Mute => 36,
            _ => 38,
        }
    }
    pub fn enabled(self, s: &State) -> bool {
        if s.modal {
            return false;
        }
        match self {
            Previous => s.can_previous,
            Next => s.can_next,
            _ => true,
        }
    }
    pub fn label(self, s: &State) -> &'static str {
        match self {
            Stop => "停止",
            Speed => "播放速度",
            Mute if s.muted => "取消静音",
            Mute => "静音",
            Previous => "播放上一个",
            Back => "快退 15 秒",
            Toggle if !s.playing => "播放/暂停",
            Toggle if !s.paused => "暂停",
            Toggle => "播放",
            Forward => "快进 15 秒",
            Next => "播放下一个",
            Open => "打开媒体",
            Playlist if s.playlist_open => "隐藏播放列表",
            Playlist => "显示播放列表",
        }
    }
    pub fn tooltip(self, s: &State) -> String {
        match self {
            Mute => format!("{} · {}%", self.label(s), s.volume),
            Speed => format!("播放速度 · {}", s.rate),
            _ => self.label(s).to_owned(),
        }
    }
    pub fn icon(self, s: &State) -> Option<Icon> {
        (self != Speed).then(|| self.glyph(s))
    }
    pub fn glyph(self, s: &State) -> Icon {
        let colors = s.colors();
        let color = if !self.enabled(s) {
            colors.disabled
        } else if self == Playlist && s.playlist_open {
            match s.theme.as_str() {
                "light" => 0x07843f,
                "xp" => 0x245edc,
                _ => colors.accent,
            }
        } else {
            match s.theme.as_str() {
                "light" => 0x3c4043,
                "xp" => 0x245edc,
                "macos" => 0x333333,
                _ => 0xf2f2f2,
            }
        };
        macro_rules! svg {
            ($name:literal) => {
                include_str!(concat!("../../../icons/", $name, ".svg"))
            };
        }
        let source = match self {
            Stop => svg!("stop"),
            Speed => svg!("chevron"),
            Mute if s.muted || s.volume == 0 => svg!("volume-mute"),
            Mute if s.volume < 50 => svg!("volume-down"),
            Mute => svg!("volume-up"),
            Previous => svg!("previous"),
            Back => svg!("seek-backward-15"),
            Toggle if s.playing && !s.paused => svg!("pause"),
            Toggle => svg!("play"),
            Forward => svg!("seek-forward-15"),
            Next => svg!("next"),
            Open => svg!("open-media"),
            Playlist => svg!("playlist"),
        };
        Icon { source, color }
    }
}
