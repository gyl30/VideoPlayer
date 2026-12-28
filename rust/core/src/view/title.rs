mod theme;
use super::{Canvas, Format, Frame, ImageSurface, Result, frame, pango};
use crate::State;
use player_ui::title::{Button, Layout, Style, WindowState, app_rgba};
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

const STEP: Duration = Duration::from_millis(320);

#[derive(Default)]
struct Marquee {
    text: String,
    offset: usize,
    next: Option<Instant>,
}

impl Marquee {
    fn fit(&mut self, title: &str, overflow: bool, now: Instant) {
        if !overflow {
            self.next = None;
            return;
        }
        if self.text.is_empty() {
            self.text = format!("{title}      ");
        }
        self.next.get_or_insert(now + STEP);
    }

    fn advance(&mut self, now: Instant) -> bool {
        if self.next.is_none_or(|next| now < next) {
            return false;
        }
        let mut remaining = self.text[self.offset..].graphemes(true);
        self.offset += remaining.next().unwrap().len();
        self.offset %= self.text.len();
        self.next = Some(now + STEP);
        true
    }

    fn current(&self) -> String {
        let (head, tail) = self.text.split_at(self.offset);
        format!("{tail}{head}")
    }
}

impl Canvas {
    pub(super) fn dialog_title(
        &self,
        theme: &str,
        width: f64,
        hover: bool,
        title: &str,
    ) -> Result<()> {
        let layout = Layout::for_theme(theme);
        let style = Style::for_theme(theme);
        let window = WindowState {
            active: true,
            hover: hover.then_some(Button::Close),
            ..Default::default()
        };
        let h = f64::from(layout.height);
        self.background(theme, style, width, h, window);
        let close = layout.dialog_close(width);
        self.title_button(theme, window, Button::Close, close.start)?;
        if layout.left {
            self.layout.set_alignment(pango::Alignment::Center);
            self.text(
                title,
                close.end,
                h / 2.,
                width - close.end * 2.,
                13.,
                style.text,
            );
            self.layout.set_alignment(pango::Alignment::Left);
        } else {
            self.bold(true);
            self.text(
                title,
                14. + f64::from(layout.inset),
                h / 2.,
                close.start - 24.,
                if theme == "xp" { 13. } else { 14. },
                if theme == "dark" {
                    0xf5f5f5
                } else {
                    style.text
                },
            );
            self.bold(false);
        }
        Ok(())
    }

    fn title_button(&self, theme: &str, window: WindowState, button: Button, x: f64) -> Result<()> {
        let style = Style::for_theme(theme);
        let layout = Layout::for_theme(theme);
        let h = f64::from(layout.height);
        let hover = window.hover == Some(button);
        let down = window.pressed == Some(button) && hover;
        let face = match (window.active, hover, down) {
            (false, _, _) => theme::Face::Inactive,
            (_, _, true) => theme::Face::Pressed,
            (_, true, _) => theme::Face::Hovered,
            _ => theme::Face::Normal,
        };
        let mut icon = button.icon(theme, window.maximized);
        let (size, center) = match theme {
            "macos" => {
                self.traffic_light(button, x + 10., face)?;
                (10, x + 10.)
            }
            "xp" => {
                self.xp_button(button, x, face)?;
                (14, x + 12.)
            }
            _ => {
                if hover {
                    let color = match (button, down) {
                        (Button::Close, true) => style.close_pressed,
                        (Button::Close, false) => style.close_hover,
                        (_, true) => style.pressed,
                        (_, false) => style.hover,
                    };
                    if button == Button::Close {
                        icon = icon.with_color(0xffffff);
                    }
                    self.block(x, 0., 44., h, color);
                }
                (14, x + 22.)
            }
        };
        let mut rgba = icon.rgba(size);
        if layout.left {
            for pixel in rgba.as_chunks_mut::<4>().0 {
                pixel[3] = (u16::from(pixel[3]) * 3 / 5) as u8;
            }
        }
        self.title_icon(
            rgba,
            size as i32,
            center - f64::from(size) / 2.,
            (h - f64::from(size)) / 2.,
        )?;
        Ok(())
    }

    pub(super) fn title_icon(&self, mut rgba: Vec<u8>, size: i32, x: f64, y: f64) -> Result<()> {
        for pixel in rgba.as_chunks_mut::<4>().0 {
            let [r, g, b, a] = *pixel;
            let premultiply = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
            *pixel = [premultiply(b), premultiply(g), premultiply(r), a];
        }
        let icon = ImageSurface::create_for_data(rgba, Format::ARgb32, size, size, size * 4)?;
        self.cr.set_source_surface(&icon, x, y)?;
        self.cr.paint()?;
        Ok(())
    }
}

#[derive(Default)]
pub struct TitleBar {
    title: String,
    theme: String,
    width: u32,
    window: WindowState,
    marquee: Marquee,
}

impl TitleBar {
    pub fn scrolling(&self) -> bool {
        self.marquee.next.is_some()
    }

    pub fn update(&mut self, state: &State, width: u32, window: WindowState) -> Option<Frame> {
        self.update_at(state, width, window, Instant::now())
    }

    fn update_at(
        &mut self,
        state: &State,
        width: u32,
        window: WindowState,
        now: Instant,
    ) -> Option<Frame> {
        if width == 0 {
            return None;
        }
        let width = width.min(16_384);
        let changed = self.width != width || self.title != state.title || self.theme != state.theme;
        if changed {
            if self.title != state.title
                || (self.title.trim().is_empty() && self.theme != state.theme)
            {
                self.marquee = Marquee::default();
            }
            self.width = width;
            self.title.clone_from(&state.title);
            self.theme.clone_from(&state.theme);
        }
        let advanced = self.marquee.advance(now);
        if !changed && !advanced && self.window == window {
            return None;
        }
        self.window = window;
        Some(self.render(now).expect("无法绘制窗口标题栏"))
    }

    fn render(&mut self, now: Instant) -> Result<Frame> {
        let layout = Layout::for_theme(&self.theme);
        let style = Style::for_theme(&self.theme);
        let mut surface =
            ImageSurface::create(Format::Rgb24, self.width as i32, layout.height as i32)?;
        let c = Canvas::new(&surface)?;
        let w = f64::from(self.width);
        let h = f64::from(layout.height);
        c.background(&self.theme, style, w, h, self.window);
        let (px, weight, app_color) = match self.theme.as_str() {
            "xp" => (13., pango::Weight::Bold, style.text),
            "macos" => (13., pango::Weight::Normal, style.text),
            "light" => (14., pango::Weight::Medium, style.text),
            _ => (14., pango::Weight::Medium, 0xe7e7e7),
        };
        let set_weight = |weight| {
            let attrs = pango::AttrList::new();
            attrs.insert(pango::AttrInt::new_weight(weight));
            c.layout.set_attributes(Some(&attrs));
        };
        let y = h / 2.;
        if !layout.left {
            let margin = f64::from(layout.inset);
            c.title_icon(app_rgba(22), 22, margin + 16., h / 2. - 11.)?;
            set_weight(if weight == pango::Weight::Medium {
                pango::Weight::Semibold
            } else {
                weight
            });
            c.text("视频播放器", margin + 48., y, 80., px, app_color);
        }
        set_weight(weight);
        let (x, available) = layout.media_bounds(w);
        let text = match self.title.trim() {
            "" if layout.left => "视频播放器",
            title => title,
        };
        c.set_font_size(px);
        c.layout.set_width(-1);
        c.layout.set_text(text);
        self.marquee
            .fit(text, f64::from(c.layout.pixel_size().0) > available, now);
        if self.scrolling() {
            let rotated = self.marquee.current();
            c.layout.set_ellipsize(pango::EllipsizeMode::None);
            c.layout.set_wrap(pango::WrapMode::Char);
            c.layout
                .set_width((available.max(1.) * f64::from(pango::SCALE)) as i32);
            c.layout.set_text(&rotated);
            let end = c.layout.line_readonly(0).unwrap().length() as usize;
            c.cr.save()?;
            c.cr.rectangle(x, 0., available, h);
            c.cr.clip();
            c.text(&rotated[..end], x, y, available, px, style.text);
            c.cr.restore()?;
        } else {
            c.layout.set_alignment(pango::Alignment::Center);
            c.text(text, x, y, available, px, style.text);
        }
        let mut x = layout.buttons_start(w);
        for button in layout.buttons {
            c.title_button(&self.theme, self.window, button, x)?;
            x += f64::from(layout.button_width(button));
        }
        drop(c);
        Ok(frame(self.width, layout.height, &surface.data()?))
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_titles_scroll_by_grapheme_with_a_gap_and_stop_when_they_fit() {
        let mut bar = TitleBar::default();
        let mut state = State {
            title: "e\u{301}👨‍👩‍👦中文标题".into(),
            ..State::default()
        };
        let start = Instant::now();
        let draw = |bar: &mut TitleBar, state: &State, width, elapsed| {
            bar.update_at(state, width, WindowState::default(), start + elapsed)
        };
        let first = draw(&mut bar, &state, 345, Duration::ZERO).unwrap();
        assert!(bar.scrolling());
        assert!(draw(&mut bar, &state, 345, Duration::from_millis(319)).is_none());
        let second = draw(&mut bar, &state, 345, STEP).unwrap();
        assert_ne!(first.rgba, second.rgba);
        let mut reference = TitleBar::default();
        let rotated = State {
            title: "👨‍👩‍👦中文标题      e\u{301}".into(),
            ..State::default()
        };
        assert_eq!(
            second.rgba,
            draw(&mut reference, &rotated, 345, STEP).unwrap().rgba
        );
        for width in [365, 1000, 345] {
            let resized = draw(&mut bar, &state, width, STEP).unwrap();
            if width != 1000 {
                assert_eq!(
                    resized.rgba,
                    draw(&mut reference, &rotated, width, STEP).unwrap().rgba
                );
            }
        }
        for i in 2..12 {
            assert!(draw(&mut bar, &state, 345, STEP * i).is_some());
        }
        assert_eq!(
            first.rgba,
            draw(&mut bar, &state, 345, STEP * 12).unwrap().rgba
        );
        assert!(draw(&mut bar, &state, 1000, STEP * 13).is_some());
        assert!(!bar.scrolling());
        assert!(draw(&mut bar, &state, 1000, STEP * 14).is_none());
        state.title.clear();
        state.theme = "macos".into();
        assert_eq!(draw(&mut bar, &state, 500, STEP * 15).unwrap().height, 28);
        assert!(!bar.scrolling());
    }

    #[test]
    fn deactivation_only_dims_xp_and_macos_and_is_reversible() {
        let mut cache = TitleBar::default();
        for (theme, color) in [
            ("dark", None),
            ("light", None),
            ("xp", Some([134, 159, 227, 255])),
            ("macos", Some([232, 232, 232, 255])),
        ] {
            let state = State {
                theme: theme.into(),
                ..Default::default()
            };
            let render = |bar: &mut TitleBar, active| {
                bar.update(
                    &state,
                    500,
                    WindowState {
                        active,
                        ..Default::default()
                    },
                )
                .unwrap()
                .rgba
            };
            let initial = render(&mut cache, true);
            let inactive = render(&mut cache, false);
            assert_eq!(initial, render(&mut cache, true));
            if let Some(pixel) = color {
                let at = (15 * 500 + 170) * 4;
                assert_eq!(&inactive[at..at + 4], &pixel);
                assert_ne!(initial, inactive);
            } else {
                assert_eq!(initial, inactive);
            }
        }
    }

    #[test]
    fn window_frame_matches_title_edges_until_maximized_or_fullscreen() {
        let mut bar = TitleBar::default();
        for (name, width, color) in [
            ("light", 1, 0xc4c8cc),
            ("macos", 1, 0x6f6f6f),
            ("xp", 4, 0x0855dd),
        ] {
            let state = State {
                theme: name.into(),
                ..Default::default()
            };
            let mut window = WindowState {
                active: true,
                ..Default::default()
            };
            let frame = window.frame(name, false);
            assert_eq!((frame.width, frame.color), (width, color));
            let row = |bar: &mut TitleBar, window| {
                let image = bar.update(&state, 800, window).unwrap();
                let y = 10 * 800 * 4;
                image.rgba[y..y + 800 * 4].to_vec()
            };
            let normal = row(&mut bar, window);
            let [_, r, g, b] = color.to_be_bytes();
            let edge = [r, g, b, 255].repeat(width as usize);
            assert!(normal.starts_with(&edge) && normal.ends_with(&edge));
            assert_eq!(window.frame(name, true).width, 0);
            window.maximized = true;
            assert_eq!(window.frame(name, false).width, 0);
            let maximized = row(&mut bar, window);
            assert!(!maximized.starts_with(&edge) && !maximized.ends_with(&edge));
            window.maximized = false;
            assert_eq!(normal, row(&mut bar, window));
        }
    }

    #[test]
    fn title_changes_are_independent_of_playback_ticks() {
        let mut cache = TitleBar::default();
        let mut state = State::default();
        let mut window = WindowState {
            active: true,
            ..Default::default()
        };
        let frame = cache.update(&state, 500, window).unwrap();
        assert_eq!((frame.width, frame.height), (500, 44));
        state.elapsed = "00:03:28".into();
        state.progress = 0.6;
        assert!(cache.update(&state, 500, window).is_none());
        state.title = "片头.mp4".into();
        let named = cache.update(&state, 500, window).unwrap();
        assert_ne!(named.rgba, frame.rgba);
        window.maximized = true;
        let max = cache.update(&state, 500, window).unwrap();
        assert_ne!(named.rgba, max.rgba);
        state.theme = "light".into();
        let light = cache.update(&state, 500, window).unwrap();
        assert_eq!(&light.rgba[..4], &[196, 200, 204, 255]);
        let close = Some(Button::Close);
        window.hover = close;
        window.pressed = None;
        let hovered = cache.update(&state, 500, window).unwrap();
        window.pressed = close;
        let pressed = cache.update(&state, 500, window).unwrap();
        let at = (500 * 10 + 464) * 4;
        assert_eq!(&hovered.rgba[at..at + 4], &[232, 17, 35, 255]);
        assert_eq!(&pressed.rgba[at..at + 4], &[197, 15, 31, 255]);
        state.theme = "macos".into();
        window.hover = close;
        window.pressed = None;
        let hovered = cache.update(&state, 500, window).unwrap();
        window.pressed = close;
        let pressed = cache.update(&state, 500, window).unwrap();
        let at = (500 * 14 + 13) * 4;
        assert_eq!(&hovered.rgba[at..at + 4], &[232, 17, 35, 255]);
        assert_eq!(&pressed.rgba[at..at + 4], &[184, 53, 47, 255]);
        assert_eq!(&hovered.rgba[..4], &pressed.rgba[..4]);
        assert!(cache.update(&state, 0, window).is_none());
    }
}
