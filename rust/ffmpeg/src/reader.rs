use super::{Result, Source};
use ffmpeg_next::{
    self as av, Error, Frame, Rescale, decoder, error::EAGAIN, media::Type, threading,
};
use std::sync::atomic::Ordering;

const NS: av::Rational = av::Rational(1, 1_000_000_000);

pub(crate) struct Reader {
    source: Source,
    decoder: decoder::Opened,
    key_required: bool,
    eof: bool,
}

impl Reader {
    pub(crate) fn new(source: Source, threads: usize) -> Result<Self> {
        let mut context = source.context()?;
        context.set_threading(threading::Config {
            kind: threading::Type::Frame,
            ..threading::Config::count(threads)
        });
        let mut decoder = context.decoder();
        decoder.set_packet_time_base(source.time_base);
        let codec = decoder::find(decoder.id()).ok_or(Error::DecoderNotFound)?;
        Ok(Self {
            source,
            decoder: decoder.open_as(codec)?,
            key_required: false,
            eof: false,
        })
    }

    pub(crate) fn seek(&mut self, ns: u64) -> Result<()> {
        self.source.seek((ns / 1000) as i64)?;
        self.decoder.flush();
        self.key_required = self.decoder.medium() == Type::Video;
        self.eof = false;
        Ok(())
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
                    let ticks = frame
                        .timestamp()
                        .and_then(|pts| pts.checked_sub(self.source.origin))
                        .ok_or(Error::InvalidData)?;
                    return Ok(Some(ticks.rescale(self.source.time_base, NS)));
                }
                Err(Error::Eof) => return Ok(None),
                Err(Error::Other { errno: EAGAIN }) if !self.eof => {
                    match self.source.packet(self.key_required) {
                        Ok(packet) => self.decoder.send_packet(&packet)?,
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
