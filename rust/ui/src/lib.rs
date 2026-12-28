//! 各前端共享的界面模型。与解码管道、平台窗口和具体控件无关。
mod actions;
mod clicks;
pub use actions::{Action, SurfaceEvent};
pub use clicks::Clicks;
mod controls;
mod icons;
pub mod layout;
pub mod shortcuts;
mod theme;
pub mod title;
pub use controls::*;
pub use icons::{Icon, PlaylistIcon, render as render_svg};
use serde::Serialize;
pub use theme::{Colors, palette};
#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct Timeline {
    pub chapters: Vec<f64>,
    pub a: Option<f64>,
    pub b: Option<f64>,
}

impl Timeline {
    pub fn markers(&self) -> impl Iterator<Item = (f64, &'static str)> + '_ {
        self.chapters
            .iter()
            .map(|&t| (t, ""))
            .chain(self.a.map(|t| (t, "A")))
            .chain(self.b.map(|t| (t, "B")))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccessibleRow {
    pub index: usize,
    pub label: String,
    pub selected: bool,
    pub enabled: bool,
    pub focused: bool,
}

#[derive(Clone, Debug, Serialize, Default, PartialEq)]
pub struct State {
    #[serde(skip)]
    pub accessible_rows: Vec<AccessibleRow>,
    pub timeline: Timeline,
    pub playlist_open: bool,
    pub accessible_text: String,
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
    pub cursor_visible: bool,
    pub editing: bool,
    pub menu_open: bool,
    pub help_open: bool,
    pub modal: bool,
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
    pub fn intercepts_close(&self) -> bool {
        self.modal || self.fullscreen
    }

    pub fn rate_label(&self) -> String {
        format!("{} ⌄", self.rate)
    }

    pub fn slider_volume(&self) -> u32 {
        self.volume.min(100)
    }

    pub fn volume_boost(&self) -> f64 {
        self.volume.saturating_sub(100).min(50) as f64 / 50.
    }

    pub fn controls_style(&self) -> ControlsStyle {
        ControlsStyle::for_theme(&self.theme)
    }

    pub fn volume_fill(&self) -> u32 {
        let style = self.controls_style();
        if self.volume > 100 {
            style.boost
        } else {
            style.fill
        }
    }

    pub fn volume_handle(&self) -> u32 {
        let style = self.controls_style();
        if self.volume > 100 {
            style.boost
        } else {
            style.handle
        }
    }

    pub fn volume_text_color(&self) -> u32 {
        if self.volume > 100 {
            self.colors().warning
        } else {
            self.controls_style().percent
        }
    }

    pub fn window_title(&self) -> String {
        if self.title.is_empty() {
            "视频播放器".into()
        } else {
            format!("{} - 视频播放器", self.title)
        }
    }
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
