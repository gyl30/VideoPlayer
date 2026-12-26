//! 与 C++ 画面留白效果采用相同的采样网格、模糊半径和亮度。
//! 此处输入是经过方向校正和色调映射的 BGRA 帧。
use crate::engine::Picture;

const N: usize = 32;
const SAMPLES: usize = 4;

pub fn background(pic: &Picture) -> Picture {
    let pixels = &*pic.bgra;
    let mut grid = [[0f32; 3]; N * N];
    let point = |i, size: i32| (2 * i + 1) * size as usize / (2 * N * SAMPLES);
    for y in 0..N * SAMPLES {
        let start = point(y, pic.height) * pic.width as usize;
        for x in 0..N * SAMPLES {
            let i = (start + point(x, pic.width)) * 4;
            let cell = &mut grid[(y / SAMPLES) * N + x / SAMPLES];
            for (sum, value) in cell.iter_mut().zip(&pixels[i..i + 3]) {
                *sum += f32::from(*value);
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
