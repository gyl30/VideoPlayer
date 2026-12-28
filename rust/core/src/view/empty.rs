use super::{Canvas, Format, ImageSurface, Result, pango};
use crate::{Action, Player};
use cairo::{Gradient, LinearGradient, RadialGradient};
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OpenTarget;

impl OpenTarget {
    pub fn action(self) -> Action {
        Action::OpenMenu
    }
    pub fn label(self) -> &'static str {
        "打开文件或文件夹 (Ctrl+O)"
    }
    fn rect(w: f64, h: f64) -> (f64, f64, f64, f64) {
        ((w * 0.5).floor() - 61., (h * 0.5).floor() + 68., 122., 40.)
    }
    pub fn hit((w, h): (u32, u32), x: f64, y: f64) -> Option<Self> {
        let (w, h) = (w as f64, h as f64);
        let (left, top, width, height) = Self::rect(w, h);
        ((left..left + width).contains(&(x * w)) && (top..top + height).contains(&(y * h)))
            .then_some(Self)
    }
}

fn stops(gradient: &Gradient, steps: &[(f64, u32)]) {
    for &(at, color) in steps {
        let [_, r, g, b] = color.to_be_bytes().map(|n| n as f64 / 255.);
        gradient.add_color_stop_rgb(at, r, g, b);
    }
}

fn artwork(theme: &str) -> &'static [u8] {
    macro_rules! stack {
        ($path:literal) => {{
            static PIXELS: LazyLock<Vec<u8>> = LazyLock::new(|| {
                let mut rgba = player_ui::render_svg(
                    include_str!(concat!("../../../../icons/", $path, "media-stack.svg")),
                    88,
                )
                .take();
                for pixel in rgba.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
                rgba
            });
            &PIXELS
        }};
    }
    match theme {
        "xp" => stack!("xp/"),
        "macos" => stack!("macos/"),
        "light" => stack!("light/"),
        _ => stack!(""),
    }
}

impl Canvas {
    fn placeholder(&self, theme: &str, w: f64, h: f64) -> Result<(u32, u32)> {
        self.cr.save()?;
        self.cr.scale(w.max(1.), h.max(1.));
        let colors = if theme == "xp" {
            let gradient = LinearGradient::new(0., 0., 0., 1.);
            stops(
                &gradient,
                &[(0., 0xd7e8ff), (0.64, 0xf5f9ff), (1., 0xffffff)],
            );
            self.cr.set_source(&gradient)?;
            (0x123d88, 0x35527a)
        } else {
            let (center, radius, inner, outer, colors) = match theme {
                "light" => (0.42, 0.76, 0xffffff, 0xeaf3f1, (0x162922, 0x52635e)),
                "macos" => (0.42, 0.76, 0xfafbfc, 0xd4d9df, (0x222a34, 0x465464)),
                _ => (0.45, 0.65, 0x151e22, 0x090b0f, (0xf2f2f2, 0xafb9c4)),
            };
            let gradient = RadialGradient::new(0.5, center, 0., 0.5, center, radius);
            stops(&gradient, &[(0., inner), (1., outer)]);
            self.cr.set_source(&gradient)?;
            colors
        };
        self.cr.paint()?;
        self.cr.restore()?;
        Ok(colors)
    }

    pub(super) fn media_button(
        &self,
        theme: &str,
        rect: (f64, f64, f64, f64),
        hover: bool,
    ) -> Result<u32> {
        let (x, y, w, h) = rect;
        match theme {
            "xp" | "macos" => {
                let mac = theme == "macos";
                let g = LinearGradient::new(x, y, x, y + h);
                stops(
                    &g,
                    match (mac, hover) {
                        (true, false) => &[
                            (0., 0xd3e8fb),
                            (0.49, 0x8dc0f3),
                            (0.5, 0x68adee),
                            (1., 0xb4dcfc),
                        ],
                        (true, true) => &[
                            (0., 0xe2f1fd),
                            (0.49, 0xa3cef7),
                            (0.5, 0x7dbbf3),
                            (1., 0xc8e7fe),
                        ],
                        (false, false) => &[(0., 0xf7fcff), (0.55, 0xdceeff), (1., 0x94c4fa)],
                        (false, true) => &[(0., 0xffffff), (0.55, 0xe5f4ff), (1., 0xb3d7fc)],
                    },
                );
                self.rounded_rect(x + 0.5, y + 0.5, w - 1., h - 1., if mac { 12. } else { 3. });
                self.cr.set_source(&g)?;
                self.cr.fill_preserve()?;
                self.cr.set_line_width(1.);
                self.color(if mac { 0x3d6fa8 } else { 0x165596 });
                self.cr.stroke()?;
                Ok(if mac { 0x10233f } else { 0x103776 })
            }
            _ => {
                self.rounded_rect(x, y, w, h, 8.);
                self.color(match (theme, hover) {
                    ("light", true) => 0x07843f,
                    ("light", false) => 0x067437,
                    (_, true) => 0x65e7ad,
                    _ => 0x41da98,
                });
                self.cr.fill()?;
                Ok(if theme == "light" { 0xffffff } else { 0x111111 })
            }
        }
    }

    pub(super) fn audio(&self, title: &str, hint: &str, w: f64, h: f64, theme: &str) -> Result<()> {
        let (fg, secondary) = self.placeholder(theme, w, h)?;
        let center = h * 0.5;
        let icon = player_ui::Icon::MUSIC.with_color(secondary);
        self.title_icon(
            icon.rgba(56),
            56,
            (w * 0.5 - 28.).round(),
            (center - 60.).round(),
        )?;
        self.layout.set_alignment(pango::Alignment::Center);
        self.layout.set_ellipsize(pango::EllipsizeMode::Middle);
        self.text(title, 24., center + 18., w - 48., 16., fg);
        self.layout.set_ellipsize(pango::EllipsizeMode::End);
        self.text(hint, 24., center + 49., w - 48., 13., secondary);
        self.layout.set_alignment(pango::Alignment::Left);
        Ok(())
    }

    pub(super) fn empty(&self, p: &Player, w: f64, h: f64) -> Result<()> {
        let theme = &p.state.theme;
        let (fg, secondary) = self.placeholder(theme, w, h)?;
        let center = (h * 0.5).floor();
        let stack =
            ImageSurface::create_for_data(artwork(theme).to_vec(), Format::ARgb32, 88, 88, 88 * 4)?;
        self.cr
            .set_source_surface(&stack, (w * 0.5).floor() - 44., center - 109.)?;
        self.cr.paint()?;
        self.layout.set_alignment(pango::Alignment::Center);
        self.bold(true);
        self.text("选择媒体开始播放", 0., center + 1., w, 20., fg);
        self.text(
            "将视频、音频或文件夹拖到这里",
            0.,
            center + 35.,
            w,
            14.,
            secondary,
        );
        let rect = OpenTarget::rect(w, h);
        let text = self.media_button(theme, rect, p.interaction.open_hover.is_some())?;
        let (x, y, bw, bh) = rect;
        if let Some(icon) = player_ui::Control::Open.icon(&p.state) {
            self.title_icon(icon.with_color(text).rgba(18), 18, x + 22., y + 11.)?;
        }
        self.text("打开媒体", x + 19., y + bh * 0.5, bw - 21., 14., text);
        self.bold(false);
        self.layout.set_alignment(pango::Alignment::Left);
        Ok(())
    }
}
