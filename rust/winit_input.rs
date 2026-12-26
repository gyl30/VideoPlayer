//! Slint 和 Xilem 的窗口都使用 winit 0.30。
use super::winit::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Ime, WindowEvent},
    keyboard::{Key, ModifiersState},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::Window,
};
use player_core::Action;

pub fn wayland(window: &Window) -> bool {
    window
        .window_handle()
        .is_ok_and(|h| matches!(h.as_raw(), RawWindowHandle::Wayland(_)))
}

#[derive(Default)]
pub struct Keyboard {
    modifiers: ModifiersState,
    editing: bool,
    composing: bool,
}

impl Keyboard {
    pub fn sync(&mut self, window: &Window, editing: bool) {
        if self.editing == editing {
            return;
        }
        self.editing = editing;
        self.composing = false;
        window.set_ime_allowed(editing);
        if editing {
            let width = window
                .inner_size()
                .to_logical::<f64>(window.scale_factor())
                .width;
            let (x, y) = player_core::ui::layout::name_input_origin(width);
            window.set_ime_cursor_area(LogicalPosition::new(x, y), LogicalSize::new(1., 32.));
        }
    }

    pub fn handle(&mut self, event: &WindowEvent) -> Option<Action> {
        match event {
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::Focused(false) => {
                self.modifiers = ModifiersState::empty();
                self.composing = false;
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                self.composing = self.editing && !text.is_empty()
            }
            WindowEvent::Ime(Ime::Disabled) => self.composing = false,
            WindowEvent::Ime(Ime::Commit(text)) if self.editing => {
                self.composing = false;
                return Some(Action::Text(text.clone()));
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed() && !self.composing =>
            {
                let ctrl = self.modifiers.control_key() || self.modifiers.super_key();
                if self.editing
                    && !ctrl
                    && let Some(text) = &event.text
                    && !text.chars().any(char::is_control)
                {
                    return Some(Action::Text(text.to_string()));
                }
                let mut name = match &event.logical_key {
                    Key::Character(value) => value.to_string(),
                    Key::Named(key) => format!("{key:?}").trim_start_matches("Arrow").to_owned(),
                    _ => return None,
                };
                if self.modifiers.shift_key() && (ctrl || name == "Tab") {
                    name.insert_str(0, "Shift+");
                }
                if ctrl {
                    name.insert_str(0, "Ctrl+");
                }
                return Some(Action::Key(name));
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_committed_ime_text_reaches_the_editor() {
        let mut keyboard = Keyboard::default();
        let preedit = WindowEvent::Ime(Ime::Preedit("pin".into(), Some((0, 3))));
        let commit = WindowEvent::Ime(Ime::Commit("拼 音".into()));
        assert!(keyboard.handle(&commit).is_none());
        keyboard.editing = true;
        assert!(keyboard.handle(&preedit).is_none());
        assert!(keyboard.composing);
        assert!(matches!(keyboard.handle(&commit), Some(Action::Text(value)) if value == "拼 音"));
        assert!(!keyboard.composing);
        keyboard.handle(&preedit);
        keyboard.handle(&WindowEvent::Focused(false));
        assert!(!keyboard.composing);
    }
}
