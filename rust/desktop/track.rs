//! Makepad 和 Masonry 的图片控件共用进度条，尺寸单位为逻辑像素。
use player_core::{
    Frame, State,
    ui::{Colors, Timeline},
};

struct Track {
    width: usize,
    value: f64,
    enabled: bool,
    colors: Colors,
    timeline: Timeline,
}

#[derive(Default)]
pub struct SeekTrack(Option<Track>);

impl SeekTrack {
    pub fn update(&mut self, width: u32, state: &State) -> Option<Frame> {
        let width = width.max(12) as usize;
        if self.0.as_ref().is_some_and(|old| {
            old.width == width
                && old.value == state.progress
                && old.enabled == state.can_seek
                && old.colors == state.colors()
                && old.timeline == state.timeline
        }) {
            return None;
        }
        let track = self.0.insert(Track {
            width,
            value: state.progress,
            enabled: state.can_seek,
            colors: state.colors(),
            timeline: state.timeline.clone(),
        });
        Some(track.draw())
    }
}

impl Track {
    fn draw(&self) -> Frame {
        const HEIGHT: usize = 22;
        let width = self.width;
        let mut rgba = vec![0; width * HEIGHT * 4];
        let pixel = |rgb: u32| ((rgb << 8) | 255).to_be_bytes();
        let accent = pixel(self.colors.accent);
        let gray = pixel(self.colors.slider_groove);
        let center = (self.value * (width - 12) as f64).round() as usize + 6;
        for y in 5..17 {
            let row = &mut rgba[y * width * 4..][..width * 4];
            if (9..13).contains(&y) {
                let pixels = row.as_chunks_mut::<4>().0;
                pixels.fill(gray);
                if self.enabled {
                    pixels[..center].fill(accent);
                }
            }
            for x in center - 6..center + 6 {
                let r2 =
                    (2 * x as i32 + 1 - 2 * center as i32).pow(2) + (2 * y as i32 + 1 - 22).pow(2);
                if r2 <= 144 {
                    let fill = if r2 <= 64 {
                        [255; 4]
                    } else if self.enabled {
                        accent
                    } else {
                        gray
                    };
                    row[x * 4..][..4].copy_from_slice(&fill);
                }
            }
        }
        if self.enabled {
            let pos = |value: f64| ((value * width as f64) as usize).min(width - 2);
            let mut mark = |x: usize, y: usize, w: usize, h: usize, color: [u8; 4]| {
                for row in y..y + h {
                    let start = (row * width + x) * 4;
                    rgba[start..][..w * 4].as_chunks_mut::<4>().0.fill(color);
                }
            };
            if let Some((a, b)) = self.timeline.a.zip(self.timeline.b) {
                mark(pos(a), 0, pos(b).saturating_sub(pos(a)).max(2), 2, accent);
            }
            for (value, label) in self.timeline.markers() {
                if label.is_empty() {
                    mark(pos(value), HEIGHT - 3, 2, 3, pixel(self.colors.text));
                } else {
                    mark(pos(value), 0, 2, HEIGHT, accent);
                }
            }
        }
        Frame {
            width: width as u32,
            height: HEIGHT as u32,
            rgba,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_ticks_and_loop_are_distinct_at_both_edges() {
        let mut track = SeekTrack::default();
        let mut state = State {
            can_seek: true,
            timeline: Timeline {
                chapters: vec![0.25],
                a: Some(0.),
                b: Some(1.),
            },
            ..Default::default()
        };
        for width in [12_u32, 301, 832] {
            let frame = track.update(width, &state).unwrap();
            let color = |x, y| {
                let start = ((x + y * width) * 4) as usize;
                u32::from_be_bytes(frame.rgba[start..start + 4].try_into().unwrap()) >> 8
            };
            assert_eq!(color(0, 10), state.colors().accent);
            assert_eq!(color(width - 1, 10), state.colors().accent);
            assert_eq!(color(width / 2, 0), state.colors().accent);
            assert_eq!(color(width / 4, 21), state.colors().text);
            assert!(track.update(width, &state).is_none());
        }
        state.timeline = Timeline::default();
        let cleared = track.update(832, &state).unwrap();
        assert_eq!(&cleared.rgba[..4], &[0; 4]);
    }
}
