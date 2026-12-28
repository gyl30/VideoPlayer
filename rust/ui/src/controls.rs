use crate::{Icon, State};
use serde::{Deserialize, Serialize};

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
    Menu,
    Fullscreen,
}
use Control::*;
pub const TOOLS: [Control; 3] = [Stop, Speed, Mute];
pub const TRANSPORT: [Control; 5] = [Previous, Back, Toggle, Forward, Next];
pub const WINDOW: [Control; 4] = [Open, Playlist, Menu, Fullscreen];
pub const GROUPS: [&[Control]; 3] = [&TOOLS, &TRANSPORT, &WINDOW];
pub fn controls() -> impl Iterator<Item = Control> {
    GROUPS.into_iter().flatten().copied()
}
impl Control {
    pub const fn icon_size(self) -> u32 {
        match self {
            Back | Toggle | Forward => 24,
            _ => 20,
        }
    }

    pub const fn width(self) -> u32 {
        match self {
            Stop | Previous | Back | Forward | Next => 38,
            Speed => 58,
            Mute => 32,
            Toggle => 52,
            Open | Playlist | Menu | Fullscreen => 40,
        }
    }
    pub fn enabled(self, s: &State) -> bool {
        if s.help_open {
            return false;
        }
        match self {
            Previous => s.can_previous,
            Next => s.can_next,
            Fullscreen => s.video || s.fullscreen,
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
            Menu => "更多",
            Fullscreen if s.fullscreen => "退出全屏",
            Fullscreen => "全屏",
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
        let colors = s.colors();
        let color = if !self.enabled(s) {
            colors.disabled
        } else if self == Playlist && s.playlist_open {
            match s.theme.as_str() {
                "light" => 0x07843f,
                "xp" => 0x245edc,
                _ => colors.accent,
            }
        } else if self == Toggle {
            if s.theme == "macos" {
                0x10233f
            } else {
                colors.on_accent
            }
        } else {
            match s.theme.as_str() {
                "light" => 0x3c4043,
                "xp" => 0x245edc,
                "macos" => 0x333333,
                _ => colors.text,
            }
        };
        macro_rules! svg {
            ($name:literal) => {
                include_str!(concat!("../../../icons/", $name, ".svg"))
            };
        }
        let source = match self {
            Stop => svg!("stop"),
            Speed => return None,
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
            Menu => svg!("more"),
            Fullscreen if s.fullscreen => svg!("fullscreen-exit"),
            Fullscreen => svg!("fullscreen-enter"),
        };
        Some(Icon { source, color })
    }
}
