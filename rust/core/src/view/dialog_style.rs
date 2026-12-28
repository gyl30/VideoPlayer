use super::{Canvas, Result};
use crate::geometry::Rect;
macro_rules! dialog_icon {
    ($name:literal) => {{
        static MASK: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
            player_ui::render_svg(
                include_str!(concat!("../../../../icons/", $name, ".svg")),
                20,
            )
            .data()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| p[3])
            .collect()
        });
        MASK.as_slice()
    }};
}

impl Canvas {
    pub(super) fn dialog_icon(&self, mask: &[u8], x: f64, y: f64, color: u32) -> Result<()> {
        let surface =
            super::ImageSurface::create_for_data(mask.to_vec(), super::Format::A8, 20, 20, 20)?;
        self.color(color);
        self.cr
            .mask_surface(&surface, x.round(), (y - 10.).round())?;
        Ok(())
    }

    pub(super) fn field(
        &self,
        Rect(x, y, w, h): Rect,
        background: u32,
        border: u32,
        radius: f64,
    ) -> Result<()> {
        self.rounded_rect(x + 0.5, y + 0.5, w - 1., h - 1., radius);
        self.color(background);
        self.cr.fill_preserve()?;
        self.color(border);
        self.cr.set_line_width(1.);
        self.cr.stroke()?;
        Ok(())
    }
}
pub(super) struct DialogStyle {
    pub(super) bg: u32,
    pub(super) base: u32,
    pub(super) control: u32,
    pub(super) border: u32,
    pub(super) fg: u32,
    pub(super) selected: u32,
    pub(super) on_selected: u32,
    pub(super) hover: u32,
    pub(super) accent: u32,
    pub(super) radius: f64,
}
impl DialogStyle {
    pub(super) fn new(theme: &str) -> Self {
        let (bg, base, control, border, fg, selected, on_selected, hover, accent, radius) =
            match theme {
                "xp" => (
                    0xece9d8, 0xffffff, 0xffffff, 0x7f9db9, 0x000000, 0x316ac5, 0xffffff, 0xd9eaff,
                    0x0046d5, 0.,
                ),
                "light" => (
                    0xffffff, 0xffffff, 0xf1f4f5, 0xa7b3bb, 0x1a1a1a, 0xd3ecdd, 0x1a1a1a, 0xe9edf1,
                    0x07843f, 7.,
                ),
                "macos" => (
                    0xededed, 0xffffff, 0xf1f4f5, 0x8a8a8a, 0x1a1a1a, 0xb5d5ff, 0x000000, 0xe1e9f4,
                    0x1d62c4, 3.,
                ),
                _ => (
                    0x191c21, 0x111419, 0x262b33, 0x353c47, 0xd7dee8, 0x174537, 0xffffff, 0x252d37,
                    0x41da98, 7.,
                ),
            };
        Self {
            bg,
            base,
            control,
            border,
            fg,
            selected,
            on_selected,
            hover,
            accent,
            radius,
        }
    }
}
