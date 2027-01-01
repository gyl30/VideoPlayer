use super::{Result, Source};
use ffmpeg_next::{
    self as av, Discard, Error, Frame, Rescale, decoder, error::EAGAIN, media::Type, threading,
};
use std::sync::atomic::Ordering;

const PREVIEW_TAIL_NS: u64 = 250_000_000;
const NS: av::Rational = av::Rational(1, 1_000_000_000);

pub(crate) struct Reader {
    source: Source,
    decoder: decoder::Opened,
    key_required: bool,
    eof: bool,
    preroll_before: Option<i64>,
}

impl Reader {
    pub(crate) fn new(source: Source, threads: usize) -> Result<Self> {
        Self::open(source, threads, false, 0)
    }
    pub(crate) fn open(
        source: Source,
        threads: usize,
        hardware: bool,
        extra_frames: i32,
    ) -> Result<Self> {
        let mut context = source.context()?;
        context.set_threading(threading::Config {
            kind: threading::Type::Frame,
            ..threading::Config::count(threads)
        });
        let mut decoder = context.decoder();
        decoder.set_packet_time_base(source.time_base);
        let codec = decoder::find(decoder.id()).ok_or(Error::DecoderNotFound)?;
        if hardware {
            configure_hardware(&mut decoder, codec, extra_frames);
        }
        Ok(Self {
            source,
            decoder: decoder.open_as(codec)?,
            key_required: false,
            eof: false,
            preroll_before: None,
        })
    }

    pub(crate) fn seek(&mut self, ns: u64) -> Result<()> {
        self.source.seek((ns / 1000) as i64)?;
        self.decoder.flush();
        self.end_preroll();
        self.key_required = self.decoder.medium() == Type::Video;
        self.eof = false;
        Ok(())
    }

    pub(crate) fn seek_preview(&mut self, ns: u64) -> Result<()> {
        self.seek(ns)?;
        if self.decoder.id() == av::codec::Id::H264 {
            self.preroll_before = ns
                .checked_sub(PREVIEW_TAIL_NS)
                .and_then(|n| n.try_into().ok());
        }
        Ok(())
    }

    pub(crate) fn end_preroll(&mut self) -> Option<i64> {
        let before = self.preroll_before.take()?;
        self.decoder.skip_frame(Discard::Default);
        Some(before)
    }

    fn select_references(&mut self, packet: &av::Packet, before: i64) {
        let skip = packet
            .pts()
            .and_then(|pts| pts.checked_sub(self.source.origin))
            .is_some_and(|pts| pts.rescale(self.source.time_base, NS) < before);
        self.decoder.skip_frame(if skip {
            Discard::NonReference
        } else {
            Discard::Default
        });
    }

    // 每次先收尽解码器输出。文件结束时必须送一次排空包，保留延迟的 B 帧。
    pub(crate) fn receive(&mut self, frame: &mut Frame) -> Result<Option<i64>> {
        for _ in 0..4096 {
            if self.source.cancelled.load(Ordering::Relaxed) {
                return Err(Error::Exit);
            }
            match self.decoder.receive_frame(frame) {
                Ok(()) => {
                    if frame.is_corrupt() {
                        return Err(Error::InvalidData);
                    }
                    // FFmpeg 可能在打开或跳转后自行改用软件解码。让会话重开多线程软解器。
                    // SAFETY: 解码器与刚收到的帧均在当前线程独占。
                    if unsafe {
                        (*self.decoder.as_ptr()).extra_hw_frames > 0
                            && (*frame.as_ptr()).hw_frames_ctx.is_null()
                    } {
                        return Err(Error::InputChanged);
                    }
                    let ticks = frame
                        .timestamp()
                        .and_then(|pts| pts.checked_sub(self.source.origin))
                        .ok_or(Error::InvalidData)?;
                    return Ok(Some(ticks.rescale(self.source.time_base, NS)));
                }
                Err(Error::Eof) => return Ok(None),
                Err(Error::Other { errno: EAGAIN }) if !self.eof => {
                    match self.source.packet(self.key_required) {
                        Ok(packet) => {
                            if let Some(before) = self.preroll_before {
                                self.select_references(&packet, before);
                            }
                            self.decoder.send_packet(&packet)?;
                        }
                        Err(Error::Eof) => {
                            self.decoder.send_eof()?;
                            self.eof = true;
                        }
                        Err(e) => return Err(e),
                    }
                    self.key_required = false;
                }
                Err(e) => return Err(e),
            }
        }
        Err(Error::InvalidData)
    }
}

fn configure_hardware(decoder: &mut decoder::Decoder, codec: av::Codec, extra_frames: i32) {
    use av::ffi::*;
    let devices: &[&std::ffi::CStr] = if cfg!(target_os = "macos") {
        &[c"videotoolbox"]
    } else if cfg!(windows) {
        &[c"d3d11va", c"cuda"]
    } else {
        &[c"cuda", c"vaapi"]
    };
    // SAFETY: 枚举静态配置。设备的初始引用移交给尚未打开的独占解码上下文。
    unsafe {
        for name in devices {
            let kind = av_hwdevice_find_type_by_name(name.as_ptr());
            for i in 0..64 {
                let cfg = avcodec_get_hw_config(codec.as_ptr(), i);
                if cfg.is_null() {
                    break;
                }
                if (*cfg).device_type == kind
                    && (*cfg).methods & AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as i32 != 0
                {
                    let mut device = std::ptr::null_mut();
                    if av_hwdevice_ctx_create(
                        &mut device,
                        kind,
                        std::ptr::null(),
                        std::ptr::null_mut(),
                        0,
                    ) >= 0
                    {
                        (*decoder.as_mut_ptr()).hw_device_ctx = device;
                        if kind == AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA && extra_frames > 0 {
                            // NVDEC 自行排队。避免帧线程再各自保留一组 4K 缓冲区。
                            (*decoder.as_mut_ptr()).thread_count = 1;
                            (*decoder.as_mut_ptr()).extra_hw_frames = extra_frames;
                        }
                        return;
                    }
                }
            }
        }
    }
}
