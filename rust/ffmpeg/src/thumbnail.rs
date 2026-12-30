use super::{Result, Source};
use ffmpeg_next::{
    self as av, Discard, Error, color, decoder, ffi, format::Pixel, frame::Video,
    software::scaling, threading,
};
use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

#[derive(Clone)]
pub struct Thumbnail {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

pub struct ThumbnailReader {
    source: Source,
    decoder: decoder::Video,
    bounds: (u32, u32),
    last: Option<(i64, Thumbnail)>,
}

impl ThumbnailReader {
    pub fn open(path: &Path, bounds: (u32, u32), cancelled: Arc<AtomicBool>) -> Result<Self> {
        if !(1..=4096).contains(&bounds.0) || !(1..=4096).contains(&bounds.1) {
            return Err(Error::InvalidData);
        }
        let source = Source::open(path, cancelled)?;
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
        let image = render(&frame, self.bounds)?;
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

fn render(frame: &Video, bounds: (u32, u32)) -> Result<Thumbnail> {
    use color::{Space, TransferCharacteristic::*};
    if frame.is_corrupt()
        || frame.is_interlaced()
        || frame.width() == 0
        || frame.height() == 0
        || matches!(
            frame.color_transfer_characteristic(),
            SMPTE2084 | ARIB_STD_B67
        )
        || frame
            .side_data(av::frame::side_data::Type::DisplayMatrix)
            .is_some()
    {
        return Err(Error::InvalidData);
    }
    let (width, height) = fit(frame.width(), frame.height(), frame.aspect_ratio(), bounds);
    let mut scaler = scaling::Context::get(
        frame.format(),
        frame.width(),
        frame.height(),
        Pixel::BGRA,
        width,
        height,
        scaling::Flags::BILINEAR,
    )?;
    let matrix = match frame.color_space() {
        Space::BT709 => ffi::SWS_CS_ITU709,
        Space::Unspecified if frame.height() > 576 => ffi::SWS_CS_ITU709,
        Space::BT470BG | Space::SMPTE170M | Space::Unspecified => ffi::SWS_CS_ITU601,
        _ => return Err(Error::InvalidData),
    };
    let full = i32::from(frame.color_range() == color::Range::JPEG);
    // SAFETY: 系数表由 swscale 静态持有，scaler 独占且有效。目标 BGRA 为全范围。
    let status = unsafe {
        let table = ffi::sws_getCoefficients(matrix);
        ffi::sws_setColorspaceDetails(
            scaler.as_mut_ptr(),
            table,
            full,
            table,
            1,
            0,
            1 << 16,
            1 << 16,
        )
    };
    if status < 0 {
        return Err(status.into());
    }
    let mut output = Video::empty();
    scaler.run(frame, &mut output)?;
    let row = width as usize * 4;
    let mut bgra = Vec::with_capacity(row * height as usize);
    for line in output.data(0).chunks_exact(output.stride(0)) {
        bgra.extend_from_slice(&line[..row]);
    }
    Ok(Thumbnail {
        width,
        height,
        bgra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
            let image = render(&frame, (208, 117)).unwrap();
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
            assert!(render(&frame, (208, 117)).is_err());
        }
    }
}
