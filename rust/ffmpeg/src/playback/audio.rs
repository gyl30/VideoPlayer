use super::{Reader, Result, Source, Timed};
use ffmpeg_next::{Error, format::Sample, frame};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioFormat {
    pub rate: u32,
    pub channels: u16,
}

pub struct Audio {
    reader: Reader,
    first: Option<(i64, frame::Audio)>,
    pub format: AudioFormat,
    pub codec: &'static str,
    target: u64,
}

impl Audio {
    pub(super) fn open(source: Source) -> Result<Self> {
        let codec = source
            .input
            .stream(source.index)
            .ok_or(Error::StreamNotFound)?
            .parameters()
            .id()
            .name();
        let mut reader = Reader::new(source, 1)?;
        let mut frame = frame::Audio::empty();
        let pts = reader.receive(&mut frame)?.ok_or(Error::InvalidData)?;
        let format = AudioFormat {
            rate: frame.rate(),
            channels: frame.channels(),
        };
        if !(1..=2).contains(&format.channels)
            || !(8000..=384000).contains(&format.rate)
            || !matches!(
                frame.format(),
                Sample::I16(_) | Sample::I32(_) | Sample::F32(_)
            )
        {
            return Err(Error::InvalidData);
        }
        Ok(Self {
            reader,
            first: Some((pts, frame)),
            format,
            codec,
            target: 0,
        })
    }

    pub fn seek(&mut self, ns: u64) -> Result<()> {
        // 为有重叠窗的音频编码保留预滚，输出按目标样点裁剪。
        self.reader.seek(ns.saturating_sub(200_000_000))?;
        self.first = None;
        self.target = ns;
        Ok(())
    }

    pub fn read(&mut self) -> Result<Option<Timed<Vec<u8>>>> {
        loop {
            let (pts, frame) = if let Some(first) = self.first.take() {
                first
            } else {
                let mut frame = frame::Audio::empty();
                let Some(pts) = self.reader.receive(&mut frame)? else {
                    return Ok(None);
                };
                (pts, frame)
            };
            if frame.rate() != self.format.rate
                || frame.channels() != self.format.channels
                || frame.samples() > 1_048_576
            {
                return Err(Error::InputChanged);
            }
            let rate = i128::from(frame.rate());
            let skip = ((i128::from(self.target) - i128::from(pts)).max(0) * rate + 999_999_999)
                / 1_000_000_000;
            if skip >= frame.samples() as i128 {
                continue;
            }
            let pts = (i128::from(pts) + skip * 1_000_000_000 / rate).max(0) as u64;
            let duration = (frame.samples() as i128 - skip) * 1_000_000_000 / rate;
            return Ok(Some(Timed {
                pts,
                duration: duration as u64,
                data: interleave(&frame, skip as usize)?,
            }));
        }
    }
}

fn interleave(frame: &frame::Audio, skip: usize) -> Result<Vec<u8>> {
    let channels = usize::from(frame.channels());
    let format = frame.format();
    let bytes = format.bytes();
    let planar = format.is_planar();
    let count = if planar { channels } else { 1 };
    if frame.planes() != count {
        return Err(Error::InvalidData);
    }
    let mut data = Vec::with_capacity((frame.samples() - skip) * channels * 4);
    let planes: Vec<_> = (0..count).map(|i| frame.data(i)).collect();
    for sample in skip..frame.samples() {
        for channel in 0..channels {
            let (plane, i) = if planar {
                (channel, sample)
            } else {
                (0, sample * channels + channel)
            };
            let raw = planes[plane]
                .get(i * bytes..(i + 1) * bytes)
                .ok_or(Error::InvalidData)?;
            let value = match format {
                Sample::F32(_) => f32::from_ne_bytes(raw.try_into().unwrap()),
                Sample::I16(_) => i16::from_ne_bytes(raw.try_into().unwrap()) as f32 / 32768.,
                Sample::I32(_) => i32::from_ne_bytes(raw.try_into().unwrap()) as f32 / 2147483648.,
                _ => return Err(Error::InvalidData),
            };
            data.extend_from_slice(&value.to_le_bytes());
        }
    }
    Ok(data)
}
