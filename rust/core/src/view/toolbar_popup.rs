//! 工具栏菜单覆盖进度条，作为主窗口的子窗口接收指针，键盘仍由前端处理。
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
    paint: (Option<usize>, Option<usize>, usize),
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
            for input in m.surface.poll(0, 0)? {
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
                    Layout::BUTTON_INSET as u16,
                    self.size.0.try_into()?,
                    width,
                    height,
                )?,
                None,
            )
        };
        self.cache_rows();
        let root = self.toolbar_menu();
        let paint = (
            root.hovered,
            root.focus.filter(|_| root.keyboard_focus),
            root.scroll,
        );
        if Some(paint) != old {
            let mut image =
                cairo::ImageSurface::create(cairo::Format::Rgb24, width.into(), height.into())?;
            {
                let canvas = Canvas::new(&image)?;
                canvas.cr.translate(-l.x, -l.top);
                canvas.menu_body(self, root, &l)?;
            }
            surface.paint(&image.data()?)?;
        }
        if old.is_none() {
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
