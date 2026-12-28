use crate::Control;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
pub enum SurfaceEvent {
    Move,
    Down,
    Up,
    Leave,
    Context,
    Toggle,
    Range,
    Double,
}

#[derive(Clone, Debug)]
pub enum Action {
    ActivateRow(usize, String),
    OpenMenu,
    History,
    Help,
    CycleOrder,
    Chapter(bool),
    ExitFullscreen,
    AudioDelay(i32),
    SubtitleDelay(i32),
    Screenshot,
    Info,
    Subtitles,
    OnTop,
    LoopMark,
    Step(bool),
    Open,
    Folder,
    Previous,
    Back,
    Play,
    Pause,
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
    Scrub(f64),
    CommitSeek,
    CancelSeek,
    ControlsHover(bool),
    ControlsFocus(bool),
    Surface(SurfaceEvent, f64, f64),
    Volume(u32),
    Files(Vec<PathBuf>),
    DropFiles(Vec<PathBuf>),
    Hover(f64),
    Leave,
    Pointer(f64, f64),
    Motion,
    Hint(Control),
    Scroll(f64),
    VolumeStep(f64),
    Key(String),
    Text(String),
}

impl From<Control> for Action {
    fn from(c: Control) -> Self {
        match c {
            Control::Open => Self::OpenMenu,
            Control::Previous => Self::Previous,
            Control::Back => Self::Back,
            Control::Toggle => Self::Toggle,
            Control::Forward => Self::Forward,
            Control::Next => Self::Next,
            Control::Stop => Self::Stop,
            Control::Mute => Self::Mute,
            Control::Speed => Self::Speed,
            Control::Playlist => Self::Playlist,
            Control::Menu => Self::Menu,
            Control::Fullscreen => Self::Fullscreen,
        }
    }
}
