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
pub use player_ui as ui;
pub use ui::{Action, Control, State, palette};

#[derive(Clone, Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}
