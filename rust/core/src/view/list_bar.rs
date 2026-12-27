use super::{Canvas, Layout, Player, Result};
use crate::menu::Menu;
use player_ui::SurfaceEvent;
use std::time::{Duration, Instant};

#[derive(Default, Clone, Copy, PartialEq)]
pub(crate) enum ListBarState {
    #[default]
    Hidden,
    Visible,
    Hovered,
    Leaving(Instant),
    Dragging(f64),
}

impl ListBarState {
    pub(crate) fn expire(&mut self, now: Instant) -> bool {
        if matches!(self, Self::Leaving(deadline) if now >= *deadline) {
            *self = Self::Hidden;
            return true;
        }
        false
    }

    fn leave(self) -> Self {
        match self {
            Self::Hidden | Self::Leaving(_) => self,
            _ => Self::Leaving(Instant::now() + Duration::from_millis(1200)),
        }
    }
}

struct Track {
    left: f64,
    width: f64,
    start: f64,
    length: f64,
    top: f64,
    size: f64,
    step: f64,
}

impl Layout {
    pub(super) const LIST_MARGIN: f64 = 12.;

    fn track(&self, menu: &Menu, theme: &str) -> Option<Track> {
        let count = menu
            .rows_cache
            .as_ref()?
            .len()
            .saturating_sub(menu.pinned());
        let (width, margin) = match theme {
            "macos" => (12., 0.),
            "xp" => (15., 0.),
            _ => (10., 4.),
        };
        let length = self.h - Self::LIST_MARGIN - self.rows_top - margin * 2.;
        if count <= self.capacity || length <= 28. {
            return None;
        }
        let size = (length * self.capacity as f64 / count as f64)
            .floor()
            .max(28.);
        let step = (length - size) / (count - self.capacity) as f64;
        let start = self.rows_top + margin;
        Some(Track {
            left: self.x + self.w - Self::LIST_MARGIN - width,
            width,
            start,
            length,
            top: start + (step * menu.scroll as f64).round(),
            size,
            step,
        })
    }

    pub(super) fn list_bar_width(&self, menu: &Menu, theme: &str) -> f64 {
        if menu.list_bar == ListBarState::Hidden {
            return 0.;
        }
        self.track(menu, theme).map_or(0., |bar| bar.width)
    }

    pub(crate) fn row_context_hit(&self, p: &Player, x: f64) -> bool {
        let right = self.x + self.offset + self.w - self.list_bar_width(&p.menu, &p.lib.theme);
        self.x_range(right - 48., right).contains(&x)
    }

    pub(crate) fn on_list_bar(&self, p: &Player, x: f64, y: f64) -> bool {
        self.track(&p.menu, &p.lib.theme)
            .is_some_and(|bar| bar.contains(self, x, y * self.surface_height))
    }
}

impl Track {
    fn contains(&self, l: &Layout, x: f64, y: f64) -> bool {
        let left = self.left + l.offset;
        l.x_range(left, left + self.width).contains(&x)
            && (self.start..self.start + self.length).contains(&y)
    }
}

impl Player {
    pub(crate) fn list_bar_event(&mut self, event: SurfaceEvent, x: f64, y: f64) -> bool {
        use ListBarState::*;
        use SurfaceEvent::*;
        let l = Layout::new(self);
        let menu = &mut self.menu;
        let Some(bar) = l.track(menu, &self.lib.theme) else {
            menu.list_bar = Hidden;
            return false;
        };
        let current = menu.list_bar;
        let y = y * l.surface_height;
        let inside = event != Leave
            && l.x_range(l.x + l.offset, l.x + l.offset + l.w).contains(&x)
            && (0. ..l.h).contains(&y);
        let on_track = inside && bar.contains(&l, x, y);
        let on_thumb = on_track && (bar.top..bar.top + bar.size).contains(&y);
        if let Dragging(grab) = current
            && event == Move
            && y.is_finite()
        {
            let start = ((y - grab - bar.start) / bar.step).round() as usize;
            self.dirty |= start != menu.scroll;
            menu.scroll = start;
            menu.fit(l.capacity);
            return true;
        }
        let next = if event == Down && on_thumb {
            Dragging(y - bar.top)
        } else if on_thumb {
            Hovered
        } else if inside {
            Visible
        } else {
            current.leave()
        };
        self.dirty |= current != next;
        menu.list_bar = next;
        if event == Down && on_track && !on_thumb {
            let page = l.capacity as isize;
            menu.scroll_list(if y < bar.top { -page } else { page }, l.capacity);
            self.dirty = true;
        }
        if on_track {
            self.dirty |= menu.hovered.take().is_some();
        }
        on_track
    }
}

impl Canvas {
    pub(super) fn list_bar(&self, p: &Player, menu: &Menu, l: &Layout) -> Result<()> {
        use ListBarState::*;
        if menu.list_bar == Hidden {
            return Ok(());
        }
        let Some(bar) = l.track(menu, &p.lib.theme) else {
            return Ok(());
        };
        let hot = matches!(menu.list_bar, Hovered | Dragging(_));
        let (width, radius) = match p.lib.theme.as_str() {
            "xp" => {
                self.block(bar.left, bar.start, bar.width, bar.length, 0xf7f7f2);
                self.color(if hot { 0xd7e3ff } else { 0xc1d3fb });
                (bar.width, 2.)
            }
            "macos" => {
                self.color(if hot { 0x86bbef } else { 0x6fabe8 });
                (bar.width, 5.)
            }
            "light" => {
                self.color_alpha(0, if hot { 112 } else { 71 });
                (8., 4.)
            }
            _ => {
                self.color_alpha(0xffffff, if hot { 91 } else { 61 });
                (8., 4.)
            }
        };
        self.scroll_thumb(bar.left, bar.top, width, bar.size, radius)
    }

    pub(super) fn scroll_thumb(
        &self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        radius: f64,
    ) -> Result<()> {
        self.cr.save()?;
        self.cr.rectangle(
            x + radius,
            y + radius,
            width - 2. * radius,
            height - 2. * radius,
        );
        self.cr.set_line_join(cairo::LineJoin::Round);
        self.cr.set_line_cap(cairo::LineCap::Round);
        self.cr.set_line_width(2. * radius);
        self.cr.stroke_preserve()?;
        self.cr.fill()?;
        self.cr.restore()?;
        Ok(())
    }
}
