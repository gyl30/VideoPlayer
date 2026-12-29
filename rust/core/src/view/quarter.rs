use super::{Canvas, Format, ImageSurface, Picture, frame};
use crate::engine::Pixels;
use std::sync::LazyLock;

pub(super) fn for_target(pic: &Picture, w: f64, h: f64, tw: f64, th: f64) -> Option<Picture> {
    let aligned = |source: i32, target: f64, viewport: f64| {
        source % 4 == 0 && f64::from(source / 4) == target && (viewport - target) % 2. == 0.
    };
    // 不同版本的 Cairo 可能使用不同的滤镜。只在本机输出一致时替换缩放。
    static SUPPORTED: LazyLock<bool> = LazyLock::new(|| matches_cairo(16, 16).unwrap_or(false));
    (aligned(pic.width, tw, w) && aligned(pic.height, th, h) && *SUPPORTED).then(|| scale(pic))
}

fn probe(w: i32, h: i32) -> Picture {
    Picture {
        width: w * 4,
        height: h * 4,
        bgra: Pixels::Owned(
            (0..w * h * 64)
                .map(|i| ((i * 37) ^ (i >> 5)) as u8)
                .collect(),
        ),
    }
}

fn matches_cairo(w: i32, h: i32) -> anyhow::Result<bool> {
    let pic = probe(w, h);
    let mut image = ImageSurface::create(Format::Rgb24, w, h)?;
    let (w, h) = (f64::from(w), f64::from(h));
    Canvas::new(&image)?.paint(&pic, w, h, w, h)?;
    let expected = frame(w as u32, h as u32, &image.data()?);
    let scaled = scale(&pic);
    Ok(expected.rgba == frame(w as u32, h as u32, &scaled.bgra).rgba)
}

fn scale(pic: &Picture) -> Picture {
    let stride = pic.width as usize * 4;
    let mut out = Vec::with_capacity(pic.bgra.len() / 64);
    for y in (0..pic.height as usize).step_by(4) {
        let row = |dy: usize| {
            let pos = (y + dy).min(pic.height as usize - 1) * stride;
            pic.bgra[pos..pos + stride].as_chunks::<16>().0
        };
        let (a, b, c, d, e) = (row(0), row(1), row(2), row(3), row(4));
        for x in 0..a.len() {
            let next = (x + 1).min(a.len() - 1);
            let channel = |i: usize| {
                let sum = |p: &[u8; 16]| {
                    i32::from(p[i])
                        + i32::from(p[i + 4])
                        + i32::from(p[i + 8])
                        + i32::from(p[i + 12])
                };
                let column = |col: usize, j: usize| {
                    i32::from(a[col][j])
                        + i32::from(b[col][j])
                        + i32::from(c[col][j])
                        + i32::from(d[col][j])
                };
                // 实测 Cairo 的四分之一缩放等价于 4×4 均值加上右、下邻边的修正。
                // 邻边与首列、首行之差各占 1/2048，Pad 在边界重复最后一个像素。
                let total = sum(&a[x]) + sum(&b[x]) + sum(&c[x]) + sum(&d[x]);
                let dx = column(next, if next == x { i + 12 } else { i }) - column(x, i);
                let dy = sum(&e[x]) - sum(&a[x]);
                ((total * 128 + dx + dy + 1024) >> 11) as u8
            };
            out.push([channel(0), channel(1), channel(2), 255]);
        }
    }
    Picture {
        width: pic.width / 4,
        height: pic.height / 4,
        bgra: Pixels::Owned(out.into_flattened()),
    }
}

#[test]
fn quarter_matches_cairo_edges() {
    if matches_cairo(16, 16).unwrap() {
        for (w, h) in [(1, 1), (3, 17), (25, 1), (32, 17), (135, 82)] {
            assert!(matches_cairo(w, h).unwrap());
        }
    }
}

#[test]
fn quarter_clamps_the_last_row_and_column() {
    let result = scale(&probe(2, 2));
    assert_eq!((result.width, result.height), (2, 2));
    assert_eq!(
        result.bgra.as_chunks::<4>().0,
        &[
            [128, 132, 120, 255],
            [128, 116, 119, 255],
            [128, 115, 135, 255],
            [127, 148, 136, 255]
        ]
    );
}
