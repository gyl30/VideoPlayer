//! 各窗口工具包共用的播放命令、状态与画面。
mod ambient;
mod desktop;
mod engine;
mod geometry;

mod library;
mod menu;
#[cfg(target_os = "linux")]
mod mpris;
mod player;
mod presentation;
mod preview;
mod subtitle;
mod view;
pub use desktop::{is_wayland, x11_id};
pub use engine::yuv::YuvPlane;
pub use player::Player;
pub use player_ffmpeg::playback::TextureUpload;
pub use presentation::{Overlay, Presentation, Texture, YuvFrame};
pub use view::TitleBar;

/// 桌面请求只消费一次，由窗口线程执行。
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

#[cfg(test)]
fn test_seeds() -> impl Iterator<Item = u64> {
    let seed: Option<u64> = std::env::var("VP_UI_SEED")
        .ok()
        .map(|s| s.parse().expect("VP_UI_SEED 应为整数"));
    let count: u64 = std::env::var("VP_UI_CASES")
        .map_or(if seed.is_some() { 1 } else { 32 }, |s| {
            s.parse().expect("VP_UI_CASES 应为整数")
        });
    assert!(count > 0);
    (0..count).map(move |n| seed.unwrap_or(0).wrapping_add(n))
}

pub fn accepts_drop(path: &std::path::Path) -> bool {
    path.is_dir()
        || library::media(path)
        || path.is_file() && library::SUBS.contains(&library::extension(path).as_str())
}

#[allow(
    non_camel_case_types,
    non_upper_case_globals,
    non_snake_case,
    dead_code,
    clippy::all
)]
mod native {
    include!(concat!(env!("OUT_DIR"), "/media.rs"));
}
