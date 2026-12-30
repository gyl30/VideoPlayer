use super::{Reader, Result, Source, Timed};
use ffmpeg_next::{
    Error,
    chroma::Location,
    color::{Range, Space, TransferCharacteristic},
    ffi,
    format::Pixel,
    frame,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoFormat {
    pub width: u32,
    pub height: u32,
    pub bt709: bool,
    pub full_range: bool,
    pub centered: bool,
}

impl VideoFormat {
    fn read(frame: &frame::Video) -> Result<Self> {
        let (width, height) = (frame.width(), frame.height());
        let par = frame.aspect_ratio();
        if frame.format() != Pixel::YUV420P
            || frame.is_interlaced()
            || width == 0
            || height == 0
            || width > 8192
            || height > 8192
            || (par.0 > 0 && par.0 != par.1)
            || matches!(
                frame.color_transfer_characteristic(),
                TransferCharacteristic::SMPTE2084 | TransferCharacteristic::ARIB_STD_B67
            )
            || frame
                .side_data(frame::side_data::Type::DisplayMatrix)
                .is_some()
        {
            return Err(Error::InvalidData);
        }
        let bt709 = match frame.color_space() {
            Space::BT709 => true,
            Space::BT470BG | Space::SMPTE170M => false,
            Space::Unspecified => height > 576,
            _ => return Err(Error::InvalidData),
        };
        let centered = match frame.chroma_location() {
            Location::Left | Location::Unspecified => false,
            Location::Center => true,
            _ => return Err(Error::InvalidData),
        };
        Ok(Self {
            width,
            height,
            bt709,
            full_range: frame.color_range() == Range::JPEG,
            centered,
        })
    }
}

// 平面随解码帧引用一起跨线程交付。显示端释放最后一个引用后，FFmpeg 才能复用缓冲区。
pub struct Plane {
    frame: Arc<frame::Video>,
    index: usize,
}

impl Plane {
    pub fn dimensions(&self) -> [u32; 2] {
        [self.frame.width(), self.frame.height()]
    }
    pub fn stride(&self) -> usize {
        self.frame.stride(self.index)
    }
}

impl AsRef<[u8]> for Plane {
    fn as_ref(&self) -> &[u8] {
        self.frame.data(self.index)
    }
}

fn planes(mut frame: frame::Video) -> Result<[Plane; 3]> {
    if frame.planes() < 3 {
        return Err(Error::InvalidData);
    }
    for index in 0..3 {
        let stride = frame.stride(index);
        if stride < frame.plane_width(index) as usize || stride > i32::MAX as usize {
            return Err(Error::InvalidData);
        }
        let size = stride
            .checked_mul(frame.plane_height(index) as usize)
            .ok_or(Error::InvalidData)?;
        // SAFETY: 已确认是三平面 I420。检查每个含行填充的切片都落在持有的 AVBufferRef 内，
        // 再允许外部读取。负步长、裁剪后跨越缓冲尾部的画面交给原管道。
        unsafe {
            let buffer = ffi::av_frame_get_plane_buffer(frame.as_mut_ptr(), index as i32);
            if buffer.is_null() {
                return Err(Error::InvalidData);
            }
            let start = (*frame.as_ptr()).data[index] as usize;
            let offset = start
                .checked_sub((*buffer).data as usize)
                .ok_or(Error::InvalidData)?;
            if offset
                .checked_add(size)
                .is_none_or(|end| end > (*buffer).size as usize)
            {
                return Err(Error::InvalidData);
            }
        }
    }
    let frame = Arc::new(frame);
    Ok(std::array::from_fn(|index| Plane {
        frame: frame.clone(),
        index,
    }))
}

pub struct Video {
    reader: Reader,
    pub format: VideoFormat,
    pub fps: (i32, i32),
    pub codec: &'static str,
    pending: Option<(u64, frame::Video)>,
    target: u64,
}

impl Video {
    pub(super) fn open(source: Source) -> Result<Self> {
        let stream = source
            .input
            .stream(source.index)
            .ok_or(Error::StreamNotFound)?;
        let fps = stream.avg_frame_rate();
        if fps.0 <= 0 || fps.1 <= 0 || f64::from(fps) > 240. {
            return Err(Error::InvalidData);
        }
        let codec = stream.parameters().id().name();
        let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(6));
        let mut reader = Reader::new(source, threads)?;
        let mut first = frame::Video::empty();
        let pts = reader.receive(&mut first)?.ok_or(Error::InvalidData)?;
        let format = VideoFormat::read(&first)?;
        Ok(Self {
            reader,
            codec,
            format,
            fps: (fps.0, fps.1),
            pending: Some((pts.max(0) as u64, first)),
            target: 0,
        })
    }

    pub fn seek(&mut self, ns: u64) -> Result<()> {
        self.reader.seek(ns)?;
        self.pending = None;
        self.target = ns;
        Ok(())
    }

    fn decode(&mut self) -> Result<Option<(u64, frame::Video)>> {
        let mut frame = frame::Video::empty();
        let Some(pts) = self.reader.receive(&mut frame)? else {
            return Ok(None);
        };
        if VideoFormat::read(&frame)? != self.format {
            return Err(Error::InputChanged);
        }
        Ok(Some((pts.max(0) as u64, frame)))
    }

    pub fn read(&mut self) -> Result<Option<Timed<[Plane; 3]>>> {
        if self.pending.is_none() {
            self.pending = self.decode()?;
        }
        while let Some((pts, frame)) = self.pending.take() {
            // 以下一帧起点界定显示区间，保留变帧率和非整数毫秒的跳转精度。
            self.pending = self.decode()?;
            let duration = match &self.pending {
                Some((next, _)) if *next > pts => next - pts,
                Some(_) => return Err(Error::InvalidData),
                None => 1_000_000_000 * self.fps.1 as u64 / self.fps.0 as u64,
            };
            if pts + duration > self.target || self.pending.is_none() {
                return Ok(Some(Timed {
                    pts,
                    duration,
                    data: planes(frame)?,
                }));
            }
        }
        Ok(None)
    }
}
