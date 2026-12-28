//! 单位为逻辑像素。先折叠音量滑杆，保留独立静音按钮。
pub const COMPACT_WIDTH: u32 = 680;
pub const BAR_HEIGHT: u32 = 96;
pub const TIME_GUTTER: u32 = 84;
pub const MIN_WIDTH: u32 = 680;
pub const MIN_HEIGHT: u32 = 420;
/// 输入法候选框跟随右侧名称面板的首行，避开 44px 标题栏。
pub fn name_input_origin(width: f64) -> (f64, f64) {
    ((width - 340.).max(0.) + 16., 44.)
}

pub fn volume_hit(x: f64, from_bottom: f64) -> bool {
    let left = TOOL_PADDING + group_width(&crate::TOOLS) + GAP;
    (left as f64..(left + VOLUME_WIDTH) as f64).contains(&x) && (25. ..45.).contains(&from_bottom)
}

pub fn volume_at(x: f64, width: f64) -> u32 {
    let radius = 5.;
    let fraction = (x - radius) / (width - 2. * radius).max(1.);
    (fraction.clamp(0., 1.) * 100.).round() as u32
}

pub fn seek_fraction(x: f64, width: f64) -> f64 {
    let edge = TIME_GUTTER as f64;
    ((x - edge) / (width - 2. * edge).max(1.)).clamp(0., 1.)
}

use crate::{Control, GROUPS};

pub const PADDING: u32 = 12;
pub const TOOL_PADDING: u32 = 4;
pub const GAP: u32 = 4;
pub const VOLUME_WIDTH: u32 = 72;
pub fn group_width(group: &[Control]) -> u32 {
    group
        .iter()
        .map(|c| c.width() + GAP)
        .sum::<u32>()
        .saturating_sub(GAP)
}
/// 自绘端的按钮位置，和原生布局一样，左右贴边、中间居中。
pub fn positions(width: u32) -> impl Iterator<Item = (Control, u32)> {
    let left = TOOL_PADDING;
    let right = width.saturating_sub(TOOL_PADDING + group_width(GROUPS[2]));
    let center = (width.saturating_sub(group_width(GROUPS[1])) / 2)
        .min(right.saturating_sub(GAP + group_width(GROUPS[1])));
    GROUPS
        .into_iter()
        .zip([left, center, right])
        .flat_map(|(group, mut x)| {
            group.iter().map(move |&c| {
                let pos = x;
                x += c.width() + GAP;
                (c, pos)
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volume_drag_stops_at_unamplified_level() {
        for width in 11..=200 {
            let width = width as f64;
            for (x, value) in [
                (-1., 0),
                (5., 0),
                (width / 2., 50),
                (width - 5., 100),
                (width + 1., 100),
            ] {
                assert_eq!(volume_at(x, width), value);
            }
        }
    }

    #[test]
    fn toolbar_fits_without_overlap() {
        for width in [MIN_WIDTH, 640, COMPACT_WIDTH - 1, COMPACT_WIDTH, 860, 1000] {
            let mut end = TOOL_PADDING;
            for (c, x) in positions(width) {
                assert!(x >= end, "{c:?} at {width}");
                end = x + c.width() + GAP;
                if c == Control::Mute && width >= COMPACT_WIDTH {
                    end += VOLUME_WIDTH + GAP;
                }
            }
            assert_eq!(end - GAP, width - TOOL_PADDING);
            assert_eq!(seek_fraction(width as f64 / 2., width as f64), 0.5);
            assert_eq!(seek_fraction(0., width as f64), 0.);
            assert_eq!(seek_fraction(width as f64, width as f64), 1.);
        }
    }
}
