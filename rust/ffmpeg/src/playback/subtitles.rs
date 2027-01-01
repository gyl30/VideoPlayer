//! 从选中的字幕流取出 ASS 事件和索引位图，跨线程只传递自有数据。
use super::{Result, Source};
use ffmpeg_next::{Error, Packet, Subtitle, ffi, media::Type, subtitle::Rect};
use std::{
    ffi::CStr,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub struct Bitmap {
    pub x: i32,
    pub y: i32,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[u8; 4]>,
}
pub struct Cue {
    pub header: Option<Vec<u8>>,
    pub start: i64,
    pub end: i64,
    pub text: Vec<Vec<u8>>,
    pub images: Vec<Bitmap>,
}
struct Decoded(Subtitle);
impl Drop for Decoded {
    fn drop(&mut self) {
        // SAFETY: avcodec_decode_subtitle2 返回的所有矩形在此唯一释放。
        unsafe { ffi::avsubtitle_free(self.0.as_mut_ptr()) }
    }
}

fn bitmap(rect: &ffmpeg_next::subtitle::Bitmap<'_>) -> Result<Bitmap> {
    // SAFETY: 仅在解码器持有的字幕有效期内访问 FFmpeg 的索引行和 ARGB 调色板。
    let r = unsafe { &*rect.as_ptr() };
    if r.w <= 0
        || r.h <= 0
        || r.linesize[0] < r.w
        || r.w as i64 * r.h as i64 > 4096 * 4320
        || r.data[0].is_null()
        || r.data[1].is_null()
        || !(1..=256).contains(&r.nb_colors)
    {
        return Err(Error::InvalidData);
    }
    let (width, height) = (r.w as usize, r.h as usize);
    let mut pixels = Vec::with_capacity(width * height);
    for y in 0..height {
        let row =
            unsafe { std::slice::from_raw_parts(r.data[0].add(y * r.linesize[0] as usize), width) };
        for &idx in row {
            if i32::from(idx) >= r.nb_colors {
                return Err(Error::InvalidData);
            }
            let color = unsafe { r.data[1].cast::<u32>().add(idx as usize).read_unaligned() };
            pixels.push(color.to_le_bytes());
        }
    }
    Ok(Bitmap {
        x: r.x,
        y: r.y,
        width,
        height,
        pixels,
    })
}

pub fn read(
    path: &Path,
    index: usize,
    stop: Arc<AtomicBool>,
    from_ms: i64,
    mut publish: impl FnMut(Cue) -> bool,
) -> Result<()> {
    let mut src = Source::open_track(path, stop.clone(), Type::Subtitle, index)?;
    if from_ms > 0 {
        src.seek(from_ms.saturating_mul(1000))?;
    }
    let mut ctx = src.context()?.decoder();
    // 内嵌 ASS 的样式表位于流的私有数据中，正文只携带样式名。
    let mut header = if matches!(
        ctx.id(),
        ffmpeg_next::codec::Id::ASS | ffmpeg_next::codec::Id::SSA
    ) {
        ctx.extradata()
            .filter(|bytes| bytes.len() <= 20 * 1024 * 1024)
            .map(<[u8]>::to_vec)
    } else {
        None
    };
    ctx.set_packet_time_base(src.time_base);
    // libavcodec 58 默认输出含起止时间的 Dialogue 行，libass 的块接口单独接收时间。
    let mut decoder = if ffmpeg_next::codec::version() >> 16 < 59 {
        let codec = ffmpeg_next::decoder::find(ctx.id()).ok_or(Error::DecoderNotFound)?;
        let mut options = ffmpeg_next::Dictionary::new();
        options.set("sub_text_format", "ass");
        ctx.open_as_with(codec, options)?.subtitle()?
    } else {
        ctx.subtitle()?
    };
    while !stop.load(Ordering::Relaxed) {
        let mut packet = Packet::empty();
        match packet.read(&mut src.input) {
            Ok(()) => {}
            Err(Error::Eof) => break,
            Err(e) => return Err(e),
        }
        if packet.stream() != src.index {
            continue;
        }
        let mut decoded = Decoded(Subtitle::new());
        if !decoder.decode(&packet, &mut decoded.0)? {
            continue;
        }
        let subtitle = &decoded.0;
        let time = ((packet.pts().unwrap_or(0).saturating_sub(src.origin)) as f64
            * f64::from(src.time_base)
            * 1000.)
            .round() as i64;
        let start = time.saturating_add(subtitle.start().into());
        let end = if subtitle.end() > subtitle.start() && subtitle.end() != u32::MAX {
            time.saturating_add(subtitle.end().into())
        } else if packet.duration() > 0 {
            start.saturating_add(
                (packet.duration() as f64 * f64::from(src.time_base) * 1000.).round() as i64,
            )
        } else {
            i64::MAX
        };
        let mut cue = Cue {
            header: None,
            start,
            end,
            text: Vec::new(),
            images: Vec::new(),
        };
        for rect in subtitle.rects() {
            match rect {
                Rect::Bitmap(r) => cue.images.push(bitmap(&r)?),
                Rect::Ass(r) => {
                    // SAFETY: SUBTITLE_ASS 提供以 NUL 结尾的正文，立即复制到自有缓冲。
                    let ptr = unsafe { (*r.as_ptr()).ass };
                    if !ptr.is_null() {
                        cue.text
                            .push(unsafe { CStr::from_ptr(ptr) }.to_bytes().to_vec());
                    }
                }
                _ => {}
            }
        }
        if !cue.text.is_empty() {
            cue.header = header.take();
        }
        if !publish(cue) {
            break;
        }
    }
    Ok(())
}
