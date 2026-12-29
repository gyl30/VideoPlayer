//! 与 C++ 画面留白效果采用相同的采样网格、模糊半径和亮度。
use crate::engine::Picture;

const N: usize = 32;
const SAMPLES: usize = 4;

pub fn background(pic: &Picture) -> Picture {
    let pixels = &*pic.bgra;
    sampled(pic.width, pic.height, |x, y| {
        let i = (y * pic.width as usize + x) * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    })
}

pub(crate) fn sampled(width: i32, height: i32, pixel: impl Fn(usize, usize) -> [u8; 3]) -> Picture {
    let mut grid = [[0f32; 3]; N * N];
    let point = |i, size: i32| (2 * i + 1) * size as usize / (2 * N * SAMPLES);
    for y in 0..N * SAMPLES {
        let row = point(y, height);
        for x in 0..N * SAMPLES {
            let bgr = pixel(point(x, width), row);
            let cell = &mut grid[(y / SAMPLES) * N + x / SAMPLES];
            for (sum, value) in cell.iter_mut().zip(bgr) {
                *sum += f32::from(value);
            }
        }
    }
    for horizontal in [true, false, true, false] {
        let source = grid;
        for (i, cell) in grid.iter_mut().enumerate() {
            let (x, y) = (i % N, i / N);
            let mut sum = [0.; 3];
            for d in -3..=3 {
                let shift = |v: usize| v.saturating_add_signed(d).min(N - 1);
                let j = if horizontal {
                    y * N + shift(x)
                } else {
                    shift(y) * N + x
                };
                for (channel, value) in sum.iter_mut().zip(source[j]) {
                    *channel += value;
                }
            }
            *cell = sum.map(|v| v / 7.);
        }
    }
    let mut bgra = Vec::with_capacity(N * N * 4);
    for cell in grid {
        bgra.extend(cell.map(|v| (v * 0.6 / (SAMPLES * SAMPLES) as f32).round() as u8));
        bgra.push(255);
    }
    Picture {
        width: N as i32,
        height: N as i32,
        bgra: crate::engine::Pixels::Owned(bgra),
    }
}
