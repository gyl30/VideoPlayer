use super::pointer::Viewport;
use player_core::ui::title::WindowState;
use std::time::{Duration, Instant};

#[derive(Default, Clone, Copy, PartialEq)]
pub struct Appearance {
    pub window: WindowState,
    hover_since: Option<Instant>,
}

impl Appearance {
    pub fn motion(&mut self, view: Viewport, x: f64, y: f64) {
        let hover = if (0. ..f64::from(view.title.height)).contains(&y) {
            view.title.button_at(x, view.width)
        } else {
            None
        };
        if self.window.hover != hover {
            self.window.hover = hover;
            self.hover_since = hover.map(|_| Instant::now());
        }
    }

    pub fn tooltip(&self) -> &'static str {
        match (self.window.hover, self.window.pressed, self.hover_since) {
            (Some(key), None, Some(start)) if start.elapsed() >= Duration::from_millis(500) => {
                key.label(self.window.maximized)
            }
            _ => "",
        }
    }

    pub fn cancel(&mut self) {
        self.window.hover = None;
        self.window.pressed = None;
    }
}
