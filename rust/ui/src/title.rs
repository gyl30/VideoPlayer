mod gradient;
use crate::{Icon, icons::render};
pub use gradient::gradient;

pub const APP_ICON: &str = include_str!("../../../icons/app_icon.svg");

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Button {
    Minimize,
    Maximize,
    Close,
}
use Button::*;
pub const BUTTONS: [Button; 3] = [Minimize, Maximize, Close];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowState {
    pub active: bool,
    pub maximized: bool,
    pub hover: Option<Button>,
    pub pressed: Option<Button>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowFrame {
    pub width: u32,
    pub color: u32,
}

impl WindowState {
    pub fn frame(self, theme: &str, fullscreen: bool) -> WindowFrame {
        let (width, color) = match theme {
            "light" => (1, 0xc4c8cc),
            "xp" => (4, if self.active { 0x0855dd } else { 0x7a96df }),
            "macos" => (1, 0x6f6f6f),
            _ => (0, 0x191c21),
        };
        WindowFrame {
            width: if fullscreen || self.maximized {
                0
            } else {
                width
            },
            color,
        }
    }
}

impl Button {
    pub fn label(self, maximized: bool) -> &'static str {
        match self {
            Minimize => "最小化",
            Maximize if maximized => "还原",
            Maximize => "最大化",
            Close => "关闭",
        }
    }

    pub fn icon(self, theme: &str, maximized: bool) -> Icon {
        macro_rules! title_icon {
            ($icon:literal) => {
                match theme {
                    "macos" => include_str!(concat!("../../../icons/macos/title-", $icon, ".svg")),
                    "xp" => include_str!(concat!("../../../icons/xp/title-", $icon, ".svg")),
                    _ => include_str!(concat!("../../../icons/title-", $icon, ".svg")),
                }
            };
        }
        let source = match self {
            Minimize => title_icon!("minimize"),
            Maximize if maximized => title_icon!("restore"),
            Maximize => title_icon!("maximize"),
            Close => title_icon!("close"),
        };
        Icon {
            source,
            color: match theme {
                "light" => 0x3c4043,
                "macos" => 0x000000,
                "xp" => 0xffffff,
                _ => 0xf2f2f2,
            },
        }
    }
}

pub fn app_rgba(size: u32) -> Vec<u8> {
    if let Some(bytes) = crate::icons::raster(APP_ICON, size, 4) {
        return bytes.to_vec();
    }
    render(APP_ICON, size)
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let c = pixel.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub height: u32,
    pub left: bool,
    pub inset: u32,
    pub buttons: [Button; 3],
    button_width: u32,
    close_width: u32,
    media_start: u32,
}

impl Default for Layout {
    fn default() -> Self {
        Self::for_theme("dark")
    }
}

impl Layout {
    pub fn for_theme(theme: &str) -> Self {
        let (height, inset, button_width, close_width, media_start) = match theme {
            "macos" => (28, 7, 20, 20, 83),
            "xp" => (28, 4, 24, 26, 142),
            "light" => (44, 1, 44, 44, 144),
            _ => (44, 0, 44, 44, 143),
        };
        let left = theme == "macos";
        let buttons = if left {
            [Close, Minimize, Maximize]
        } else {
            BUTTONS
        };
        Self {
            height,
            left,
            inset,
            buttons,
            button_width,
            close_width,
            media_start,
        }
    }

    pub fn button_width(self, button: Button) -> u32 {
        if button == Close {
            self.close_width
        } else {
            self.button_width
        }
    }

    pub fn dialog_close(self, width: f64) -> std::ops::Range<f64> {
        let size = f64::from(self.close_width);
        let inset = f64::from(self.inset);
        let x = if self.left {
            inset
        } else {
            width - inset - size
        };
        x..x + size
    }

    pub fn buttons_width(self) -> u32 {
        2 * self.button_width + self.close_width
    }

    pub fn buttons_start(self, width: f64) -> f64 {
        if self.left {
            self.inset.into()
        } else {
            width - f64::from(self.inset + self.buttons_width())
        }
    }

    pub fn button_at(self, x: f64, width: f64) -> Option<Button> {
        let mut start = self.buttons_start(width);
        if !(start.max(0.)..width).contains(&x) {
            return None;
        }
        self.buttons.into_iter().find(|&button| {
            start += f64::from(self.button_width(button));
            x < start
        })
    }

    pub fn media_insets(self) -> (u32, u32) {
        let right = if self.left {
            self.media_start
        } else {
            self.inset + self.buttons_width() + 30
        };
        (self.media_start, right)
    }

    pub fn media_bounds(self, width: f64) -> (f64, f64) {
        let (left, right) = self.media_insets();
        (f64::from(left), (width - f64::from(left + right)).max(0.))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub background: u32,
    pub text: u32,
    pub border: u32,
    pub hover: u32,
    pub pressed: u32,
    pub close_hover: u32,
    pub close_pressed: u32,
}

impl Style {
    pub fn for_theme(theme: &str) -> Self {
        let (background, text, border, hover, pressed) = match theme {
            "light" => (0xffffff, 0x1a1a1a, 0xe1e4e7, 0xe9ebee, 0xdcdfe3),
            "xp" => (0x0a5ad8, 0xffffff, 0x0640ae, 0x3276ed, 0x0635a2),
            "macos" => (0xd2d2d2, 0x1a1a1a, 0x6f6f6f, 0xbababa, 0xaeaeae),
            _ => (0x191c21, 0xf5f5f5, 0x2a3038, 0x2a3038, 0x383f49),
        };
        Self {
            background,
            text,
            border,
            hover,
            pressed,
            close_hover: 0xe81123,
            close_pressed: 0xc50f1f,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Edge {
    North,
    NorthEast,
    East,
    SouthEast,
    South,
    SouthWest,
    West,
    NorthWest,
}

pub fn resize_edge(x: f64, y: f64, width: f64, height: f64) -> Option<Edge> {
    use Edge::*;
    if !(0.0..width).contains(&x) || !(0.0..height).contains(&y) {
        return None;
    }
    let right = width - x;
    let bottom = height - y;
    match () {
        _ if x < 10. && y < 10. => Some(NorthWest),
        _ if right <= 10. && y < 10. => Some(NorthEast),
        _ if x < 10. && bottom <= 10. => Some(SouthWest),
        _ if right <= 10. && bottom <= 10. => Some(SouthEast),
        _ if x < 5. => Some(West),
        _ if right <= 5. => Some(East),
        _ if y < 5. => Some(North),
        _ if bottom <= 5. => Some(South),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_corners_take_priority_only_inside_the_window() {
        use Edge::*;
        for (x, y, edge) in [
            (0., 0., NorthWest),
            (499., 0., NorthEast),
            (0., 319., SouthWest),
            (490., 310., SouthEast),
            (10., 4., North),
            (4., 10., West),
            (495., 10., East),
            (10., 315., South),
        ] {
            assert_eq!(resize_edge(x, y, 500., 320.), Some(edge));
        }
        for (x, y) in [
            (-1., 0.),
            (500., 319.),
            (0., 320.),
            (10., 5.),
            (494., 309.),
            (478., 22.),
        ] {
            assert_eq!(resize_edge(x, y, 500., 320.), None);
        }
    }
    #[test]
    fn each_theme_uses_the_same_bounds_for_buttons_and_hit_testing() {
        for (theme, height, centers) in [
            ("dark", 44, [890., 934., 978.]),
            ("light", 44, [889., 933., 977.]),
            ("macos", 28, [37., 57., 17.]),
            ("xp", 28, [934., 958., 983.]),
        ] {
            let layout = Layout::for_theme(theme);
            assert_eq!(layout.height, height);
            for (button, center) in BUTTONS.into_iter().zip(centers) {
                assert_eq!(layout.button_at(center, 1000.), Some(button));
            }
            let (start, width) = layout.media_bounds(1000.);
            for x in [start, start + width, 500.] {
                assert_eq!(layout.button_at(x, 1000.), None);
            }
            assert_eq!(layout.media_bounds(40.).1, 0.);
        }
    }

    #[test]
    fn caption_targets_follow_the_right_edge() {
        for width in [500., 800., 1000.5, 3840.] {
            for x in [-1., 14., width - 132.1, width, f64::NAN] {
                assert_eq!(Layout::default().button_at(x, width), None);
            }
            for (left, button) in [(132., Minimize), (88., Maximize), (44., Close)] {
                assert_eq!(
                    Layout::default().button_at(width - left, width),
                    Some(button)
                );
                assert_eq!(
                    Layout::default().button_at(width - left + 43.9, width),
                    Some(button)
                );
            }
        }
        assert_eq!(Maximize.label(true), "还原");
        assert_ne!(Maximize.icon("dark", true), Maximize.icon("dark", false));
        assert!(
            app_rgba(22)
                .as_chunks::<4>()
                .0
                .iter()
                .any(|&[r, _, b, a]| a > 0 && b > r)
        );
    }
}
