//! 与 hdr_tone_map.cpp 相同的 SDR 输出曲线。输入是 GStreamer 已完成矩阵和范围转换的 RGB。
use gst_video::{
    VideoColorPrimaries, VideoColorimetry, VideoContentLightLevel, VideoMasteringDisplayInfo,
    VideoTransferFunction,
};
use std::sync::LazyLock;

const WHITE: f32 = 203.;
const DEFAULT_PEAK: f32 = 1000.;
const MAX_NITS: f32 = 10000.;
const LIMIT: f32 = 0.3;
const LEVELS: f32 = u16::MAX as f32;

fn table<T>(f: impl Fn(f32) -> T) -> Vec<T> {
    (0..=u16::MAX).map(|v| f(f32::from(v) / LEVELS)).collect()
}

// ST 2084 的 m1、m2、c1、c2、c3 均为标准规定的常数。
static PQ: LazyLock<Vec<f32>> = LazyLock::new(|| {
    table(|v| {
        let power = v.powf(32. / 2523.);
        let linear = (power - 3424. / 4096.).max(0.) / (2413. / 128. - 2392. / 128. * power);
        linear.powf(16384. / 2610.) * MAX_NITS / WHITE
    })
});
static HLG: LazyLock<Vec<f32>> = LazyLock::new(|| {
    table(|v| {
        if v <= 0.5 {
            v * v / 3.
        } else {
            (((v - 0.559_910_7) / 0.178_832_77).exp() + 0.284_668_92) / 12.
        }
    })
});
static GAMMA: LazyLock<Vec<u8>> =
    LazyLock::new(|| table(|v| (v.powf(1. / 2.2) * 255.).round() as u8));

pub struct ToneMap {
    decode: &'static [f32],
    hlg: bool,
    wide: bool,
    peak: f32,
}

impl ToneMap {
    pub fn new(caps: &gst::CapsRef, color: VideoColorimetry) -> Option<Self> {
        let (decode, hlg, nits) = match color.transfer() {
            VideoTransferFunction::Smpte2084 => {
                let peak = VideoContentLightLevel::from_caps(caps)
                    .ok()
                    .map(|v| f32::from(v.max_content_light_level()))
                    .filter(|v| *v > 0.)
                    .or_else(|| {
                        VideoMasteringDisplayInfo::from_caps(caps)
                            .ok()
                            .map(|v| v.max_display_mastering_luminance() as f32 / 10000.)
                            .filter(|v| *v > 0.)
                    })
                    .unwrap_or(DEFAULT_PEAK);
                (&*PQ, false, peak.clamp(WHITE, MAX_NITS))
            }
            VideoTransferFunction::AribStdB67 => (&*HLG, true, DEFAULT_PEAK),
            _ => return None,
        };
        let wide = matches!(
            color.primaries(),
            VideoColorPrimaries::Bt2020 | VideoColorPrimaries::Unknown
        );
        Some(Self {
            decode,
            hlg,
            wide,
            peak: nits / WHITE,
        })
    }

    fn scale(&self, level: f32) -> f32 {
        if level <= LIMIT || self.peak <= 1. {
            return 1.;
        }
        let j = LIMIT;
        let p = self.peak;
        let a = -j * j * (p - 1.) / (j * j - 2. * j + p);
        let b = (j * j - 2. * j * p + p) / (p - 1.);
        (b + j) * (b + j) / (b - a) * (level + a) / (level + b) / level
    }

    pub fn bgra(&self, rgb: [u16; 3]) -> [u8; 4] {
        let [mut r, mut g, mut b] = rgb.map(|v| self.decode[v as usize]);
        if self.hlg {
            let luma = (0.2627 * r + 0.6780 * g + 0.0593 * b).max(0.000001);
            let scale = luma.powf(0.2) * self.peak;
            r *= scale;
            g *= scale;
            b *= scale;
        }
        if self.wide {
            (r, g, b) = (
                1.6605 * r - 0.5876 * g - 0.0728 * b,
                -0.1246 * r + 1.1329 * g - 0.0083 * b,
                -0.0182 * r - 0.1006 * g + 1.1187 * b,
            );
        }
        let scale = self.scale(r.max(g).max(b));
        let encode = |v: f32| GAMMA[((v * scale).clamp(0., 1.) * LEVELS).round() as usize];
        [encode(b), encode(g), encode(r), 255]
    }
}
