use ffmpeg_next::{
    color::{Primaries, TransferCharacteristic as Transfer},
    frame,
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

#[derive(Clone, Copy)]
pub struct ToneMap {
    decode: &'static [f32],
    hlg: bool,
    wide: bool,
    peak: f32,
}

impl ToneMap {
    pub fn new(frame: &frame::Video) -> Option<Self> {
        let hlg = match frame.color_transfer_characteristic() {
            Transfer::SMPTE2084 => false,
            Transfer::ARIB_STD_B67 => true,
            _ => return None,
        };
        let nits = frame
            .side_data(frame::side_data::Type::ContentLightLevel)
            .and_then(|data| data.data().first_chunk().copied())
            .map(u32::from_ne_bytes)
            .filter(|n| *n > 0)
            .map_or(DEFAULT_PEAK, |n| n as f32);
        let wide = matches!(
            frame.color_primaries(),
            Primaries::BT2020 | Primaries::Unspecified
        );
        Some(Self {
            decode: if hlg { &HLG } else { &PQ },
            hlg,
            wide,
            peak: nits.clamp(WHITE, MAX_NITS) / WHITE,
        })
    }

    pub fn is_hlg(&self) -> bool {
        self.hlg
    }

    pub fn peak(&self) -> f32 {
        self.peak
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

#[test]
fn hdr_to_sdr_matches_reference_levels() {
    for (hlg, y, expected) in [
        (false, 64_u32, 0_u8),
        (false, 377, 89),
        (false, 466, 148),
        (false, 723, 255),
        (true, 721, 214),
        (true, 940, 255),
    ] {
        let map = ToneMap {
            decode: if hlg { &HLG } else { &PQ },
            hlg,
            wide: true,
            peak: DEFAULT_PEAK / WHITE,
        };
        assert!(map.bgra([((y - 64) * 65535 / 876) as u16; 3])[0].abs_diff(expected) <= 1);
    }
}
