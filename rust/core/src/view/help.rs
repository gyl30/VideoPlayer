mod geometry;
mod paint;

use super::{Canvas, Layout, Player, Result};
use crate::menu::Menu;
use geometry::{Grab, Rect};
use player_ui::{SurfaceEvent, shortcuts::help_rows, title};
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub(crate) struct HelpWindow {
    frame: f64,
    heading: f64,
    #[cfg(target_os = "linux")]
    window: Option<player_x11::surface::Surface>,
    #[cfg(target_os = "linux")]
    inline_fallback: bool,
    owner: Option<(f64, f64)>,
    rect: Option<Rect>,
    restore: Option<Rect>,
    last_click: Option<(Instant, f64, f64)>,
    drag: Option<Drag>,
    close_hover: bool,
    track_hover: bool,
    query: String,
    cursor: usize,
    selected: bool,
    list_focus: bool,
    scroll: f64,
}

impl HelpWindow {
    pub(crate) fn new(theme: &str) -> Self {
        Self {
            frame: f64::from(title::WindowState::default().frame(theme, false).width),
            heading: if theme == "macos" { 45. } else { 39. },
            ..Default::default()
        }
    }

    pub(crate) fn has_native_window(&self) -> bool {
        self.owner.is_some()
    }

    pub(crate) fn query(&self) -> &str {
        &self.query
    }

    pub(crate) fn searching(&self) -> bool {
        !self.list_focus
    }

    fn edit(&mut self, text: &str) {
        if std::mem::take(&mut self.selected) {
            self.query.clear();
            self.cursor = 0;
        }
        let input: String = text
            .chars()
            .filter(|c| !c.is_control())
            .take(32767usize.saturating_sub(self.query.chars().count()))
            .collect();
        self.query.insert_str(self.cursor, &input);
        self.cursor += input.len();
        self.scroll = 0.;
    }

    fn move_cursor(&mut self, forward: bool, delete: bool) {
        if self.selected && delete {
            self.edit("");
            return;
        }
        let next = if forward {
            self.cursor
                + self.query[self.cursor..]
                    .graphemes(true)
                    .next()
                    .map_or(0, str::len)
        } else {
            self.query[..self.cursor]
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        if delete {
            self.query
                .drain(next.min(self.cursor)..next.max(self.cursor));
            self.cursor = next.min(self.cursor);
            self.scroll = 0.;
        } else {
            self.cursor = next;
        }
        self.selected = false;
    }
}

#[derive(Clone, Copy)]
enum Drag {
    Frame(Grab),
    Scrollbar(f64),
}

const ROW: f64 = 35.;
const SEARCH: f64 = 50.;

impl Player {
    pub(crate) fn help_text(&mut self, text: &str) {
        if self.menu.help.searching() {
            self.menu.help.edit(text);
            self.menu.rows_cache = None;
            self.dirty = true;
        }
    }

    pub(crate) fn help_key(&mut self, key: &str) {
        let l = Layout::new(self);
        let help = &mut self.menu.help;
        let scale = |step| Some(l.rect().scale(l.bounds(), step));
        match key {
            "ctrl+f" | "ctrl+a" => {
                help.list_focus = false;
                help.selected = true;
            }
            "tab" | "shift+tab" => {
                help.list_focus = !help.list_focus;
                help.selected = false;
            }
            "ctrl++" | "ctrl+shift++" | "ctrl+=" | "ctrl+equal" | "ctrl+plus" => {
                help.rect = scale(1.)
            }
            "ctrl+-" | "ctrl+minus" => help.rect = scale(-1.),
            "ctrl+0" | "ctrl+digit0" => help.rect = None,
            "pagedown" => l.scroll_help(help, l.visible(help)),
            "pageup" => l.scroll_help(help, -l.visible(help)),
            "up" | "down" if help.list_focus => {
                l.scroll_help(help, if key == "up" { -20. } else { 20. })
            }
            "home" | "end" if help.list_focus => {
                l.scroll_help(help, if key == "home" { -f64::MAX } else { f64::MAX })
            }
            "home" | "end" => {
                help.cursor = if key == "home" { 0 } else { help.query.len() };
                help.selected = false;
            }
            "left" | "right" | "delete" | "backspace" if !help.list_focus => {
                help.move_cursor(
                    matches!(key, "right" | "delete"),
                    matches!(key, "delete" | "backspace"),
                );
                self.menu.rows_cache = None;
            }
            _ => return,
        }
        self.dirty = true;
    }

    pub(crate) fn wheel_help(&mut self, down: bool) {
        Layout::new(self).scroll_help(&mut self.menu.help, if down { 60. } else { -60. });
        self.dirty = true;
    }
}

#[cfg(target_os = "linux")]
impl Player {
    pub(crate) fn poll_help_window(&mut self) {
        if !self.menu.help.inline_fallback
            && let Some(parent) = self.x11_parent()
            && let Err(error) = self.update_help_window(parent)
        {
            eprintln!("无法显示独立快捷键说明，改用播放器内的帮助框 {error}");
            self.menu.help.owner = None;
            self.menu.help.inline_fallback = true;
            self.menu.help.drag = None;
            self.dirty = true;
        }
    }

    fn update_help_window(&mut self, parent: u32) -> Result<(), Box<dyn std::error::Error>> {
        use crate::Action;
        use player_x11::surface::{Input, Surface};
        let opening = self.menu.help.window.is_none();
        let mut window = match self.menu.help.window.take() {
            Some(w) => w,
            None => Surface::dialog(parent, "快捷键说明")?,
        };
        let events = window.poll()?;
        let (w, h) = window.parent_size();
        let bounds = (f64::from(w), f64::from(h));
        let help = &mut self.menu.help;
        let mut redraw = help.owner.replace(bounds) != Some(bounds);
        if redraw {
            help.rect = help.rect.map(|rect| rect.fit(bounds));
            help.drag = None;
            self.dirty = true;
        }
        // 一批事件的坐标都基于上次提交的窗口位置。
        let layout = Layout::new(self);
        for event in events {
            let local = |x: i16, y: i16| {
                (
                    (layout.x + f64::from(x)) / bounds.0,
                    (layout.top + f64::from(y)) / bounds.1,
                )
            };
            let pointer = |kind, x, y| {
                let (x, y) = local(x, y);
                Action::Surface(kind, x, y)
            };
            let action = match event {
                Input::Key(key) => Action::Key(key.into()),
                Input::Text(text) => Action::Text(text),
                Input::Scroll(n) => Action::Scroll(n),
                Input::Press(x, y) => {
                    self.handle_action(pointer(SurfaceEvent::Down, x, y));
                    let (x, y) = local(x, y);
                    Action::Pointer(x, y)
                }
                Input::Release(x, y) => pointer(SurfaceEvent::Up, x, y),
                Input::Move(x, y) => {
                    if self.menu.help.drag.is_none() {
                        let (dx, dy) = (f64::from(x), f64::from(y));
                        let edges = Grab::new(
                            layout.rect(),
                            layout.x + dx,
                            layout.top + dy,
                            layout.rows_top,
                        )
                        .map_or((0, 0), |grab| grab.edges);
                        let text = (18. ..layout.w - 67.).contains(&dx)
                            && (layout.rows_top + 12. ..layout.rows_top + 46.).contains(&dy);
                        window.dialog_cursor(edges, text)?;
                    }
                    pointer(SurfaceEvent::Move, x, y)
                }
                Input::Leave => Action::Surface(SurfaceEvent::Leave, 0., 0.),
            };
            self.handle_action(action);
            redraw |= self.dirty;
            if self.menu.panel != crate::menu::Panel::Help {
                return Ok(());
            }
        }
        let layout = Layout::new(self);
        let r = layout.rect();
        window.place(r.x as i16, r.y as i16, r.w as u16, r.h as u16)?;
        if redraw {
            let mut surface =
                cairo::ImageSurface::create(cairo::Format::Rgb24, r.w as i32, r.h as i32)?;
            let canvas = Canvas::new(&surface)?;
            canvas.cr.translate(-r.x, -r.y);
            canvas.help_dialog(self, &self.menu, &layout)?;
            drop(canvas);
            window.paint(&surface.data()?)?;
        }
        if opening {
            window.show()?;
        }
        self.menu.help.window = Some(window);
        Ok(())
    }
}

impl Layout {
    pub(super) fn help_dialog(p: &Player) -> Self {
        let help = &p.menu.help;
        let bounds = help
            .owner
            .unwrap_or((f64::from(p.size.0), f64::from(p.size.1)));
        let rect = help
            .rect
            .map_or_else(|| Rect::initial(bounds), |rect| rect.fit(bounds));
        let layout = title::Layout::for_theme(&p.lib.theme);
        let title = f64::from(layout.height) + help.frame;
        Self {
            capacity: ((rect.h - title - SEARCH) / ROW).floor().max(1.) as usize,
            x: rect.x,
            top: rect.y,
            w: rect.w,
            h: rect.y + rect.h,
            surface_width: bounds.0,
            surface_height: bounds.1,
            splitter: None,
            help_close: layout.dialog_close(rect.w),
            rows_top: title,
            separators: [None; 3],
            row: ROW,
            offset: 0.,
        }
    }

    fn rect(&self) -> Rect {
        Rect {
            x: self.x,
            y: self.top,
            w: self.w,
            h: self.h - self.top,
        }
    }
    fn bounds(&self) -> (f64, f64) {
        (self.surface_width, self.surface_height)
    }
    fn visible(&self, help: &HelpWindow) -> f64 {
        (self.h - self.top - self.rows_top - SEARCH - help.frame).max(1.)
    }
    fn wide(&self) -> bool {
        self.w >= 840.
    }

    pub(crate) fn close_help(&self, x: f64, y: f64) -> bool {
        let x = x * self.surface_width - self.x;
        let y = y * self.surface_height - self.top;
        self.help_close.contains(&x)
            && (5. ..self.rows_top).contains(&y)
            && x.min(self.w - x) >= if y < 14. { 14. } else { 5. }
    }

    fn scrollbar(&self, help: &HelpWindow) -> Option<Scrollbar> {
        let mut heights = [16.; 2];
        let mut group = "";
        for row in help_rows(&help.query) {
            let col = if self.wide() { row.column } else { 0 };
            if group != row.group {
                heights[col] += help.heading;
                group = row.group;
            }
            heights[col] += ROW;
        }
        let content = heights[0].max(heights[1]);
        let visible = self.visible(help);
        let last = content - visible;
        if last <= 0. || visible < 50. {
            return None;
        }
        let track = visible - 20.;
        let size = (track * visible / content).floor().max(28.);
        let start = self.top + self.rows_top + SEARCH + 4.;
        let step = (track - size) / last;
        Some(Scrollbar {
            start,
            top: start + (step * help.scroll.min(last)).round(),
            size,
            step,
            last,
        })
    }

    fn scroll_help(&self, help: &mut HelpWindow, delta: f64) {
        let max = self.scrollbar(help).map_or(0., |bar| bar.last);
        help.scroll = (help.scroll.min(max) + delta).clamp(0., max);
    }

    pub(crate) fn help_pointer(
        &self,
        menu: &mut Menu,
        event: SurfaceEvent,
        x: f64,
        y: f64,
    ) -> bool {
        let help = &mut menu.help;
        let on_close = event != SurfaceEvent::Leave && self.close_help(x, y);
        let (x, y) = (x * self.surface_width, y * self.surface_height);
        let right = self.x + self.w - help.frame;
        let track = event != SurfaceEvent::Leave && (right - 14. ..right - 5.).contains(&x);
        let bar = track.then(|| self.scrollbar(help)).flatten();
        let hot = bar
            .as_ref()
            .is_some_and(|b| (b.top..b.top + b.size).contains(&y));
        let changed = help.close_hover != on_close || help.track_hover != hot;
        help.close_hover = on_close;
        help.track_hover = hot;
        let title = self.top + self.rows_top;
        match event {
            SurfaceEvent::Down if !on_close => {
                if let Some(grab) = Grab::new(self.rect(), x, y, self.rows_top) {
                    if grab.is_title() {
                        if help.last_click.take().is_some_and(|(t, px, py)| {
                            t.elapsed() < Duration::from_millis(400)
                                && (x - px).abs() < 5.
                                && (y - py).abs() < 5.
                        }) {
                            let (w, h) = self.bounds();
                            if self.w == w && self.h - self.top == h {
                                help.rect = help.restore.take();
                            } else {
                                help.restore = Some(self.rect());
                                help.rect = Some(Rect { x: 0., y: 0., w, h });
                            }
                            help.drag = None;
                            return true;
                        }
                        help.last_click = Some((Instant::now(), x, y));
                    }
                    help.drag = Some(Drag::Frame(grab));
                } else if let Some(bar) = bar.filter(|b| (b.start..self.h - 16.).contains(&y)) {
                    help.drag = Some(Drag::Scrollbar(if hot {
                        y - bar.top
                    } else {
                        bar.size / 2.
                    }));
                } else if (self.x..right).contains(&x) && (title..self.h).contains(&y) {
                    help.list_focus = y >= title + SEARCH;
                    help.selected = false;
                    if !help.list_focus && (right - 95. ..right - 66.).contains(&x) {
                        help.query.clear();
                        help.cursor = 0;
                        help.scroll = 0.;
                        menu.rows_cache = None;
                    }
                }
                return true;
            }
            SurfaceEvent::Move => match help.drag {
                Some(Drag::Frame(grab)) => {
                    help.rect = Some(grab.moved(x, y, self.bounds()));
                    return true;
                }
                Some(Drag::Scrollbar(grab)) => {
                    if let Some(bar) = self.scrollbar(help) {
                        help.scroll = ((y - bar.start - grab) / bar.step)
                            .round()
                            .clamp(0., bar.last);
                        return true;
                    }
                }
                _ => {}
            },
            _ => return help.drag.take().is_some() || changed,
        }
        changed
    }
}

struct Scrollbar {
    start: f64,
    top: f64,
    size: f64,
    step: f64,
    last: f64,
}

#[cfg(test)]
impl Layout {
    pub(crate) fn help_fits(&self) -> bool {
        self.x >= 0.
            && self.top >= 0.
            && self.x + self.w <= self.surface_width
            && self.h <= self.surface_height
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Action;

    #[test]
    fn help_filters_and_uses_the_themed_close_button() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = Player::create("help_button", dir.path().into(), vec![]);
        p.resize(1000, 650);
        for (theme, close, title) in [
            ("dark", 798., 197.),
            ("light", 798., 197.),
            ("xp", 802., 197.),
            ("macos", 197., 798.),
        ] {
            p.lib.theme = theme.into();
            p.dispatch(Action::Help);
            assert!(p.text_input());
            p.dispatch(Action::Text("字幕提前".into()));
            assert_eq!(p.rows().len(), 1);
            p.dispatch(Action::Key("Tab".into()));
            assert!(!p.text_input());
            p.dispatch(Action::Key("Ctrl+F".into()));
            assert!(p.text_input());
            p.dispatch(Action::Text("Ctrl+Shift+S".into()));
            assert_eq!(p.rows().len(), 1);
            assert!(p.rows()[0].label.contains("保存截图"));
            p.dispatch(Action::Key("Ctrl+A".into()));
            p.dispatch(Action::Key("Backspace".into()));
            assert_eq!(p.rows().len(), 19);
            p.dispatch(Action::Pointer(title / 1000., 59. / 650.));
            assert!(p.state().help_open);
            p.dispatch(Action::Pointer(close / 1000., 59. / 650.));
            assert!(!p.state().help_open);
        }
    }

    #[test]
    fn help_stays_inside_window_after_move_resize_and_zoom() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = Player::create("help_resize", dir.path().into(), vec![]);
        p.resize(1000, 650);
        p.dispatch(Action::Help);
        let initial = Layout::new(&p).rect();
        assert_eq!(
            initial,
            Rect {
                x: 180.,
                y: 45.,
                w: 640.,
                h: 560.
            }
        );
        let drag = |p: &mut Player, from: (f64, f64), to: (f64, f64)| {
            for (event, (x, y)) in [
                (SurfaceEvent::Down, from),
                (SurfaceEvent::Move, to),
                (SurfaceEvent::Up, to),
            ] {
                p.dispatch(Action::Surface(event, x / 1000., y / 650.));
                assert!(Layout::new(p).help_fits());
            }
        };
        drag(&mut p, (300., 67.), (1300., 67.));
        assert_eq!(Layout::new(&p).rect().x, 360.);
        drag(&mut p, (997., 602.), (1400., 900.));
        assert_eq!(
            Layout::new(&p).rect(),
            Rect {
                x: 360.,
                y: 45.,
                w: 640.,
                h: 605.
            }
        );
        drag(&mut p, (362., 47.), (-1., -1.));
        assert_eq!(
            Layout::new(&p).rect(),
            Rect {
                x: 0.,
                y: 0.,
                w: 1000.,
                h: 650.
            }
        );
        drag(&mut p, (1., 1.), (990., 630.));
        assert_eq!(
            Layout::new(&p).rect(),
            Rect {
                x: 600.,
                y: 370.,
                w: 400.,
                h: 280.
            }
        );
        p.dispatch(Action::Key("Ctrl+0".into()));
        assert_eq!(Layout::new(&p).rect(), initial);
        p.dispatch(Action::Key("Ctrl+-".into()));
        assert!(Layout::new(&p).w < initial.w);
        p.dispatch(Action::Key("Ctrl++".into()));
        assert_eq!(Layout::new(&p).rect(), initial);
        p.resize(540, 220);
        assert!(Layout::new(&p).help_fits());
    }
}
