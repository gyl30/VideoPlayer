//! 控制栏尺寸使用逻辑像素，绘制和指针命中共用坐标。
pub const COMPACT_WIDTH: u32 = 680;
pub const BAR_HEIGHT: u32 = 96;
pub const TIME_GUTTER: u32 = 88;
pub const MIN_WIDTH: u32 = 680;
pub const MIN_HEIGHT: u32 = 420;
/// 输入法候选框跟随右侧名称面板的首行，避开 44px 标题栏。
pub fn name_input_origin(width: f64) -> (f64, f64) {
    ((width - 340.).max(0.) + 16., 44.)
}

pub fn volume_hit(x: f64, from_bottom: f64, width: u32) -> bool {
    (VOLUME_LEFT as f64..(VOLUME_LEFT + volume_width(width)) as f64).contains(&x)
        && (19. ..51.).contains(&from_bottom)
}

pub fn volume_at(x: f64, width: f64) -> u32 {
    let radius = 7.;
    let fraction = (x - radius) / (width - 2. * radius).max(1.);
    (fraction.clamp(0., 1.) * 100.).round() as u32
}

pub fn seek_fraction(x: f64, width: f64) -> f64 {
    let edge = TIME_GUTTER as f64;
    ((x - edge) / (width - 2. * edge).max(1.)).clamp(0., 1.)
}

use crate::Control;

pub const PADDING: u32 = 16;
pub const TOOL_PADDING: u32 = 10;
pub const GAP: u32 = 4;
pub const VOLUME_WIDTH: u32 = 108;
pub const VOLUME_LEFT: u32 = TOOL_PADDING + Control::Mute.width() + GAP;
pub const PERCENT_WIDTH: u32 = 42;

fn transport_width(width: u32) -> u32 {
    (width.saturating_sub(2 * (TOOL_PADDING + GAP)) / 2).clamp(316, 396)
}

pub fn volume_width(width: u32) -> u32 {
    let left = width.saturating_sub(transport_width(width)) / 2;
    // 轨道优先达到 Qt 的 95px 建议宽度，宽裕时与末尾留白平分剩余空间。
    let available = left.saturating_sub(VOLUME_LEFT + GAP * 2 + PERCENT_WIDTH);
    available
        .min(available.div_ceil(2).max(95))
        .clamp(70, VOLUME_WIDTH)
}

/// 播放键始终居中，停止与倍速各占 58 像素，剩余间距按 3:2:2:2:2:3 分配。
pub fn positions(width: u32) -> impl Iterator<Item = (Control, u32)> {
    use Control::*;
    let center = width / 2;
    let edge = transport_width(width) / 2;
    let gap = |weight| ((edge - 158) * weight + 3u32) / 7;
    let back = 24 + gap(2);
    let previous = 62 + gap(4);
    let right = width.saturating_sub(TOOL_PADDING + Playlist.width());
    [
        (Mute, TOOL_PADDING),
        (Stop, center.saturating_sub(edge - 10)),
        (Previous, center.saturating_sub(previous + Previous.width())),
        (Back, center.saturating_sub(back + Back.width())),
        (Toggle, center.saturating_sub(24)),
        (Forward, center + back),
        (Next, center + previous),
        (Speed, center + edge - Speed.width()),
        (Open, right.saturating_sub(6 + Open.width())),
        (Playlist, right),
    ]
    .into_iter()
}

/// 原生行布局为每个按钮设置相对于上一个按钮的间距。
pub fn transport_gaps(width: u32) -> [u32; 7] {
    let mut buttons = positions(width).skip(1);
    let mut end = None;
    std::array::from_fn(|_| {
        let (control, x) = buttons.next().unwrap();
        let gap = x.saturating_sub(end.unwrap_or(x));
        end = Some(x + control.width());
        gap
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn volume_drag_stops_at_unamplified_level() {
        for width in 15..=200 {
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
    fn qt_button_centers_and_volume_bounds() {
        let buttons: Vec<_> = positions(1000).collect();
        assert!(buttons.iter().map(|(c, _)| *c).eq(crate::controls()));
        assert_eq!(buttons[0], (Control::Mute, 10));
        assert_eq!(buttons[1], (Control::Stop, 312));
        assert_eq!(buttons[7], (Control::Speed, 640));
        assert_eq!(buttons[9], (Control::Playlist, 952));
        for (width, meter) in [(680, 79), (800, 95), (1000, 102), (1080, 108)] {
            assert_eq!(volume_width(width), meter);
        }
        for width in MIN_WIDTH..=1500 {
            let (_, x) = positions(width)
                .find(|(c, _)| *c == Control::Toggle)
                .unwrap();
            assert_eq!(x + 24, width / 2);
            assert!(volume_hit(55., 35., width));
            assert!(!volume_hit(
                (VOLUME_LEFT + volume_width(width)) as f64,
                35.,
                width
            ));
        }
    }

    #[test]
    fn toolbar_fits_without_overlap() {
        for width in [MIN_WIDTH, 640, COMPACT_WIDTH - 1, COMPACT_WIDTH, 860, 1000] {
            let mut end = TOOL_PADDING;
            for (c, x) in positions(width) {
                assert!(x + GAP >= end, "{c:?} at {width}");
                end = x + c.width() + GAP;
                if c == Control::Mute && width >= COMPACT_WIDTH {
                    end += volume_width(width) + GAP + PERCENT_WIDTH;
                }
            }
            assert_eq!(end - GAP, width - TOOL_PADDING);
            assert_eq!(seek_fraction(width as f64 / 2., width as f64), 0.5);
            assert_eq!(seek_fraction(0., width as f64), 0.);
            assert_eq!(seek_fraction(width as f64, width as f64), 1.);
        }
    }
}
