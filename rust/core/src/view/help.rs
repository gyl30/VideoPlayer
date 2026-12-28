use super::{Canvas, Layout, Player, Result, pango};
use crate::menu::Menu;
use player_ui::{SurfaceEvent, layout::BAR_HEIGHT, title};

#[derive(Default)]
pub(crate) struct HelpWindow {
    pub(crate) detached: bool,
    #[cfg(target_os = "linux")]
    window: Option<player_x11::surface::Surface>,
    #[cfg(target_os = "linux")]
    inline_fallback: bool,
    position: Option<(f64, f64)>,
    drag: Option<Drag>,
    close_hover: bool,
    track_pointer: Option<f64>,
}

impl HelpWindow {
    pub(crate) fn has_native_window(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.window.is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }
}

enum Drag {
    Title { x: f64, y: f64 },
    Scrollbar(f64),
}

const CLOSE: f64 = 44.;
const ROW: f64 = 34.;

const WIDTH: u32 = 520;
const HEIGHT: u32 = 420;

impl Player {
    pub fn detached_help_frame(&mut self) -> Result<crate::Frame> {
        let mut surface = self.help_surface()?;
        Ok(super::frame(WIDTH, HEIGHT, &surface.data()?))
    }

    fn help_surface(&mut self) -> Result<cairo::ImageSurface> {
        anyhow::ensure!(
            self.menu.panel == crate::menu::Panel::Help,
            "快捷键说明尚未打开"
        );
        self.menu.help.detached = true;
        self.cache_rows();
        let layout = Layout::new(self);
        self.menu.fit(layout.capacity);
        let surface =
            cairo::ImageSurface::create(cairo::Format::Rgb24, WIDTH as i32, HEIGHT as i32)?;
        Canvas::new(&surface)?.help_dialog(self, &self.menu, &layout)?;
        Ok(surface)
    }
}

#[cfg(target_os = "linux")]
impl Player {
    pub(crate) fn poll_help_window(&mut self) {
        if !self.menu.help.inline_fallback
            && let Some(parent) = self.help_parent()
            && let Err(error) = self.update_help_window(parent)
        {
            eprintln!("无法显示独立快捷键说明，改用播放器内的帮助框 {error}");
            self.menu.help = HelpWindow {
                inline_fallback: true,
                ..Default::default()
            };
            self.dirty = true;
        }
    }

    fn update_help_window(&mut self, parent: u32) -> Result<(), Box<dyn std::error::Error>> {
        use crate::Action;
        use player_x11::surface::{Input, Surface};
        let Some(mut window) = self.menu.help.window.take() else {
            let window = Surface::dialog(parent, "快捷键说明", WIDTH as u16, HEIGHT as u16)?;
            window.paint(&self.help_surface()?.data()?)?;
            window.show()?;
            self.menu.help.window = Some(window);
            self.dirty = true;
            return Ok(());
        };
        let height = title::Layout::for_theme(&self.lib.theme).height as i16;
        let events = window.poll(height, CLOSE as i16)?;
        let appearance = |menu: &Menu| {
            (
                menu.scroll,
                menu.help.close_hover,
                menu.help.track_pointer,
                matches!(menu.help.drag, Some(Drag::Scrollbar(_))),
            )
        };
        let before = appearance(&self.menu);
        for event in events {
            let local = |x: i16, y: i16| {
                (
                    f64::from(x) / f64::from(WIDTH),
                    f64::from(y) / f64::from(HEIGHT),
                )
            };
            let pointer = |kind, x, y| {
                let (x, y) = local(x, y);
                Action::Surface(kind, x, y)
            };
            let action = match event {
                Input::Key(key) => Action::Key(key.into()),
                Input::Scroll(n) => Action::Scroll(n),
                Input::Press(x, y) => {
                    self.handle_action(pointer(SurfaceEvent::Down, x, y));
                    let (x, y) = local(x, y);
                    Action::Pointer(x, y)
                }
                Input::Release(x, y) => pointer(SurfaceEvent::Up, x, y),
                Input::Move(x, y) => pointer(SurfaceEvent::Move, x, y),
                Input::Leave => Action::Surface(SurfaceEvent::Leave, 0., 0.),
            };
            self.handle_action(action);
            if self.menu.panel != crate::menu::Panel::Help {
                return Ok(());
            }
        }
        if before != appearance(&self.menu) {
            window.paint(&self.help_surface()?.data()?)?;
        }
        self.menu.help.window = Some(window);
        Ok(())
    }
}

impl Layout {
    pub(super) fn help_dialog(p: &Player, width: f64, height: f64) -> Self {
        let (width, height, surface_height) = if p.menu.help.detached {
            (f64::from(WIDTH), f64::from(HEIGHT), f64::from(HEIGHT))
        } else {
            (width, height, f64::from(p.size.1))
        };
        let w = width.min(f64::from(WIDTH));
        let h = height.min(f64::from(HEIGHT));
        let title = f64::from(title::Layout::for_theme(&p.lib.theme).height);
        let center = if p.state.fullscreen {
            f64::from(p.size.1) / 2.
        } else {
            (height + f64::from(BAR_HEIGHT) - title) / 2.
        };
        let (left, top) = p
            .menu
            .help
            .position
            .unwrap_or(((width - w) / 2., center - h / 2.));
        let top = top.clamp(0., height - h);
        Self {
            capacity: ((h - title) / ROW).floor().max(1.) as usize,
            x: left.clamp(0., width - w),
            splitter: None,
            w,
            h: top + h,
            surface_width: width,
            surface_height,
            rows_top: title,
            separators: [None; 2],
            row: ROW,
            top,
            offset: 0.,
        }
    }
    pub(crate) fn close_help(&self, x: f64, y: f64) -> bool {
        let right = self.x + self.w;
        self.x_range(right - CLOSE, right).contains(&x)
            && (self.top..self.top + self.rows_top).contains(&(y * self.surface_height))
    }

    fn scrollbar(&self, menu: &Menu) -> Option<Scrollbar> {
        let count = menu.rows_cache.as_ref()?.len();
        let last = count.checked_sub(self.capacity)?;
        let length = self.h - self.top - self.rows_top - 8.;
        if last == 0 || length < 30. {
            return None;
        }
        let size = (length * self.capacity as f64 / count as f64)
            .floor()
            .max(28.);
        let step = (length - size) / last as f64;
        let start = self.top + self.rows_top + 4.;
        Some(Scrollbar {
            start,
            top: start + step * menu.scroll as f64,
            size,
            step,
            last,
        })
    }

    pub(crate) fn help_pointer(
        &self,
        menu: &mut Menu,
        event: SurfaceEvent,
        x: f64,
        y: f64,
    ) -> bool {
        let on_close = event != SurfaceEvent::Leave && self.close_help(x, y);
        let mut changed = menu.help.close_hover != on_close;
        menu.help.close_hover = on_close;
        let (x, y) = (x * self.surface_width, y * self.surface_height);
        let right = self.x + self.w;
        let pointer =
            (event != SurfaceEvent::Leave && (right - 10. ..right).contains(&x)).then_some(y);
        changed |= menu.help.track_pointer != pointer;
        menu.help.track_pointer = pointer;
        match event {
            SurfaceEvent::Down
                if (self.x..right - CLOSE).contains(&x)
                    && (self.top..self.top + self.rows_top).contains(&y) =>
            {
                menu.help.drag = Some(Drag::Title {
                    x: x - self.x,
                    y: y - self.top,
                });
            }
            SurfaceEvent::Down if (right - 10. ..right).contains(&x) => {
                if let Some(bar) = self.scrollbar(menu)
                    && (bar.start..self.h).contains(&y)
                {
                    let grab = if (bar.top..bar.top + bar.size).contains(&y) {
                        y - bar.top
                    } else {
                        bar.size / 2.
                    };
                    menu.help.drag = Some(Drag::Scrollbar(grab));
                }
            }
            SurfaceEvent::Move => {}
            _ => menu.help.drag = None,
        }
        match menu.help.drag {
            Some(Drag::Title {
                x: grab_x,
                y: grab_y,
            }) => {
                let position = (x - grab_x, y - grab_y);
                menu.help.position = Some(position);
                changed || position != (self.x, self.top)
            }
            Some(Drag::Scrollbar(grab)) => {
                let Some(bar) = self.scrollbar(menu) else {
                    return changed;
                };
                let index = ((y - bar.start - grab) / bar.step).round() as usize;
                let old = menu.scroll;
                menu.scroll = index.min(bar.last);
                changed || menu.scroll != old
            }
            None => changed,
        }
    }
}

struct Scrollbar {
    start: f64,
    top: f64,
    size: f64,
    step: f64,
    last: usize,
}

impl Canvas {
    pub(super) fn help_dialog(&self, p: &Player, menu: &Menu, l: &Layout) -> Result<()> {
        let colors = p.state.colors();
        let mid = l.top + l.rows_top / 2.;
        let right = l.x + l.w;
        let table = l.top + l.rows_top;
        let column = (l.w - 10.) / 2.;
        self.cr.save()?;
        self.cr.rectangle(l.x, l.top, l.w, l.h - l.top);
        self.cr.clip();
        self.block(l.x, l.top, l.w, l.h - l.top, colors.seek_row);
        self.block(l.x, l.top, l.w, l.rows_top, colors.background);
        self.bold(true);
        self.text("快捷键说明", l.x + 14., mid, l.w - 60., 14., colors.text);
        self.bold(false);
        if menu.help.close_hover {
            self.block(
                right - CLOSE,
                l.top,
                CLOSE,
                l.rows_top,
                colors.splitter_border,
            );
        }
        let size = if p.lib.theme == "macos" { 10 } else { 14 };
        let icon = title::Button::Close.icon(&p.lib.theme, false);
        let half = f64::from(size) / 2.;
        self.title_icon(
            icon.rgba(size),
            size as i32,
            right - CLOSE / 2. - half,
            mid - half,
        )?;
        let grid = colors.splitter_border;
        let text = if p.lib.theme == "dark" {
            0xd8d8d8
        } else {
            colors.text
        };
        self.block(l.x, table - 1., l.w, 1., grid);
        self.block(l.x + column - 1., table, 1., l.h - table, grid);
        let rows = menu.rows_cache.as_ref().unwrap();
        for (i, row) in rows.iter().skip(menu.scroll).take(l.capacity).enumerate() {
            let y = table + ROW * i as f64;
            self.block(l.x, y + ROW - 1., l.w - 10., 1., grid);
            let (description, keys) = row.label.split_once("   ").unwrap_or((&row.label, ""));
            self.layout.set_alignment(pango::Alignment::Center);
            let mid = y + (ROW - 1.) / 2.;
            self.text(keys, l.x + 6., mid, column - 13., 12., text);
            self.layout.set_alignment(pango::Alignment::Left);
            self.bold(true);
            self.text(
                description,
                l.x + column + 13.,
                mid,
                column - 27.,
                12.,
                text,
            );
            self.bold(false);
        }
        if let Some(bar) = l.scrollbar(menu) {
            let hot = menu
                .help
                .track_pointer
                .is_some_and(|y| (bar.top..bar.top + bar.size).contains(&y))
                || matches!(menu.help.drag, Some(Drag::Scrollbar(_)));
            if p.lib.theme == "dark" {
                self.color_alpha(0xffffff, if hot { 91 } else { 61 });
            } else {
                self.color_alpha(0, if hot { 112 } else { 71 });
            }
            self.scroll_thumb(right - 10., bar.top, 8., bar.size, 4.)?;
        }
        self.cr.restore()?;
        Ok(())
    }
}
