//! Slint 和 Xilem 的窗口都使用 winit 0.30。
use super::winit;
use player_core::{Action, ui::SurfaceEvent};
use winit::{
    dpi::{LogicalPosition, LogicalSize},
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent},
    keyboard::{Key, ModifiersState},
    window::Window,
};
#[path = "desktop/caption.rs"]
mod caption;
#[path = "desktop/chrome.rs"]
pub mod chrome;
#[path = "desktop/drops.rs"]
mod drops;
#[path = "desktop/pointer.rs"]
mod pointer;
use pointer::Pointer;
pub use pointer::Viewport;

impl Viewport {
    pub fn inset(self) -> f64 {
        if self.fullscreen {
            0.
        } else {
            f64::from(self.title.height)
        }
    }

    pub fn content(mut self) -> Self {
        self.height = (self.height - self.inset()).max(1.);
        self
    }
}

#[derive(Default)]
pub struct Input {
    keyboard: Keyboard,
    pub dropped: drops::FileDrop,
    pub chrome: chrome::Chrome,
    cursor_hidden: bool,
    pub pointer: Pointer,
    cursor: (f64, f64),
}

impl Input {
    pub fn sync(&mut self, window: &Window, editing: bool, view: Viewport) -> bool {
        self.keyboard.sync(window, editing, view);
        let hide_cursor = view.fullscreen && !view.cursor_visible;
        if self.cursor_hidden != hide_cursor {
            window.set_cursor_visible(!hide_cursor);
            self.cursor_hidden = hide_cursor;
        }
        self.chrome.sync(window)
    }

    pub fn handle(
        &mut self,
        event: &WindowEvent,
        view: Viewport,
        scale: f64,
        player: &mut player_core::Player,
    ) {
        let inset = view.inset();
        let content = view.content();
        let editing = player.text_input();
        let compact = player.state().compact;
        let mut send = |action| player.dispatch(action);
        match event {
            WindowEvent::DroppedFile(path) => self.dropped.push(path.clone()),
            WindowEvent::MouseWheel { delta, .. } if self.cursor.1 >= inset => {
                let delta = match delta {
                    MouseScrollDelta::LineDelta(_, y) => *y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y,
                };
                let border = f64::from(view.frame.width);
                if view.controls
                    && !compact
                    && player_core::ui::layout::volume_hit(
                        self.cursor.0 - border,
                        view.height - border - self.cursor.1,
                        view.inner_width() as u32,
                    )
                {
                    send(Action::VolumeStep(delta));
                } else {
                    send(Action::Scroll(delta));
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let point = position.to_logical::<f64>(scale);
                self.cursor = (point.x, point.y);
                if point.y >= inset || self.pointer.dragging() {
                    self.pointer.motion(content, point.x, point.y - inset, send);
                } else {
                    self.pointer.leave(send);
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer.leave(send);
            }
            WindowEvent::Touch(touch) => {
                let point = touch.location.to_logical::<f64>(scale);
                let y = point.y - inset;
                match touch.phase {
                    TouchPhase::Started => {
                        self.pointer
                            .press(content, point.x, y, SurfaceEvent::Down, send);
                    }
                    TouchPhase::Moved => {
                        if y >= 0. || self.pointer.dragging() {
                            self.pointer.motion(content, point.x, y, send);
                        }
                    }
                    TouchPhase::Ended => {
                        self.pointer.release(content, point.x, y, &mut send);
                        self.pointer.leave(send);
                    }
                    TouchPhase::Cancelled => {
                        self.pointer.cancel(send);
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (x, y) = self.cursor;
                if *state == ElementState::Released {
                    if *button == MouseButton::Left {
                        self.pointer.release(content, x, y - inset, send);
                    }
                    return;
                }
                if y < inset {
                    return;
                }
                let mods = self.keyboard.modifiers;
                let press = match button {
                    MouseButton::Right => SurfaceEvent::Context,
                    MouseButton::Left if mods.control_key() || mods.super_key() => {
                        SurfaceEvent::Toggle
                    }
                    MouseButton::Left if mods.shift_key() => SurfaceEvent::Range,
                    MouseButton::Left => SurfaceEvent::Down,
                    _ => return,
                };
                self.pointer.press(content, x, y - inset, press, send);
            }
            _ => {
                if matches!(event, WindowEvent::Focused(false)) {
                    self.pointer.cancel(&mut send);
                }
                if let Some(action) = self.keyboard.handle(event, editing) {
                    send(action);
                }
            }
        }
    }
}

#[derive(Default)]
struct Keyboard {
    modifiers: ModifiersState,
    ime_position: Option<LogicalPosition<f64>>,
    composing: bool,
}

impl Keyboard {
    pub fn sync(&mut self, window: &Window, editing: bool, view: Viewport) {
        let position = editing.then(|| {
            let (x, y) = player_core::ui::layout::name_input_origin(view.inner_width());
            LogicalPosition::new(x + f64::from(view.frame.width), y + view.inset())
        });
        if self.ime_position == position {
            return;
        }
        if editing != self.ime_position.is_some() {
            self.composing = false;
            window.set_ime_allowed(editing);
        }
        if let Some(position) = position {
            window.set_ime_cursor_area(position, LogicalSize::new(1., 32.));
        }
        self.ime_position = position;
    }

    fn handle(&mut self, event: &WindowEvent, editing: bool) -> Option<Action> {
        match event {
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::Focused(false) => {
                self.modifiers = ModifiersState::empty();
                self.composing = false;
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => self.composing = editing && !text.is_empty(),
            WindowEvent::Ime(Ime::Disabled) => self.composing = false,
            WindowEvent::Ime(Ime::Commit(text)) if editing => {
                self.composing = false;
                return Some(Action::Text(text.clone()));
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state.is_pressed() && !self.composing =>
            {
                let ctrl = self.modifiers.control_key() || self.modifiers.super_key();
                if editing
                    && !ctrl
                    && let Some(text) = &event.text
                    && !text.chars().any(char::is_control)
                {
                    return Some(Action::Text(text.to_string()));
                }
                let name = match &event.logical_key {
                    Key::Character(value) => value.to_string(),
                    Key::Named(key) => format!("{key:?}").trim_start_matches("Arrow").to_owned(),
                    _ => return None,
                };
                let name = player_core::ui::shortcuts::chord(
                    &name,
                    ctrl,
                    self.modifiers.shift_key(),
                    self.modifiers.alt_key(),
                );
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
        assert!(keyboard.handle(&commit, false).is_none());
        assert!(keyboard.handle(&preedit, true).is_none());
        assert!(keyboard.composing);
        assert!(
            matches!(keyboard.handle(&commit, true), Some(Action::Text(value)) if value == "拼 音")
        );
        assert!(!keyboard.composing);
        keyboard.handle(&preedit, true);
        keyboard.handle(&WindowEvent::Focused(false), true);
        assert!(!keyboard.composing);
    }
}
