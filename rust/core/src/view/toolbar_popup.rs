//! 工具栏菜单覆盖进度条，由独立表面接收指针，键盘仍由前端处理。
use super::{Canvas, Layout, Panel, Player};
use crate::{Action, menu::Menu};
use player_ui::SurfaceEvent;
use player_x11::surface::{Input, Surface};

#[derive(Default)]
pub(crate) struct ToolbarPopup {
    pub(super) disabled: bool,
    mapped: Option<Mapped>,
}

struct Mapped {
    parent: u32,
    size: (u32, u32),
    panel: Panel,
    surface: Surface,
    paint: Paint,
}

struct Paint {
    hover: Option<usize>,
    focus: Option<usize>,
    scroll: usize,
    rows: Vec<(String, bool, bool)>,
}

impl Paint {
    fn current(menu: &Menu) -> Self {
        Self {
            hover: menu.hovered,
            focus: menu.focus.filter(|_| menu.keyboard_focus),
            scroll: menu.scroll,
            rows: menu
                .rows_cache
                .as_ref()
                .unwrap()
                .iter()
                .map(|row| (row.label.clone(), row.selected, row.enabled))
                .collect(),
        }
    }

    fn matches(&self, menu: &Menu) -> bool {
        self.hover == menu.hovered
            && self.focus == menu.focus.filter(|_| menu.keyboard_focus)
            && self.scroll == menu.scroll
            && self
                .rows
                .iter()
                .map(|(label, selected, enabled)| (label, *selected, *enabled))
                .eq(menu
                    .rows_cache
                    .as_ref()
                    .unwrap()
                    .iter()
                    .map(|row| (&row.label, row.selected, row.enabled)))
    }
}

impl Player {
    fn toolbar_menu(&self) -> &Menu {
        self.menu
            .main
            .as_deref()
            .filter(|_| Layout::side_fits(self.size.0 as f64, self.menu.panel))
            .unwrap_or(&self.menu)
    }

    pub(crate) fn poll_toolbar_popup(&mut self) {
        let previous = self.desktop.popup.mapped.take();
        let Some(parent) = self.toolbar_parent(self.toolbar_menu().panel) else {
            return;
        };
        self.cache_rows();
        match self.update_toolbar_popup(parent, previous) {
            Ok(mapped) => self.desktop.popup.mapped = mapped,
            Err(error) => {
                eprintln!("无法在底栏上方显示菜单，改用画面内菜单 {error}");
                self.desktop.popup.disabled = true;
                self.menu.fit(Layout::new(self).capacity);
                self.dirty = true;
            }
        }
    }

    fn update_toolbar_popup(
        &mut self,
        parent: u32,
        previous: Option<Mapped>,
    ) -> Result<Option<Mapped>, Box<dyn std::error::Error>> {
        let root = self.toolbar_menu();
        let panel = root.panel;
        let l = Layout::for_menu(self, root);
        let previous =
            previous.filter(|m| (m.parent, m.size, m.panel) == (parent, self.size, panel));
        let width = l.w as u16;
        let height = (l.h - l.top) as u16;
        let (surface, old) = if let Some(mut m) = previous {
            let local = |x: i16, y: i16| {
                (
                    (l.x + f64::from(x)) / l.surface_width,
                    (l.top + f64::from(y)) / l.surface_height,
                )
            };
            for input in m.surface.poll()? {
                let action = match input {
                    Input::Move(x, y) => {
                        let (x, y) = local(x, y);
                        Action::Surface(SurfaceEvent::Move, x, y)
                    }
                    Input::Press(x, y) => {
                        let (x, y) = local(x, y);
                        Action::Pointer(x, y)
                    }
                    Input::Scroll(n) => Action::Scroll(n),
                    Input::Key("escape") => {
                        self.show(Panel::Closed);
                        return Ok(None);
                    }
                    Input::Leave if self.menu.panel == panel => {
                        Action::Surface(SurfaceEvent::Leave, 0., 0.)
                    }
                    _ => continue,
                };
                self.dispatch(action);
                if self.toolbar_menu().panel != panel {
                    return Ok(None);
                }
            }
            (m.surface, Some(m.paint))
        } else {
            (
                Surface::toolbar_popup(
                    parent,
                    l.x as u16,
                    (l.surface_height + f64::from(player_ui::layout::BAR_HEIGHT) - l.h).max(0.)
                        as u16,
                    self.size.0.try_into()?,
                    width,
                    height,
                )?,
                None,
            )
        };
        self.cache_rows();
        let root = self.toolbar_menu();
        let new_surface = old.is_none();
        let paint = if let Some(previous) = old.filter(|p| p.matches(root)) {
            previous
        } else {
            let mut image =
                cairo::ImageSurface::create(cairo::Format::Rgb24, width.into(), height.into())?;
            {
                let canvas = Canvas::new(&image)?;
                canvas.cr.translate(-l.x, -l.top);
                canvas.menu_body(self, root, &l)?;
            }
            surface.paint(&image.data()?)?;
            Paint::current(root)
        };
        if new_surface {
            surface.show()?;
        }
        Ok(Some(Mapped {
            parent,
            size: self.size,
            panel,
            surface,
            paint,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_rate_changes_invalidate_checkmark_without_pointer_motion() {
        let dir = tempfile::tempdir().unwrap();
        let mut player = Player::create("popup_refresh", dir.path().into(), vec![]);
        player.show(Panel::Speed);
        player.cache_rows();
        let before = Paint::current(&player.menu);
        assert!(before.matches(&player.menu));
        player.change_rate(1.5);
        player.cache_rows();
        assert!(!before.matches(&player.menu));
    }
}
