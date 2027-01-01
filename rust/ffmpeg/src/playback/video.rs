use super::{Reader, Result, Source, Timed, YuvData, texture};
use ffmpeg_next::{
    Error,
    chroma::Location,
    color::{Range, Space, TransferCharacteristic},
    ffi,
    format::Pixel,
    frame,
};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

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
        if width == 0
            || height == 0
            || width > 8192
            || height > 8192
            || width as u64 * height as u64 > 4096 * 4320
        {
            return Err(Error::InvalidData);
        }
        let bt709 = match frame.color_space() {
            Space::BT709 => true,
            Space::BT470BG | Space::SMPTE170M => false,
            _ => height > 576,
        };
        let centered = frame.chroma_location() == Location::Center;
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
    /// 软件合成或截图时，按原始尺寸转换此平面所属的整幅画面。
    pub fn frame_bgra(&self) -> Result<Vec<u8>> {
        scale(&self.frame, self.frame.width(), self.frame.height())
    }
    /// 直接上传的 10 位平面只使用有限范围、BT.2020 非恒定亮度矩阵。
    pub fn hdr10(&self) -> Option<super::ToneMap> {
        if self.frame.format() == Pixel::YUV420P10LE {
            super::ToneMap::new(&self.frame)
        } else {
            None
        }
    }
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

pub(super) fn planes(mut frame: frame::Video) -> Result<Vec<Plane>> {
    let count = if frame.format() == Pixel::NV12 { 2 } else { 3 };
    if frame.planes() < count {
        return Err(Error::InvalidData);
    }
    for index in 0..count {
        let stride = frame.stride(index);
        let pixel_bytes = if frame.format() == Pixel::YUV420P10LE || (count == 2 && index == 1) {
            2
        } else {
            1
        };
        if stride < frame.plane_width(index) as usize * pixel_bytes
            || !stride.is_multiple_of(pixel_bytes)
            || stride > i32::MAX as usize
        {
            return Err(Error::InvalidData);
        }
        let size = stride
            .checked_mul(frame.plane_height(index) as usize)
            .ok_or(Error::InvalidData)?;
        // SAFETY: 已确认是 YUV420P、YUV420P10LE 或 NV12。检查每个含行填充的切片都落在持有的 AVBufferRef 内，
        // 再允许外部读取。负步长、裁剪后跨越缓冲尾部的画面不直接上传。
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
    Ok((0..count)
        .map(|index| Plane {
            frame: frame.clone(),
            index,
        })
        .collect())
}

pub enum Image {
    Yuv(YuvData),
    Bgra(Vec<u8>),
}

fn image(frame: frame::Video, format: VideoFormat, hdr_texture: bool) -> Result<Image> {
    let hdr = super::ToneMap::new(&frame).is_some();
    let upload = match frame.format() {
        Pixel::YUV420P | Pixel::NV12 => !hdr,
        Pixel::YUV420P10LE => {
            hdr_texture
                && cfg!(target_endian = "little")
                && hdr
                && !format.full_range
                && frame.color_space() == Space::BT2020NCL
                && frame.color_primaries() == ffmpeg_next::color::Primaries::BT2020
        }
        _ => false,
    };
    if upload && !frame.is_interlaced() && frame.stride(0) <= i32::MAX as usize {
        return planes(frame).map(YuvData::host).map(Image::Yuv);
    }
    scale(&frame, format.width, format.height).map(Image::Bgra)
}

// 进度预览、HDR 色调映射、软件画布和截图遵循同一套矩阵和范围规则。
pub(crate) fn scale(frame: &frame::Video, w: u32, h: u32) -> Result<Vec<u8>> {
    use ffmpeg_next::software::scaling;
    let format = VideoFormat::read(frame)?;
    let map = super::hdr::ToneMap::new(frame);
    let dst = if map.is_some() {
        Pixel::RGBA64LE
    } else {
        Pixel::BGRA
    };
    let mut scaler = scaling::Context::get(
        frame.format(),
        format.width,
        format.height,
        dst,
        w,
        h,
        scaling::Flags::BILINEAR,
    )?;
    let matrix = match frame.color_space() {
        Space::BT2020NCL | Space::BT2020CL => ffi::SWS_CS_BT2020,
        _ if format.bt709 => ffi::SWS_CS_ITU709,
        _ => ffi::SWS_CS_ITU601,
    };
    // SAFETY: 系数表由 swscale 静态持有，上下文只在本线程使用。
    let status = unsafe {
        let table = ffi::sws_getCoefficients(matrix);
        ffi::sws_setColorspaceDetails(
            scaler.as_mut_ptr(),
            table,
            format.full_range.into(),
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
    let mut out = frame::Video::empty();
    scaler.run(frame, &mut out)?;
    let mut pixels = Vec::with_capacity(w as usize * h as usize * 4);
    for row in out.data(0).chunks_exact(out.stride(0)) {
        if let Some(map) = &map {
            for &[a, b, c, d, e, f, _, _] in row[..w as usize * 8].as_chunks::<8>().0 {
                pixels
                    .extend_from_slice(&map.bgra([[a, b], [c, d], [e, f]].map(u16::from_le_bytes)));
            }
        } else {
            pixels.extend_from_slice(&row[..w as usize * 4]);
        }
    }
    Ok(pixels)
}

pub struct Video {
    pub rotation: i32,
    pub pixel: String,
    pub hardware: bool,
    pub hdr: Option<&'static str>,
    reader: Reader,
    pub format: VideoFormat,
    pub fps: (i32, i32),
    pub codec: &'static str,
    direct: Arc<AtomicBool>,
    hdr_texture: bool,
    pending: Option<(u64, frame::Video)>,
    target: u64,
}

impl Video {
    pub(super) fn open(source: Source, hardware: bool, retained: usize) -> Result<Self> {
        Self::open_at(source, hardware, 0, 6, retained)
    }

    pub fn seek_preview(path: &Path, cancelled: Arc<AtomicBool>, target: u64) -> Result<Self> {
        Self::open_at(Source::open(path, cancelled)?, false, target, 3, 0)
    }

    fn open_at(
        source: Source,
        hardware: bool,
        target: u64,
        max_threads: usize,
        retained: usize,
    ) -> Result<Self> {
        let stream = source
            .input
            .stream(source.index)
            .ok_or(Error::StreamNotFound)?;
        let rotation = stream
            .side_data()
            .find(|d| d.kind() == ffmpeg_next::packet::side_data::Type::DisplayMatrix)
            .and_then(|d| rotation(d.data()))
            .unwrap_or_default();
        let mut fps = stream.avg_frame_rate();
        if fps.0 <= 0 || fps.1 <= 0 || f64::from(fps) > 240. {
            fps = ffmpeg_next::Rational(25, 1);
        }
        let codec = stream.parameters().id().name();
        let threads = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(max_threads);
        // read() 还保留下一帧来确定当前帧的显示时长。
        let extra = if cfg!(cuda_gl)
            && hardware
            && retained > 0
            && rotation == 0
            && std::env::var_os("VP_DISABLE_CUDA_GL").is_none()
        {
            i32::try_from(retained)
                .ok()
                .and_then(|n| n.checked_add(1))
                .ok_or(Error::InvalidData)?
        } else {
            0
        };
        let mut reader = Reader::open(source, threads, hardware, extra)?;
        if target != 0 {
            reader.seek_preview(target)?;
        }
        let mut first = frame::Video::empty();
        let pts = reader.receive(&mut first)?.ok_or(Error::InvalidData)?;
        let rotation = first
            .side_data(frame::side_data::Type::DisplayMatrix)
            .and_then(|d| self::rotation(d.data()))
            .unwrap_or(rotation);
        let hdr = match first.color_transfer_characteristic() {
            TransferCharacteristic::SMPTE2084 => Some("PQ"),
            TransferCharacteristic::ARIB_STD_B67 => Some("HLG"),
            _ => None,
        };
        let hardware = is_hardware(&first);
        let direct = extra > 0
            && rotation == 0
            && hdr.is_none()
            && !first.is_interlaced()
            && texture::supported(&first);
        if hardware && !direct {
            first = download(&first)?;
        }
        let format = VideoFormat::read(&first)?;
        Ok(Self {
            pixel: if direct {
                "nv12".into()
            } else {
                format!("{:?}", first.format()).to_lowercase()
            },
            rotation,
            hdr,
            hardware,
            reader,
            codec,
            format,
            fps: (fps.0, fps.1),
            direct: Arc::new(AtomicBool::new(direct)),
            hdr_texture: retained > 0 && rotation == 0,
            pending: Some((pts.max(0) as u64, first)),
            target,
        })
    }

    pub fn device_output(&self) -> bool {
        self.direct.load(Ordering::Relaxed)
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

    pub fn read(&mut self) -> Result<Option<Timed<Image>>> {
        if self.pending.is_none() {
            self.pending = self.decode()?;
        }
        while let Some((pts, mut frame)) = self.pending.take() {
            // 以下一帧起点界定显示区间，保留变帧率和非整数毫秒的跳转精度。
            self.pending = self.decode()?;
            let duration = match &self.pending {
                Some((next, _)) if *next > pts => next - pts,
                Some(_) => return Err(Error::InvalidData),
                None => 1_000_000_000 * self.fps.1 as u64 / self.fps.0 as u64,
            };
            if pts + duration > self.target || self.pending.is_none() {
                // 变帧率视频可能跨过整段预留区。缺少完整的帧间隔时从关键帧重新精确解码。
                if self
                    .reader
                    .end_preroll()
                    .is_some_and(|before| pts < before as u64)
                {
                    self.seek(self.target)?;
                    self.pending = self.decode()?;
                    continue;
                }
                let data = if self.device_output()
                    && texture::supported(&frame)
                    && !frame.is_interlaced()
                    && super::hdr::ToneMap::new(&frame).is_none()
                {
                    Image::Yuv(YuvData::device(frame, &self.direct))
                } else {
                    if is_hardware(&frame) {
                        frame = download(&frame)?;
                    }
                    image(frame, self.format, self.hdr_texture)?
                };
                return Ok(Some(Timed {
                    pts,
                    duration,
                    data,
                }));
            }
        }
        Ok(None)
    }
}

pub(crate) fn rotation(data: &[u8]) -> Option<i32> {
    let matrix: [i32; 9] = data
        .first_chunk::<36>()?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|v| i32::from_ne_bytes(*v))
        .collect::<Vec<_>>()
        .try_into()
        .ok()?;
    // SAFETY: 显示矩阵包含九个对齐的原生整数。
    let angle = unsafe { ffi::av_display_rotation_get(matrix.as_ptr()) };
    Some((-angle.round() as i32).rem_euclid(360))
}

fn is_hardware(frame: &frame::Video) -> bool {
    // SAFETY: 帧引用有效，仅读取硬件上下文指针。
    unsafe { !(*frame.as_ptr()).hw_frames_ctx.is_null() }
}

pub(super) fn download(frame: &frame::Video) -> Result<frame::Video> {
    // SAFETY: 源帧持有硬件上下文，目标帧独占。下载完成后才释放原帧。
    unsafe {
        let mut cpu = frame::Video::empty();
        let status = ffi::av_hwframe_transfer_data(cpu.as_mut_ptr(), frame.as_ptr(), 0);
        if status < 0 {
            return Err(status.into());
        }
        let status = ffi::av_frame_copy_props(cpu.as_mut_ptr(), frame.as_ptr());
        if status < 0 {
            return Err(status.into());
        }
        Ok(cpu)
    }
}

#[test]
#[cfg(target_endian = "little")]
fn hdr_texture_and_software_capture_agree() {
    use ffmpeg_next::color::Primaries;
    let sample = |textures, space, range| {
        let mut frame = frame::Video::new(Pixel::YUV420P10LE, 64, 32);
        frame.set_color_space(space);
        frame.set_color_primaries(Primaries::BT2020);
        frame.set_color_transfer_characteristic(TransferCharacteristic::SMPTE2084);
        frame.set_color_range(range);
        for (plane, value) in [466_u16, 512, 512].into_iter().enumerate() {
            for word in frame.data_mut(plane).as_chunks_mut::<2>().0 {
                word.copy_from_slice(&value.to_le_bytes());
            }
        }
        let format = VideoFormat::read(&frame).unwrap();
        image(frame, format, textures).unwrap()
    };
    let Image::Yuv(data) = sample(true, Space::BT2020NCL, Range::MPEG) else {
        panic!("未交付 HDR 纹理");
    };
    let planes = data.planes();
    assert_eq!(planes.len(), 3);
    assert!(!planes[0].hdr10().unwrap().is_hlg());
    let Image::Bgra(pixels) = sample(false, Space::BT2020NCL, Range::MPEG) else {
        panic!("软件画布未转换 HDR");
    };
    assert_eq!(planes[0].frame_bgra().unwrap(), pixels);
    assert!(pixels[0].abs_diff(148) <= 3);
    for (space, range) in [(Space::BT709, Range::MPEG), (Space::BT2020NCL, Range::JPEG)] {
        assert!(matches!(sample(true, space, range), Image::Bgra(_)));
    }
}
