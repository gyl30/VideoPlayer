use super::{Viewport, Window, caption::Appearance, winit};
use player_core::ui::title::{self, Button, Edge};
use std::time::{Duration, Instant};
use winit::{
    event::{ElementState, MouseButton, TouchPhase, WindowEvent},
    window::{CursorIcon, ResizeDirection},
};

#[derive(Default)]
pub struct Chrome {
    pub visual: Appearance,
    pub button: Option<Button>,
    edge: Option<ResizeDirection>,
    cursor: Option<ResizeDirection>,
    resize_press: bool,
    resize_release: bool,
    last_click: Option<(Instant, f64, f64)>,
    drag: Option<(f64, f64)>,
    request: Option<Drag>,
    position: (f64, f64),
    maximized_known: bool,
}

#[derive(Debug)]
pub enum Drag {
    Move,
    Resize(ResizeDirection),
}

fn direction(edge: Edge) -> ResizeDirection {
    match edge {
        Edge::North => ResizeDirection::North,
        Edge::NorthWest => ResizeDirection::NorthWest,
        Edge::NorthEast => ResizeDirection::NorthEast,
        Edge::West => ResizeDirection::West,
        Edge::East => ResizeDirection::East,
        Edge::South => ResizeDirection::South,
        Edge::SouthWest => ResizeDirection::SouthWest,
        Edge::SouthEast => ResizeDirection::SouthEast,
    }
}

impl Drag {
    pub fn start(&self, window: &Window) {
        let result = match *self {
            Self::Move => window.drag_window(),
            Self::Resize(edge) => window.drag_resize_window(edge),
        };
        if let Err(e) = result {
            eprintln!("移动或调整窗口失败 {e}");
        }
    }
}

impl Chrome {
    pub fn handle(&mut self, event: &WindowEvent, view: Viewport, scale: f64) -> bool {
        match event {
            WindowEvent::Resized(_) => self.maximized_known = false,
            WindowEvent::CursorMoved { position, .. } => {
                let p = position.to_logical::<f64>(scale);
                self.position = (p.x, p.y);
                self.motion(view, p.x, p.y);
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if *state == ElementState::Pressed {
                    return self.press(view, self.position.0, self.position.1);
                }
                self.release();
            }
            WindowEvent::Touch(touch) => {
                let p = touch.location.to_logical::<f64>(scale);
                match touch.phase {
                    TouchPhase::Started => return self.press(view, p.x, p.y),
                    TouchPhase::Moved => self.motion(view, p.x, p.y),
                    TouchPhase::Ended => self.release(),
                    TouchPhase::Cancelled => self.cancel(),
                }
            }
            WindowEvent::CursorLeft { .. } => self.leave(),
            WindowEvent::Focused(active) => {
                self.visual.window.active = *active;
                if !active {
                    self.cancel();
                }
            }
            _ => {}
        }
        false
    }

    pub fn take_drag(&mut self) -> Option<Drag> {
        self.request.take()
    }

    pub fn sync(&mut self, window: &Window) -> bool {
        if window.fullscreen().is_some() {
            self.cancel();
            if self.cursor.take().is_some() {
                window.set_cursor(CursorIcon::Default);
            }
            return false;
        }
        if !self.maximized_known {
            self.visual.window.maximized = window.is_maximized();
            self.maximized_known = true;
        }
        if self.cursor != self.edge {
            window.set_cursor(self.edge.map_or(CursorIcon::Default, CursorIcon::from));
            self.cursor = self.edge;
        }
        match self.take_button() {
            Some(Button::Minimize) => window.set_minimized(true),
            Some(Button::Maximize) => window.set_maximized(!self.visual.window.maximized),
            Some(Button::Close) => return true,
            None => {}
        }
        false
    }

    fn take_button(&mut self) -> Option<Button> {
        let block = std::mem::take(&mut self.resize_release) || self.resize_press;
        self.button.take().filter(|_| !block)
    }

    pub fn leave(&mut self) {
        self.visual.window.hover = None;
        self.edge = None;
    }

    pub fn cancel(&mut self) {
        self.visual.cancel();
        self.button = None;
        self.resize_press = false;
        self.resize_release = false;
        self.drag = None;
        self.request = None;
        self.last_click = None;
        self.edge = None;
    }

    pub fn motion(&mut self, view: Viewport, x: f64, y: f64) {
        if view.fullscreen {
            return;
        }
        self.edge = if self.visual.window.maximized {
            None
        } else {
            title::resize_edge(x, y, view.width, view.height).map(direction)
        };
        if self.edge.is_some() {
            self.visual.window.hover = None;
        } else {
            self.visual.motion(view, x, y);
        }
        if let Some((sx, sy)) = self.drag
            && (x - sx).hypot(y - sy) > 3.
        {
            self.drag = None;
            self.last_click = None;
            self.request = Some(Drag::Move);
        }
    }

    pub fn press(&mut self, view: Viewport, x: f64, y: f64) -> bool {
        if view.fullscreen {
            return false;
        }
        self.motion(view, x, y);
        let last = self.last_click.take();
        self.resize_press = self.edge.is_some();
        self.resize_release = false;
        if let Some(edge) = self.edge {
            self.request = Some(Drag::Resize(edge));
        } else if y >= view.inset() {
            return false;
        } else if self.visual.window.hover.is_some() {
            self.visual.window.pressed = self.visual.window.hover;
        } else if last.is_some_and(|(t, sx, sy)| {
            t.elapsed() < Duration::from_millis(350) && (x - sx).hypot(y - sy) < 6.
        }) {
            self.button = Some(Button::Maximize);
        } else {
            self.last_click = Some((Instant::now(), x, y));
            self.drag = Some((x, y));
        }
        true
    }

    pub fn release(&mut self) {
        self.resize_release = std::mem::take(&mut self.resize_press);
        self.visual.window.pressed = None;
        self.request = None;
        self.drag = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn viewport() -> Viewport {
        Viewport {
            width: 1000.,
            height: 650.,
            controls: true,
            ..Viewport::default()
        }
    }

    #[test]
    fn only_windowed_chrome_intercepts_the_picture() {
        let mut chrome = Chrome::default();
        let view = viewport();
        assert_eq!(view.content().picture_height(), 510.);
        assert!(!chrome.press(view, 200., view.inset()));
        assert!(chrome.press(view, 998., 22.));
        assert!(matches!(
            chrome.request,
            Some(Drag::Resize(ResizeDirection::East))
        ));
        assert_eq!(chrome.visual.window.pressed, None);
        chrome.motion(view, 974., 22.);
        chrome.release();
        chrome.button = Some(Button::Close);
        assert!(chrome.take_button().is_none());
        assert!(chrome.request.is_none());
        chrome.motion(view, 998., 22.);
        chrome.button = Some(Button::Close);
        assert_eq!(chrome.take_button(), Some(Button::Close));
        chrome.visual.window.maximized = true;
        assert!(chrome.press(view, 998., 22.));
        assert_eq!(chrome.visual.window.pressed, Some(Button::Close));
        chrome.cancel();
        let full = Viewport {
            fullscreen: true,
            ..view
        };
        assert_eq!(full.content().picture_height(), view.height);
        assert!(!chrome.press(full, 998., 22.));
        assert_eq!(chrome.visual.window.pressed, None);
    }

    #[test]
    fn drag_and_focus_loss_interrupt_caption_double_click() {
        let mut chrome = Chrome::default();
        let view = viewport();
        assert!(chrome.press(view, 200., 20.));
        chrome.motion(view, 208., 20.);
        assert!(matches!(chrome.request, Some(Drag::Move)));
        chrome.release();
        assert!(chrome.press(view, 200., 20.));
        assert_eq!(chrome.button, None);
        chrome.cancel();
        assert!(chrome.press(view, 200., 20.));
        assert_eq!(chrome.button, None);
        chrome.release();
        assert!(chrome.press(view, 201., 20.));
        assert_eq!(chrome.button, Some(Button::Maximize));
        assert!(chrome.request.is_none());
    }
}
