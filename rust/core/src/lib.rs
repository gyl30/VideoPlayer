//! 各窗口工具包共用的播放命令、状态与画面。
mod ambient;
mod desktop;
mod engine;
mod hdr;
mod library;
mod menu;
#[cfg(target_os = "linux")]
mod mpris;
mod player;
mod preview;
mod subtitle;
mod view;
pub use player::Player;

/// 桌面请求只消费一次，由每个框架在其窗口线程执行。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WindowRequest {
    Raise,
    Quit,
}
pub use view::palette;

use serde::Serialize;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Folder,
    Previous,
    Back,
    Toggle,
    Forward,
    Next,
    Stop,
    Mute,
    Slower,
    Faster,
    Speed,
    Playlist,
    Menu,
    Fullscreen,
    Seek(f64),
    Volume(u32),
    Files(Vec<PathBuf>),
    Hover(f64),
    Leave,
    Pointer(f64, f64),
    Motion,
    Scroll(f64),
    Key(String),
    Text(String),
}

#[derive(Clone, Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct State {
    pub title: String,
    pub time: String,
    pub progress: f64,
    pub volume: u32,
    pub paused: bool,
    pub playing: bool,
    pub fullscreen: bool,
    pub on_top: bool,
    pub rate: String,
    pub theme: String,
    pub controls: bool,
    pub editing: bool,
}
