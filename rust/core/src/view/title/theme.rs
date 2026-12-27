use super::{Button, Canvas, Result, Style};
use cairo::{Gradient, LinearGradient, RadialGradient};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

fn stops(gradient: &Gradient, colors: &[(f64, u32)]) {
    for &(position, color) in colors {
        let [_, r, g, b] = color.to_be_bytes();
        gradient.add_color_stop_rgb(
            position,
            f64::from(r) / 255.,
            f64::from(g) / 255.,
            f64::from(b) / 255.,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Face {
    Normal,
    Hovered,
    Pressed,
    Inactive,
}

impl Canvas {
    pub(super) fn background(&self, theme: &str, style: Style, w: f64, h: f64, active: bool) {
        let (margin, frame, bottom) = match theme {
            "xp" => (4., if active { 0x0855dd } else { 0x7a96df }, None),
            "macos" => (
                1.,
                0x6f6f6f,
                Some(if active { style.border } else { 0xa6a6a6 }),
            ),
            "light" => (1., 0xc4c8cc, Some(style.border)),
            _ => (0., style.background, Some(style.border)),
        };
        self.block(0., 0., w, h, frame);
        let width = w - margin * 2.;
        if let Some(rows) = player_ui::title::gradient(theme, active) {
            for (y, rgb) in rows.enumerate() {
                self.block(margin, y as f64, width, 1., rgb);
            }
        } else if theme == "light" {
            self.block(margin, 1., width, h - 1., style.background);
        }
        if let Some(rgb) = bottom {
            self.block(margin, h - 1., width, 1., rgb);
        }
    }

    pub(super) fn traffic_light(&self, button: Button, x: f64, face: Face) -> Result<()> {
        let (rim, light, shade, pressed) = match button {
            Button::Close => (0x9c2f2a, 0xffa79e, 0xe2463f, 0xb8352f),
            Button::Minimize => (0xa06f14, 0xffe08a, 0xeaa21f, 0xc08216),
            Button::Maximize => (0x3f7a22, 0xc3f09a, 0x5fb034, 0x4a8e27),
        };
        self.cr.new_path();
        self.cr.arc(x, 14., 6.5, 0., TAU);
        if face == Face::Inactive {
            self.color(0xcfcfcf);
        } else if face == Face::Pressed {
            self.color(pressed);
        } else if face == Face::Hovered && button == Button::Close {
            self.color(0xe81123);
        } else {
            let gradient = RadialGradient::new(x, 18.9, 0., x, 17.5, 10.5);
            stops(&gradient, &[(0., light), (1., shade)]);
            self.cr.set_source(&gradient)?;
        }
        self.cr.fill_preserve()?;
        self.color(if face == Face::Inactive {
            0x9a9a9a
        } else {
            rim
        });
        self.cr.set_line_width(1.);
        self.cr.stroke()?;
        Ok(())
    }

    pub(super) fn xp_button(&self, button: Button, x: f64, face: Face) -> Result<()> {
        let colors: &[_] = match (button, face) {
            (_, Face::Inactive) => &[(0., 0xb4c6f2), (1., 0x8da5e3)],
            (Button::Close, Face::Pressed) => &[(0., 0xb53a13), (1., 0xd9572f)],
            (Button::Close, Face::Hovered) => &[(0., 0xf6bba6), (0.45, 0xe86f48), (1., 0xc8461d)],
            (Button::Close, Face::Normal) => &[(0., 0xee9c80), (0.45, 0xd9572f), (1., 0xb53a13)],
            (_, Face::Pressed) => &[(0., 0x1c4fc9), (1., 0x3a72e6)],
            (_, Face::Hovered) => &[(0., 0xa4c5fb), (0.45, 0x5a8df0), (1., 0x2c5fd8)],
            _ => &[(0., 0x7daaf8), (0.45, 0x3a72e6), (1., 0x1c4fc9)],
        };
        let gradient = LinearGradient::new(x + 1., 3., x + 23., 25.);
        stops(&gradient, colors);
        self.cr.set_source(&gradient)?;
        self.cr.new_path();
        for (cx, cy, start) in [
            (x + 20., 6., -FRAC_PI_2),
            (x + 20., 22., 0.),
            (x + 4., 22., FRAC_PI_2),
            (x + 4., 6., PI),
        ] {
            self.cr.arc(cx, cy, 2.5, start, start + FRAC_PI_2);
        }
        self.cr.close_path();
        self.cr.fill_preserve()?;
        self.cr.set_line_width(1.);
        self.color(if face == Face::Inactive {
            0xd8e4f8
        } else {
            0xffffff
        });
        self.cr.stroke()?;
        Ok(())
    }
}
