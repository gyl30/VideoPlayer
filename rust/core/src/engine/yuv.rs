use super::{Picture, Pixels};
use player_ffmpeg::playback::{ToneMap, VideoFormat, YuvData};
use std::sync::OnceLock;
pub(crate) struct Yuv {
    pub(crate) frame: YuvData,
    format: VideoFormat,
    pub hdr: Option<ToneMap>,
    pub matrix: [[f32; 4]; 3],
    rgb: OnceLock<Pixels>,
}
pub struct YuvPlane<'a> {
    pub data: &'a [u8],
    pub stride: usize,
}
impl Yuv {
    pub(super) fn new(frame: YuvData, format: VideoFormat) -> Self {
        let hdr = if frame.native() {
            None
        } else {
            frame.planes().first().and_then(|p| p.hdr10())
        };
        let (kr, kb) = if hdr.is_some() {
            (0.2627, 0.0593)
        } else if format.bt709 {
            (0.2126, 0.0722)
        } else {
            (0.299, 0.114)
        };
        let kg = 1. - kr - kb;
        // 10 位平面按 R16 归一化，黑电平和色度中心分别为 64 和 512。
        let (y, uv, black, center) = if hdr.is_some() {
            (65535. / 876., 65535. / 896., 64. / 876., 512. / 65535.)
        } else if format.full_range {
            (1., 1., 0., 128. / 255.)
        } else {
            (255. / 219., 255. / 224., 16. / 219., 128. / 255.)
        };
        let row = |u: f64, v: f64| [y, u, v, -black - (u + v) * center].map(|n| n as f32);
        let r = 2. * (1. - kr) * uv;
        let b = 2. * (1. - kb) * uv;

        Self {
            frame,
            hdr,
            format,
            rgb: OnceLock::new(),
            matrix: [row(0., r), row(-kb * b / kg, -kr * r / kg), row(b, 0.)],
        }
    }
    pub fn size(&self) -> [usize; 2] {
        [self.format.width as usize, self.format.height as usize]
    }
    pub fn chroma_transform(&self) -> [f32; 4] {
        let [w, h] = self.size();
        let [x, y] = [w, h].map(|n| (2 * n.div_ceil(2)) as f32);
        [
            w as f32 / x,
            h as f32 / y,
            if self.format.centered { 0. } else { 0.5 / x },
            0.,
        ]
    }
    pub fn planes(&self) -> Vec<YuvPlane<'_>> {
        self.frame
            .planes()
            .iter()
            .map(|p| YuvPlane {
                data: p.as_ref(),
                stride: p.stride(),
            })
            .collect()
    }
    fn sampler(&self) -> impl Fn(usize, usize) -> [u8; 3] + '_ {
        let planes = self.planes();
        move |x, y| {
            if planes.is_empty() {
                return [0; 3];
            }
            if let Some(map) = self.hdr {
                let [luma, cb, cr] = [0, 1, 2].map(|i| {
                    let plane = &planes[i];
                    let div = if i == 0 { 1 } else { 2 };
                    let pos = y / div * plane.stride + x / div * 2;
                    u16::from_le_bytes([plane.data[pos], plane.data[pos + 1]]) as f32
                });
                let rgb = self
                    .matrix
                    .map(|[a, b, c, d]| (a * luma + b * cb + c * cr + d * 65535.).round() as u16);
                let [b, g, r, _] = map.bgra(rgb);
                return [b, g, r];
            }
            let luma = planes[0].data[y * planes[0].stride + x];
            let (x, y) = (x / 2, y / 2);
            let row = y * planes[1].stride;
            let (cb, cr) = if planes.len() == 2 {
                (planes[1].data[row + 2 * x], planes[1].data[row + 2 * x + 1])
            } else {
                (
                    planes[1].data[row + x],
                    planes[2].data[y * planes[2].stride + x],
                )
            };
            let [r, g, b] = self.matrix.map(|[a, b, c, d]| {
                (a * luma as f32 + b * cb as f32 + c * cr as f32 + d * 255.).round() as u8
            });
            [b, g, r]
        }
    }

    pub fn background(&self) -> Picture {
        let [w, h] = self.size();
        crate::ambient::sampled(w as i32, h as i32, self.sampler())
    }

    pub(super) fn bgra(&self) -> &[u8] {
        self.rgb.get_or_init(|| {
            if let Some(plane) = self.frame.planes().first()
                && let Ok(data) = plane.frame_bgra()
            {
                return Pixels::Owned(data);
            }
            let sample = self.sampler();
            let [width, height] = self.size();
            let mut pixels = Vec::with_capacity(width * height * 4);
            for y in 0..height {
                for x in 0..width {
                    let [b, g, r] = sample(x, y);
                    pixels.push([b, g, r, 255]);
                }
            }
            Pixels::Owned(pixels.into_flattened())
        })
    }
}
