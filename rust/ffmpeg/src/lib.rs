//! 本地媒体读取。文件、解复用器、解码器和缩放器都由读取线程持有。
pub mod playback;
mod reader;
mod thumbnail;
mod timeline;

pub use thumbnail::{Thumbnail, ThumbnailReader};
pub use timeline::frame_times;

use ffmpeg_next::{
    self as av, Dictionary, Packet, Rational, Rescale, codec, ffi,
    format::{self, context::StreamIo, stream::Disposition},
    media::Type,
};
use std::{
    fs::File,
    path::Path,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

type Result<T> = std::result::Result<T, Error>;

struct Source {
    input: format::context::Input,
    index: usize,
    time_base: Rational,
    origin: i64,
    cancelled: Arc<AtomicBool>,
}

impl Source {
    fn open(path: &Path, cancelled: Arc<AtomicBool>) -> Result<Self> {
        Self::open_track(path, cancelled, Type::Video, 0)
    }

    fn input(path: &Path, cancelled: &Arc<AtomicBool>) -> Result<format::context::Input> {
        static INIT: OnceLock<Result<()>> = OnceLock::new();
        (*INIT.get_or_init(av::init))?;
        if !path.is_file() || cancelled.load(Ordering::Relaxed) {
            return Err(Error::Exit);
        }

        // 用系统路径打开同一个文件，兼容非 UTF-8 路径和 Windows 宽字符路径。
        // 仅接受自包含容器，不允许解复用器再打开外部地址。
        let file = File::open(path).map_err(|_| Error::InvalidData)?;
        let io = StreamIo::from_read_seek(file)?;
        let mut options = Dictionary::new();
        options.set("protocol_whitelist", "none");
        options.set(
            "format_whitelist",
            "matroska,webm,mov,mp4,m4a,3gp,3g2,mj2,avi,flv,mpegts,mpeg,ogg,wav,flac,mp3,aac,ape,asf,rm,ac3,eac3,dts,opus,aiff,h264,hevc,m4v,amr,wv,tta,alac,mpegvideo,loas,mjpeg,vc1,srt,ass,webvtt",
        );
        let stop = cancelled.clone();
        format::input_from_stream_with_interrupt(io, None, Some(options), move || {
            stop.load(Ordering::Relaxed)
        })
    }
    fn open_track(
        path: &Path,
        cancelled: Arc<AtomicBool>,
        kind: Type,
        number: usize,
    ) -> Result<Self> {
        let input = Self::input(path, &cancelled)?;
        Self::select(input, cancelled, kind, number)
    }
    fn select(
        input: format::context::Input,
        cancelled: Arc<AtomicBool>,
        kind: Type,
        number: usize,
    ) -> Result<Self> {
        let mut streams = input.streams().filter(|s| {
            s.parameters().medium() == kind && !s.disposition().contains(Disposition::ATTACHED_PIC)
        });
        let stream = streams.nth(number).ok_or(Error::StreamNotFound)?;
        let index = stream.index();
        let time_base = stream.time_base();
        if time_base.0 <= 0 || time_base.1 <= 0 {
            return Err(Error::InvalidData);
        }
        // SAFETY: input 在读取时拥有有效的 AVFormatContext，start_time 单位为微秒。
        let start = unsafe { (*input.as_ptr()).start_time };
        let origin = if start == ffi::AV_NOPTS_VALUE {
            0
        } else {
            start.rescale(av::rescale::TIME_BASE, time_base)
        };
        Ok(Self {
            input,
            index,
            time_base,
            origin,
            cancelled,
        })
    }

    fn context(&self) -> Result<codec::Context> {
        let stream = self.input.stream(self.index).ok_or(Error::StreamNotFound)?;
        let mut context = codec::Context::from_parameters(stream.parameters())?;
        // SAFETY: 尚未打开解码器，独占 context。限制解码时含填充的最大像素数。
        unsafe { (*context.as_mut_ptr()).max_pixels = 4096 * 4320 };
        Ok(context)
    }

    fn seek(&mut self, micros: i64) -> Result<()> {
        let ticks = micros.rescale_with(av::rescale::TIME_BASE, self.time_base, av::Rounding::Down);
        let target = self
            .origin
            .checked_add(ticks)
            .filter(|_| ticks >= 0)
            .ok_or(Error::InvalidData)?;
        // SAFETY: index 来自此输入，时间戳使用所选流的时间基。
        // 各读取器按自身索引向前定位，避免其他流决定落点。
        let status = unsafe {
            ffi::av_seek_frame(
                self.input.as_mut_ptr(),
                self.index as i32,
                target,
                ffi::AVSEEK_FLAG_BACKWARD,
            )
        };
        if status < 0 {
            return Err(status.into());
        }
        Ok(())
    }

    fn packet(&mut self, key_only: bool) -> Result<Packet> {
        // 损坏的索引或过远的关键帧不应长时间占用读取线程。
        for _ in 0..2000 {
            if self.cancelled.load(Ordering::Relaxed) {
                return Err(Error::Exit);
            }
            let mut packet = Packet::empty();
            packet.read(&mut self.input)?;
            if packet.stream() == self.index && (!key_only || packet.is_key()) {
                if packet.is_corrupt() {
                    return Err(Error::InvalidData);
                }
                return Ok(packet);
            }
        }
        Err(Error::InvalidData)
    }
}
pub use ffmpeg_next::Error;
