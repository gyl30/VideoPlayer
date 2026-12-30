use super::playback::video::{rotation, scale};
use super::{Result, Source};
use ffmpeg_next::{self as av, Discard, Error, decoder, frame::Video, threading};
use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

#[derive(Clone)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub rotation: i32,
}

pub struct ThumbnailReader {
    source: Source,
    decoder: decoder::Video,
    rotation: i32,
    bounds: (u32, u32),
    last: Option<(i64, Thumbnail)>,
}

impl ThumbnailReader {
    pub fn open(path: &Path, bounds: (u32, u32), cancelled: Arc<AtomicBool>) -> Result<Self> {
        if !(1..=4096).contains(&bounds.0) || !(1..=4096).contains(&bounds.1) {
            return Err(Error::InvalidData);
        }
        let source = Source::open(path, cancelled)?;
        let rotation = source
            .input
            .stream(source.index)
            .ok_or(Error::StreamNotFound)?
            .side_data()
            .find(|d| d.kind() == av::packet::side_data::Type::DisplayMatrix)
            .and_then(|d| rotation(d.data()))
            .unwrap_or_default();
        let mut context = source.context()?;
        // 只解一个关键帧，按切片并行，避免帧级并行引入的缓存和等待。
        context.set_threading(threading::Config {
            kind: threading::Type::Slice,
            ..threading::Config::count(4)
        });
        let mut decoder = context.decoder();
        decoder.skip_loop_filter(Discard::All);
        Ok(Self {
            source,
            rotation,
            decoder: decoder.video()?,
            bounds,
            last: None,
        })
    }

    pub fn read(&mut self, second: u64) -> Result<Thumbnail> {
        let micros = i64::try_from(second)
            .ok()
            .and_then(|t| t.checked_mul(1_000_000))
            .ok_or(Error::InvalidData)?;
        self.source.seek(micros)?;
        let packet = self.source.packet(true)?;
        let pts = packet.pts();
        if let Some((last, image)) = &self.last
            && Some(*last) == pts
        {
            return Ok(image.clone());
        }
        self.decoder.flush();
        self.decoder.send_packet(&packet)?;
        self.decoder.send_eof()?;
        let mut frame = Video::empty();
        self.decoder.receive_frame(&mut frame)?;
        let image = render(&frame, self.bounds, self.rotation)?;
        self.last = pts.map(|t| (t, image.clone()));
        Ok(image)
    }
}

fn fit(w: u32, h: u32, aspect: av::Rational, bounds: (u32, u32)) -> (u32, u32) {
    let par = if aspect.0 > 0 && aspect.1 > 0 {
        f64::from(aspect)
    } else {
        1.
    };
    let (w, h) = (w as f64 * par, h as f64);
    let scale = (bounds.0 as f64 / w).min(bounds.1 as f64 / h);
    (
        ((w * scale).round() as u32).max(1),
        ((h * scale).round() as u32).max(1),
    )
}

fn render(frame: &Video, mut bounds: (u32, u32), orientation: i32) -> Result<Thumbnail> {
    if frame.is_corrupt() || frame.width() == 0 || frame.height() == 0 {
        return Err(Error::InvalidData);
    }
    let rotation = frame
        .side_data(av::frame::side_data::Type::DisplayMatrix)
        .and_then(|d| rotation(d.data()))
        .unwrap_or(orientation);
    if matches!(rotation, 90 | 270) {
        bounds = (bounds.1, bounds.0);
    }
    let (width, height) = fit(frame.width(), frame.height(), frame.aspect_ratio(), bounds);
    Ok(Thumbnail {
        width,
        height,
        bgra: scale(frame, width, height)?,
        rotation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ffmpeg_next::{color, format::Pixel};

    #[test]
    fn fit_uses_display_aspect_and_never_rounds_down_to_zero() {
        let bounds = (208, 117);
        assert_eq!(fit(720, 576, (64, 45).into(), bounds), bounds);
        assert_eq!(fit(360, 640, (0, 0).into(), bounds), (66, 117));
        for w in [1, 3, 127, 4095] {
            for h in [1, 7, 240, 2160] {
                for aspect in [(8, 9), (0, 1), (1, i32::MAX), (i32::MAX, 1)] {
                    let (x, y) = fit(w, h, aspect.into(), bounds);
                    assert!((1..=208).contains(&x) && (1..=117).contains(&y));
                    assert!(x == 208 || y == 117);
                }
            }
        }
    }

    #[test]
    fn color_range_and_padded_rows_are_handled_before_publishing() {
        let mut frame = Video::new(Pixel::YUV420P, 90, 160);
        frame.data_mut(0).fill(16);
        frame.data_mut(1).fill(128);
        frame.data_mut(2).fill(128);
        frame.set_color_space(color::Space::BT709);
        for (range, level) in [(color::Range::MPEG, 0), (color::Range::JPEG, 16)] {
            frame.set_color_range(range);
            let image = render(&frame, (208, 117), 0).unwrap();
            assert_eq!((image.width, image.height), (66, 117));
            assert_eq!(image.bgra.len(), 66 * 117 * 4);
            assert!(
                image
                    .bgra
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p[3] == 255 && p[..3].iter().all(|v| v.abs_diff(level) <= 2))
            );
        }
        for transfer in [
            color::TransferCharacteristic::SMPTE2084,
            color::TransferCharacteristic::ARIB_STD_B67,
        ] {
            frame.set_color_transfer_characteristic(transfer);
            let frame = render(&frame, (208, 117), 90).unwrap();
            assert_eq!((frame.width, frame.height), (117, 208));
            assert_eq!(frame.rotation, 90);
            assert_eq!(frame.bgra.len(), 117 * 208 * 4);
        }
    }
}
