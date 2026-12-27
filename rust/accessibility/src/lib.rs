//! 为没有原生读屏接口的窗口提供控制栏和窗口操作。
use player_ui::{Action, State, title::Button};

pub enum Command {
    Player(Action),
    Window(Button),
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::Bridge;

#[cfg(not(target_os = "linux"))]
#[derive(Default)]
pub struct Bridge {
    _private: (),
}

#[cfg(not(target_os = "linux"))]
impl Bridge {
    pub fn focus(&mut self, _focused: bool) {}
    pub fn update(&mut self, _state: &State, _maximized: Option<bool>) -> Option<Command> {
        None
    }
}
