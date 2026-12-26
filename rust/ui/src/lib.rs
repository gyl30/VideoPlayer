//! 各前端共享的界面模型。与解码管道、平台窗口和具体控件无关。
mod actions;
pub use actions::Action;
mod controls;
mod icons;
pub mod layout;
pub mod shortcuts;
mod theme;
pub use controls::*;
pub use icons::Icon;
use serde::Serialize;
pub use theme::{Colors, palette};
#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct State {
    pub title: String,
    pub elapsed: String,
    pub duration: String,
    pub progress: f64,
    pub volume: u32,
    pub paused: bool,
    pub playing: bool,
    pub fullscreen: bool,
    pub on_top: bool,
    pub rate: String,
    pub theme: String,
    pub controls: bool,
    pub editing: bool,
    pub menu_open: bool,
    pub muted: bool,
    pub can_play: bool,
    pub can_seek: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub video: bool,
    pub compact: bool,
    pub focus: Option<Control>,
}
impl State {
    pub fn times(&self) -> (&str, &str) {
        (&self.elapsed, &self.duration)
    }
    pub fn colors(&self) -> Colors {
        Colors::for_theme(&self.theme)
    }

    /// 仅控件外观变化时才跨语言边界传递图标与提示。
    pub fn toolbar_changed(&self, old: &Self) -> bool {
        self.theme != old.theme
            || self.volume != old.volume
            || self.rate != old.rate
            || self.focus != old.focus
            || controls().any(|c| {
                c.enabled(self) != c.enabled(old)
                    || c.icon(self) != c.icon(old)
                    || c.label(self) != c.label(old)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn luminance(color: u32) -> f64 {
        let [_, r, g, b] = color.to_be_bytes();
        let linear = |x: u8| {
            let v = f64::from(x) / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    }
    #[test]
    fn themes_have_legible_text_and_valid_icons() {
        for theme in ["dark", "light", "xp", "macos"] {
            let s = State {
                theme: theme.into(),
                ..Default::default()
            };
            let c = s.colors();
            for (fg, bg) in [
                (c.text, c.background),
                (c.accent, c.selected),
                (c.on_accent, c.accent),
                (c.danger, c.background),
            ] {
                let (a, b) = (luminance(fg), luminance(bg));
                assert!(
                    (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5,
                    "{theme} {fg:x}/{bg:x}"
                );
            }
            for icon in controls().filter_map(|c| c.icon(&s)) {
                assert!(icon.rgba(24).as_chunks::<4>().0.iter().any(|px| px[3] > 0));
            }
        }
    }
}
