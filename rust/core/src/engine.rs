mod audio;
mod capture;
mod decoder;
mod details;
mod ffmpeg;
#[cfg(feature = "gl-memory")]
pub(crate) mod gl;
mod overlay;
mod text;
mod timeline;
mod tracks;
pub(crate) mod yuv;
use crate::{hdr::ToneMap, library::Library};
use anyhow::{Context, Result, ensure};
use decoder::Decode;
use gst::{ClockTime, MessageView, prelude::*};
use gst_video::{VideoFormat, VideoOrientationMethod as Orientation, prelude::*};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
pub(crate) use tracks::TrackLabel;

// 解码帧可以保留原始平面。统一按 BGRA 读取时才转换颜色。
pub enum Pixels {
    Mapped(Box<yuv::Mapped>),
    Yuv(Arc<yuv::Yuv>),
    Owned(Vec<u8>),
}
impl std::ops::Deref for Pixels {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Self::Mapped(frame) => frame.plane_data(0).expect("映射时已检查 BGRA 平面"),
            Self::Owned(data) => data,
            Self::Yuv(data) => data.bgra(),
        }
    }
}

pub struct Picture {
    pub width: i32,
    pub height: i32,
    pub bgra: Pixels,
}
impl Picture {
    fn from_sample(
        sample: &gst::Sample,
    ) -> Option<(Self, gst::Fraction, gst_video::VideoTransferFunction)> {
        let caps = sample.caps()?;
        let info = gst_video::VideoInfo::from_caps(caps).ok()?;
        let width = info.width() as usize;
        let height = info.height() as usize;
        if width == 0 || height == 0 || width.checked_mul(height)? > 4096 * 4320 {
            return None;
        }
        let color = info.colorimetry();
        let hdr = ToneMap::new(caps, color);
        let picture = |bgra| {
            (
                Self {
                    width: width as i32,
                    height: height as i32,
                    bgra,
                },
                info.fps(),
                color.transfer(),
            )
        };
        #[cfg(feature = "gl-memory")]
        if hdr.is_none()
            && !info
                .chroma_site()
                .contains(gst_video::VideoChromaSite::ALT_LINE)
            && let Some(native) = gl::Native::from_sample(sample, &info)
            && let Some(matrix) = yuv::matrix(color)
        {
            return Some(picture(Pixels::Yuv(Arc::new(yuv::Yuv::native(
                native, matrix,
            )))));
        }
        let frame =
            gst_video::VideoFrame::from_buffer_readable(sample.buffer_owned()?, &info).ok()?;
        if matches!(info.format(), VideoFormat::I420 | VideoFormat::Nv12)
            && hdr.is_none()
            && yuv::Yuv::uploadable(&frame)
            && let Some(matrix) = yuv::matrix(color)
        {
            let yuv = yuv::Yuv::new(frame, matrix);
            return Some(picture(Pixels::Yuv(Arc::new(yuv))));
        }
        let frame = match info.format() {
            VideoFormat::I420
            | VideoFormat::Nv12
            | VideoFormat::I42010le
            | VideoFormat::I42012le => yuv::convert(&frame, VideoFormat::Rgba64Le)?,
            _ => frame,
        };
        let stride = usize::try_from(frame.plane_stride()[0]).ok()?;
        let pixel_size = match frame.format() {
            VideoFormat::Rgba64Le => 8,
            VideoFormat::Bgra => 4,
            _ => return None,
        };
        let row_size = width.checked_mul(pixel_size)?;
        if stride < row_size {
            return None;
        }
        let data = frame.plane_data(0).ok()?;
        let bgra = if pixel_size == 4
            && hdr.is_none()
            && stride == row_size
            && data.len() == row_size * height
        {
            Pixels::Mapped(Box::new(frame))
        } else {
            let mut bgra = Vec::with_capacity(width * height * 4);
            for y in 0..height {
                let row = data.get(y.checked_mul(stride)?..)?.get(..row_size)?;
                if pixel_size == 8 {
                    for &[r0, r1, g0, g1, b0, b1, _, _] in row.as_chunks::<8>().0 {
                        let pixel = match &hdr {
                            Some(map) => {
                                map.bgra([[r0, r1], [g0, g1], [b0, b1]].map(u16::from_le_bytes))
                            }
                            None => [b1, g1, r1, 255],
                        };
                        bgra.extend_from_slice(&pixel);
                    }
                } else if let Some(map) = &hdr {
                    for &[b, g, r, _] in row.as_chunks::<4>().0 {
                        bgra.extend_from_slice(&map.bgra([r, g, b].map(|v| u16::from(v) * 257)));
                    }
                } else {
                    bgra.extend_from_slice(row);
                }
            }
            Pixels::Owned(bgra)
        };
        Some(picture(bgra))
    }
    // GStreamer 1.20 的 videoflip 会把 10 位 YUV 降为 8 位。色调映射后再处理方向。
    fn orient(&mut self, orientation: Orientation) {
        use Orientation::*;
        let (w, h) = (self.width as usize, self.height as usize);
        let transpose = matches!(orientation, _90r | _90l | UlLr | UrLl);
        if !transpose && !matches!(orientation, Horiz | Vert | _180) {
            return;
        }
        let src = self.bgra.as_chunks::<4>().0;
        let mut out = vec![0; self.bgra.len()];
        let dst = out.as_chunks_mut::<4>().0;
        for (i, pixel) in src.iter().enumerate() {
            let (x, y) = (i % w, i / w);
            let x = if matches!(orientation, Horiz | _180 | _90l | UrLl) {
                w - 1 - x
            } else {
                x
            };
            let y = if matches!(orientation, Vert | _180 | _90r | UrLl) {
                h - 1 - y
            } else {
                y
            };
            dst[if transpose { x * h + y } else { y * w + x }] = *pixel;
        }
        if transpose {
            std::mem::swap(&mut self.width, &mut self.height);
        }
        self.bgra = Pixels::Owned(out);
    }
}

#[derive(Default)]
pub struct Options {
    pub ffmpeg: bool,
    #[cfg(feature = "gl-memory")]
    pub gl: Option<gl::GlShare>,
    pub audio_only: bool,
    pub yuv: bool,
    pub sub_delay: i32,
    pub audio_delay: i32,
}

pub enum Event {
    Ready,
    Seeked,
    End,
    Error { message: String, hardware: bool },
}
#[derive(Clone, Copy)]
struct Tracks {
    audio: i32,
    text: i32,
}

pub struct Session {
    route: ffmpeg::Route,
    pipeline: gst::Element,
    bus: gst::Bus,
    sink: gst_app::AppSink,
    gain: Option<audio::Gain>,
    pub path: PathBuf,
    pub sub: Option<crate::subtitle::ExternalSubtitle>,
    pub paused: bool,
    pub ready: bool,
    pub duration: f64,
    pub position: f64,
    pub picture: Option<std::sync::Arc<Picture>>,
    pub chapters: Vec<(f64, String)>,
    pub details: details::Details,
    fps: f64,
    pub shown_start: Option<f64>,
    timeline: timeline::Timeline,
    step_speed: f64,
    seek_target: Option<(f64, Instant)>,
    audio_only: bool,
    display_caps: gst::Caps,
    decode: Decode,
    pending_tracks: Option<Tracks>,
    text_layout: Option<text::TextLayout>,
    placement: Arc<overlay::Placement>,
    original: Option<capture::Original>,
}

fn append_chapters(entries: Vec<gst::TocEntry>, out: &mut Vec<(f64, String)>) {
    for e in entries {
        if e.entry_type() == gst::TocEntryType::Chapter
            && let Some((start, _)) = e.start_stop_times()
        {
            let title = e
                .tags()
                .and_then(|t| {
                    t.get::<gst::tags::Title>()
                        .map(|v| v.get().split_whitespace().collect::<Vec<_>>().join(" "))
                })
                .unwrap_or_default();
            out.push((start.max(0) as f64 / 1e9, title));
        }
        append_chapters(e.sub_entries(), out);
    }
}

fn uri(path: &Path) -> Result<String> {
    ensure!(path.is_file(), "文件不存在或无法访问");
    Ok(url::Url::from_file_path(path)
        .map_err(|_| anyhow::anyhow!("路径无效"))?
        .into())
}

fn set_flag(pipeline: &gst::Element, name: &str, on: bool) {
    let value = pipeline.property_value("flags");
    let Some(class) = gst::glib::FlagsClass::with_type(value.type_()) else {
        return;
    };
    let updated = if on {
        class.set_by_nick(value, name)
    } else {
        class.unset_by_nick(value, name)
    };
    if let Ok(v) = updated {
        pipeline.set_property_from_value("flags", &v)
    }
}

fn video_caps(display: bool, yuv: bool) -> gst::Caps {
    let caps = gst::Caps::builder("video/x-raw");
    if display {
        let formats = if yuv {
            // 只声明 8 位 I420 会让 videoconvert 优先降位，保留高位深供色调映射。
            gst::List::new([
                "BGRA",
                "RGBA64_LE",
                "I420",
                "NV12",
                "I420_10LE",
                "I420_12LE",
            ])
        } else {
            gst::List::new(["BGRA", "RGBA64_LE"])
        };
        caps.field("format", formats)
            .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
            .build()
    } else {
        caps.build()
    }
}

fn set_video_output(
    sink: &gst_app::AppSink,
    display: bool,
    display_caps: &gst::Caps,
) -> Result<()> {
    let caps = if display {
        display_caps.clone()
    } else {
        video_caps(false, false)
    };
    apply_video_caps(sink, &caps).context("无法恢复视频格式，已保留仅音频模式")
}

fn apply_video_caps(sink: &gst_app::AppSink, caps: &gst::Caps) -> Result<()> {
    let previous = sink.caps();
    sink.set_caps(Some(caps));
    if !sink.send_event(gst::event::Reconfigure::new())
        && let Some(current) = sink.static_pad("sink").and_then(|pad| pad.current_caps())
        && !current.can_intersect(caps)
    {
        sink.set_caps(previous.as_ref());
        anyhow::bail!("视频管线拒绝切换到 {caps}，已保留原格式");
    }
    Ok(())
}

impl Session {
    pub fn open(
        path: PathBuf,
        sub: Option<crate::subtitle::ExternalSubtitle>,
        lib: &Library,
        opts: &Options,
        paused: bool,
        preview: bool,
    ) -> Result<Self> {
        let mode = if preview {
            Decode::Preview
        } else if lib.hardware {
            Decode::PreferHardware
        } else if opts.ffmpeg && sub.is_none() {
            Decode::Ffmpeg
        } else {
            Decode::Software
        };
        Self::start(path, sub, lib, opts, paused, mode)
    }

    fn start(
        path: PathBuf,
        sub: Option<crate::subtitle::ExternalSubtitle>,
        lib: &Library,
        opts: &Options,
        paused: bool,
        decode: Decode,
    ) -> Result<Self> {
        let reader = decode.is_reader();
        gst::init()?;
        let pipeline = gst::ElementFactory::make("playbin")
            .property("uri", uri(&path)?)
            .build()
            .context("缺少 GStreamer playback 插件")?;
        let yuv = opts.yuv && !reader;
        let mut display_caps = video_caps(decode != Decode::Timeline, yuv);
        if decode == Decode::Preview {
            // 方向标签在取帧后才应用，两轴都为旋转后的缩略图留出二倍采样空间。
            let edge = gst::IntRange::new(1, 2 * crate::view::PREVIEW_WIDTH as i32);
            display_caps.make_mut().set("width", edge);
            display_caps.make_mut().set("height", edge);
        }
        #[cfg(feature = "gl-memory")]
        let display_caps = if decode == Decode::PreferHardware
            && yuv
            && let Some(share) = &opts.gl
        {
            share.configure(&pipeline);
            gl::nv12_caps()
        } else {
            display_caps
        };
        let caps = if opts.audio_only {
            video_caps(false, false)
        } else {
            display_caps.clone()
        };
        let sink = gst_app::AppSink::builder()
            .caps(&caps)
            .max_buffers(1)
            .drop(true)
            .wait_on_eos(false)
            .sync(true)
            .build();
        pipeline.set_property("video-sink", &sink);
        set_flag(&pipeline, "video", true);
        set_flag(&pipeline, "audio", !reader);
        set_flag(&pipeline, "deinterlace", lib.deinterlace);
        decoder::configure(&pipeline, decode);
        let placement = Arc::new(overlay::Placement::default());
        if !reader {
            capture::preserve_originals(&pipeline);
            placement.attach(&pipeline);
        }
        if let Some(s) = &sub {
            pipeline.set_property("suburi", uri(s.path())?)
        }
        let gain = if reader {
            None
        } else {
            audio::Gain::attach(&pipeline)
        };
        let bus = pipeline.bus().context("缺少消息总线")?;
        let route = if decode == Decode::Ffmpeg {
            ffmpeg::Route::probe(&path)
        } else {
            ffmpeg::Route::System
        };
        let mut s = Self {
            route,
            pipeline,
            bus,
            sink,
            gain,
            sub,
            paused,
            ready: false,
            duration: 0.,
            position: 0.,
            picture: None,
            chapters: vec![],
            details: details::Details {
                bytes: path.metadata().map_or(0, |m| m.len()),
                ..Default::default()
            },
            path,
            fps: 25.,
            shown_start: None,
            timeline: timeline::Timeline::default(),
            step_speed: 1.,
            seek_target: None,
            audio_only: opts.audio_only,
            display_caps,
            decode,
            pending_tracks: None,
            text_layout: None,
            placement,
            original: None,
        };
        s.apply(lib, opts);
        s.pause(paused)?;
        Ok(s)
    }

    pub fn change_subtitle(
        &mut self,
        track: Option<crate::subtitle::ExternalSubtitle>,
        lib: &Library,
        opts: &Options,
    ) -> Result<()> {
        let suburi = track.as_ref().map(|s| uri(s.path())).transpose()?;
        let media = uri(&self.path)?;
        self.route = ffmpeg::Route::System;
        // playbin 在下次装载媒体时读取 suburi。先清空旧管道消息，再恢复同一会话。
        self.pipeline.set_state(gst::State::Null)?;
        self.pipeline.set_property("uri", media);
        self.pipeline.set_property("suburi", suburi);
        self.sub = track;
        self.ready = false;
        self.pending_tracks = None;
        self.text_layout = None;
        self.shown_start = None;
        self.seek_target = None;
        self.timeline.cancel();
        self.apply(lib, opts);
        self.pause(self.paused)
    }

    pub fn retry_software(&mut self, lib: &Library, opts: &Options) -> Result<bool> {
        if self.decode != Decode::PreferHardware && !self.using_ffmpeg() {
            return Ok(false);
        }
        let tracks = self.ready.then(|| self.requested_tracks());
        self.route.cancel();
        self.pipeline.set_state(gst::State::Null)?;
        *self = Self::start(
            self.path.clone(),
            self.sub.take(),
            lib,
            opts,
            self.paused,
            Decode::Software,
        )?;
        self.pending_tracks = tracks;
        Ok(true)
    }

    pub fn apply(&self, lib: &Library, opts: &Options) {
        if let Some(gain) = &self.gain {
            gain.set(lib.volume);
        } else if !self.decode.is_reader() {
            self.pipeline
                .set_property("volume", f64::from(audio::gain(lib.volume)));
        }
        // GStreamer 的正偏移推后画面，播放器的正延迟推后声音。
        self.pipeline
            .set_property("av-offset", -i64::from(opts.audio_delay) * 1_000_000);
        self.placement.set_delay(opts.sub_delay);
        self.pipeline
            .set_property("text-offset", i64::from(opts.sub_delay) * 1_000_000);
        set_flag(
            &self.pipeline,
            "text",
            !self.decode.is_reader() && !lib.hide_subs,
        );
        set_flag(&self.pipeline, "deinterlace", lib.deinterlace);
    }
    pub fn pause(&mut self, paused: bool) -> Result<()> {
        if !paused {
            self.timeline.cancel();
        }
        if self.route.opening() {
            self.paused = paused;
            return Ok(());
        }
        self.pipeline.set_state(if paused {
            gst::State::Paused
        } else {
            gst::State::Playing
        })?;
        self.paused = paused;
        Ok(())
    }
    pub fn bounded_target(&self, target: f64) -> f64 {
        if self.duration > 0. && target > self.duration {
            (self.duration - 1.).max(0.)
        } else {
            target.clamp(0., i32::MAX as f64)
        }
    }
    pub fn request_seek(&mut self, target: f64, speed: f64) -> Result<()> {
        self.seek(target, speed)?;
        self.seek_target = Some((self.position, Instant::now()));
        Ok(())
    }
    pub fn awaiting_seek_frame(&self) -> bool {
        self.paused
            && self.picture.is_some()
            && self.shown_start.is_none()
            && self
                .seek_target
                .is_some_and(|(_, sent)| sent.elapsed() < Duration::from_millis(500))
    }
    pub fn seek(&mut self, target: f64, speed: f64) -> Result<()> {
        self.timeline.cancel();
        let t = self.bounded_target(target);
        // 容器时长以微秒提供，拖动后的分数可能恰落在半微秒处。
        // 定位事件和两条读取器统一使用同一个舍入后的时间。
        let ns = if self.using_ffmpeg() {
            ClockTime::from_useconds((t * 1e6).round() as u64)
        } else {
            ClockTime::from_nseconds((t * 1e9) as u64)
        };
        let event = gst::event::Seek::new(
            speed,
            gst::SeekFlags::FLUSH | gst::SeekFlags::ACCURATE,
            gst::SeekType::Set,
            ns,
            gst::SeekType::None,
            ClockTime::NONE,
        );
        if self.using_ffmpeg() {
            ffmpeg::seek(&self.pipeline, event)?;
        } else {
            ensure!(self.pipeline.send_event(event), "无法跳转到指定位置");
        }
        self.shown_start = None;
        self.position = t;
        Ok(())
    }
    pub fn step(&mut self, forward: bool, speed: f64, deferred: bool) -> Result<()> {
        self.pause(true)?;
        let Some(cursor) = self.shown_start else {
            return Ok(());
        };
        if deferred || self.timeline.pending() {
            return Ok(());
        }
        if !forward {
            if cursor <= 0. {
                return Ok(());
            }
            if let Some(t) = self.timeline.previous(cursor) {
                return self.request_seek(t, speed);
            }
            // 若无法读出相邻帧，和 C++ 一样跳到当前画面起点之前。
            let fallback = cursor - 0.002;
            self.step_speed = speed;
            self.timeline.request(&self.path, cursor, fallback);
            return Ok(());
        }
        self.timeline.cancel();
        self.shown_start = None;
        if !self.pipeline.send_event(gst::event::Step::new(
            gst::format::Buffers::from_u64(1),
            1.,
            true,
            false,
        )) {
            self.seek(self.position + 1. / self.fps, speed)?;
        }
        Ok(())
    }
    pub fn chapter_at(&self, position: f64) -> Option<usize> {
        self.chapters
            .partition_point(|(t, _)| *t <= position + 0.05)
            .checked_sub(1)
    }
    pub fn selected(&self, kind: &str) -> i32 {
        self.pipeline.property::<i32>(&format!("current-{kind}"))
    }
    fn requested_tracks(&self) -> Tracks {
        self.pending_tracks.unwrap_or_else(|| Tracks {
            audio: self.selected("audio"),
            text: self.selected("text"),
        })
    }
    // 同一轮输入可能还会暂停和跳转。先完成这些命令，再切轨，避免同时刷新选择器。
    pub fn request_track(&mut self, kind: &str, index: i32) {
        let mut tracks = self.requested_tracks();
        match kind {
            "audio" => tracks.audio = index,
            "text" => tracks.text = index,
            _ => return,
        }
        self.pending_tracks = Some(tracks);
    }
    fn select(&self, kind: &str, index: i32) {
        self.pipeline
            .set_property(&format!("current-{kind}"), index)
    }
    fn apply_tracks(&mut self) {
        if let Some(tracks) = self.pending_tracks.take() {
            for (kind, index) in [("audio", tracks.audio), ("text", tracks.text)] {
                if index >= 0
                    && self.selected(kind) != index
                    && index < self.pipeline.property::<i32>(&format!("n-{kind}"))
                {
                    self.select(kind, index);
                    if kind == "audio" {
                        self.audio_details(index);
                    }
                }
            }
        }
    }
    pub fn select_defaults(&mut self, lib: &Library) {
        if self.pending_tracks.is_some() {
            self.apply_tracks();
            return;
        }
        for (kind, lang, name) in [
            ("audio", &lib.audio_language, &lib.audio_name),
            ("text", &lib.sub_language, &lib.sub_name),
        ] {
            if let Some(index) = self.preferred_track(kind, lang, name) {
                self.request_track(kind, index);
            }
        }
        self.apply_tracks();
    }
    pub fn using_ffmpeg(&self) -> bool {
        self.route.playing()
    }
    pub fn poll(&mut self) -> Option<Event> {
        if let Err(e) = self.prepare_input() {
            return Some(Event::Error {
                message: e.to_string(),
                hardware: false,
            });
        }
        if let Some(t) = self.timeline.poll()
            && let Err(e) = self.request_seek(t, self.step_speed)
        {
            return Some(Event::Error {
                message: e.to_string(),
                hardware: false,
            });
        }
        let mut seeked = false;
        while let Some(m) = self.bus.pop() {
            match m.view() {
                MessageView::Error(e) => {
                    return Some(Event::Error {
                        message: e.error().to_string(),
                        hardware: decoder::hardware_error(&m),
                    });
                }
                MessageView::Eos(..) if !self.paused => return Some(Event::End),
                MessageView::Toc(t) => {
                    self.chapters.clear();
                    append_chapters(t.toc().0.entries(), &mut self.chapters);
                    self.chapters.retain(|(t, _)| {
                        *t < i32::MAX as f64 && (self.duration == 0. || *t < self.duration)
                    });
                    self.chapters.sort_by(|a, b| a.0.total_cmp(&b.0));
                    for (i, (_, title)) in self.chapters.iter_mut().enumerate() {
                        if title.is_empty() {
                            *title = format!("章节 {}", i + 1);
                        }
                    }
                }
                MessageView::Tag(t) => self.details.tags(&t.tags()),
                MessageView::AsyncDone(..) if self.ready && self.seek_target.is_some() => {
                    self.update_position();
                    if self
                        .seek_target
                        .is_some_and(|(t, _)| (self.position - t).abs() <= 0.5)
                    {
                        self.seek_target = None;
                        seeked = true;
                    }
                }
                MessageView::AsyncDone(..) if !self.ready => {
                    if !self.using_ffmpeg() {
                        self.decoder_details();
                    } else if std::env::var_os("VP_VIDEO_TRACE").is_some() {
                        eprintln!("FFmpeg playback {}", self.details.video);
                    }
                    self.audio_details(self.selected("audio"));
                    self.ready = true;
                    self.update_position();
                    return Some(Event::Ready);
                }
                _ => {}
            }
        }
        if self.ready {
            self.apply_tracks();
            self.update_position()
        }
        seeked.then_some(Event::Seeked)
    }
    fn update_position(&mut self) {
        if let Some(p) = self.pipeline.query_position::<ClockTime>() {
            self.position = p.nseconds() as f64 / 1e9
        }
        if self.duration == 0.
            && let Some(d) = self.pipeline.query_duration::<ClockTime>()
        {
            let duration = d.nseconds() as f64 / 1e9;
            if duration > 0. && duration <= i32::MAX as f64 {
                self.duration = duration;
                self.chapters.retain(|(t, _)| *t < duration);
            }
        }
    }
    fn picture_from(&mut self, sample: &gst::Sample) -> Option<Picture> {
        let (mut picture, fps, transfer) = Picture::from_sample(sample)?;
        self.details.dimensions = Some((picture.width, picture.height));
        self.details.hdr = match transfer {
            gst_video::VideoTransferFunction::Smpte2084 => Some("HDR10"),
            gst_video::VideoTransferFunction::AribStdB67 => Some("HLG"),
            _ => None,
        };
        if fps.numer() > 0 {
            self.fps = fps.numer() as f64 / fps.denom() as f64;
            self.details.fps = Some(self.fps);
        }
        let mut orientation = None;
        if let Some(pad) = self.sink.static_pad("sink") {
            let mut index = 0;
            while let Some(tags) = pad.sticky_event::<gst::event::Tag>(index) {
                if let Some(method) = Orientation::from_tag(tags.tag()) {
                    orientation = Some(method);
                    picture.orient(method);
                    break;
                }
                index += 1;
            }
        }
        if !self.decode.is_reader() {
            self.details.sideways = matches!(
                orientation,
                Some(Orientation::_90r | Orientation::_90l | Orientation::UlLr | Orientation::UrLl)
            );
            self.original = capture::Original::from_sample(sample, orientation);
        }
        Some(picture)
    }

    pub fn has_video(&self) -> bool {
        self.picture.is_some() || self.ready && self.pipeline.property::<i32>("n-video") > 0
    }

    pub fn set_audio_only(&mut self, enabled: bool, speed: f64) -> Result<()> {
        set_video_output(&self.sink, !enabled, &self.display_caps)?;
        if enabled {
            self.picture = None;
            self.original = None;
        } else if self.paused
            && self.has_video()
            && let Err(error) = self.seek(self.position, speed)
        {
            set_video_output(&self.sink, false, &self.display_caps)?;
            return Err(error);
        }
        self.audio_only = enabled;
        Ok(())
    }

    pub fn update_picture(&mut self) -> bool {
        if self.audio_only {
            return false;
        }
        let sample = if self.paused {
            self.sink.try_pull_preroll(ClockTime::ZERO)
        } else {
            self.sink.try_pull_sample(ClockTime::ZERO)
        };
        if let Some(sample) = sample
            && let Some(pic) = self.picture_from(&sample)
        {
            self.details.stats.presented += 1;
            self.shown_start = timeline::stream_time(&sample);
            self.picture = Some(std::sync::Arc::new(pic));
            return true;
        }
        false
    }
    pub fn thumbnail(&mut self, target: f64) -> Option<Picture> {
        let timeout = ClockTime::from_mseconds(Duration::from_secs(2).as_millis() as u64);
        self.pipeline.state(timeout).0.ok()?;
        self.pipeline
            .seek_simple(
                gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT | gst::SeekFlags::SNAP_BEFORE,
                ClockTime::from_nseconds((target * 1e9) as u64),
            )
            .ok()?;
        let sample = self.sink.try_pull_preroll(timeout)?;
        self.picture_from(&sample)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.route.cancel();
        let _ = self.pipeline.set_state(gst::State::Null);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_video_format_keeps_the_audio_stream_usable() {
        gst::init().unwrap();
        let sink = gst_app::AppSink::builder()
            .caps(&video_caps(false, false))
            .build();
        let pad = sink.static_pad("sink").unwrap();
        pad.set_active(true).unwrap();
        for (format, supported) in [("NV12", false), ("BGRA", true)] {
            let caps = gst::Caps::builder("video/x-raw")
                .field("format", format)
                .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
                .build();
            pad.store_sticky_event(&gst::event::Caps::new(&caps))
                .unwrap();
            assert_eq!(
                set_video_output(&sink, true, &video_caps(true, false)).is_ok(),
                supported
            );
            assert!(sink.caps().unwrap().can_intersect(&caps));
        }
        pad.set_active(false).unwrap();
    }

    #[test]
    fn hdr_to_sdr_matches_reference_levels() {
        gst::init().unwrap();
        // 与 tests/render_tests.cpp 的 10 位有限范围灰阶相同。先把 YUV 转为全范围 RGB。
        for (color, y, expected) in [
            ("1:1:14:7", 64_u32, 0_u8),
            ("1:1:14:7", 377, 89),
            ("1:1:14:7", 466, 148),
            ("1:1:14:7", 723, 255),
            ("1:1:15:7", 721, 214),
            ("1:1:15:7", 940, 255),
        ] {
            let caps = gst::Caps::builder("video/x-raw")
                .field("format", "RGBA64_LE")
                .field("width", 1_i32)
                .field("height", 1_i32)
                .field("colorimetry", color)
                .build();
            let v = ((y - 64) * 65535 / 876) as u16;
            let buffer = gst::Buffer::from_mut_slice(
                [v, v, v, u16::MAX]
                    .map(u16::to_le_bytes)
                    .as_flattened()
                    .to_vec(),
            );
            let sample = gst::Sample::builder().caps(&caps).buffer(&buffer).build();
            let (pic, ..) = Picture::from_sample(&sample).unwrap();
            assert!(
                pic.bgra[..3].iter().all(|&v| v.abs_diff(expected) <= 1),
                "{color} Y={y} {:?}",
                &*pic.bgra
            );
            assert_eq!(pic.bgra[3], 255);
        }
    }

    #[test]
    fn mapped_pixels_survive_sample_drop_and_orientation_roundtrips() {
        use Orientation::*;
        gst::init().unwrap();
        for width in 1..=9 {
            for height in 1..=7 {
                let caps = gst::Caps::builder("video/x-raw")
                    .field("format", "BGRA")
                    .field("width", width)
                    .field("height", height)
                    .build();
                let bytes: Vec<_> = (0..width * height).flat_map(i32::to_le_bytes).collect();
                let buffer = gst::Buffer::from_mut_slice(bytes.clone());
                let sample = gst::Sample::builder().caps(&caps).buffer(&buffer).build();
                let (mut pic, ..) = Picture::from_sample(&sample).unwrap();
                assert!(matches!(pic.bgra, Pixels::Mapped(_)));
                drop((sample, buffer));
                assert_eq!(&*pic.bgra, bytes);
                for method in [Identity, Horiz, Vert, _180, _90r, _90l, UlLr, UrLl] {
                    pic.orient(method);
                    pic.orient(match method {
                        _90r => _90l,
                        _90l => _90r,
                        other => other,
                    });
                    assert_eq!((pic.width, pic.height), (width, height));
                    assert_eq!(&*pic.bgra, bytes, "{width}×{height} {method:?}");
                }
            }
        }
    }

    #[test]
    fn display_orientation_preserves_pixels() {
        let mut picture = Picture {
            width: 3,
            height: 2,
            bgra: Pixels::Owned((0..6).flat_map(|x| [x, 0, 0, 255]).collect()),
        };
        let original = picture.bgra.to_vec();
        picture.orient(Orientation::_90r);
        assert_eq!((picture.width, picture.height), (2, 3));
        assert_eq!(
            picture.bgra.iter().step_by(4).copied().collect::<Vec<_>>(),
            [3, 0, 4, 1, 5, 2]
        );
        picture.orient(Orientation::_90l);
        assert_eq!(&*picture.bgra, original);
    }
}

#[cfg(test)]
#[test]
#[ignore = "需要 VP_BENCH_VIDEO 和 VP_BENCH_FRAMES，详见 docs/rust-player.md"]
fn decode_and_render() -> Result<()> {
    use std::{
        env,
        hash::{DefaultHasher, Hasher},
        time::Instant,
    };
    let dir = tempfile::tempdir()?;
    let mut player = crate::Player::create("benchmark", dir.path().into(), vec![]);
    let expected = env::var("VP_BENCH_FRAMES")?.parse::<usize>()?;
    if let Ok(size) = env::var("VP_BENCH_SIZE") {
        let (w, h) = size.split_once('x').context("尺寸应为 宽x高")?;
        let size = (w.parse()?, h.parse()?);
        player.resize(size.0, size.1);
        ensure!(player.size == size, "输出尺寸超出播放器范围");
    }
    let verify = env::var_os("VP_BENCH_VERIFY").is_some();
    let audio_only = env::var_os("VP_BENCH_AUDIO_ONLY").is_some();
    ensure!(!audio_only || !verify, "仅音频模式没有可校验的输出画面");
    player.opts.audio_only = audio_only;
    player.lib.hardware = env::var_os("VP_BENCH_HARDWARE").is_some();
    let mut hash = DefaultHasher::new();
    let mut frames = 0;
    let start = Instant::now();
    let mut session = Session::open(
        env::var("VP_BENCH_VIDEO")?.into(),
        None,
        &player.lib,
        &player.opts,
        true,
        false,
    )?;
    // 离线测吞吐量，保留每一帧，禁止靠丢帧提高成绩。
    session.sink.set_sync(false);
    session.sink.set_drop(false);
    session.sink.set_wait_on_eos(true);
    session.pause(false)?;
    player.session = Some(session);
    loop {
        ensure!(start.elapsed() < Duration::from_secs(60), "解码超时");
        let session = player.session.as_mut().unwrap();
        if audio_only {
            if session
                .sink
                .try_pull_sample(ClockTime::from_mseconds(100))
                .is_some()
            {
                frames += 1;
                continue;
            }
        } else if session.update_picture() {
            let frame = crate::view::draw(&mut player)?;
            if verify {
                hash.write(&frame.rgba);
            }
            std::hint::black_box(frame);
            frames += 1;
            continue;
        }
        if session.sink.is_eos() {
            break;
        }
        std::thread::sleep(Duration::from_micros(100));
    }
    ensure!(
        frames == expected && frames > 0,
        "得到 {frames} 帧，期望 {expected} 帧"
    );
    let elapsed = start.elapsed().as_millis();
    let session = player.session.as_ref().unwrap();
    let factory = decoder::active(&session.pipeline).and_then(|element| element.factory());
    let hardware = factory
        .as_ref()
        .is_some_and(|f| f.has_type(gst::ElementFactoryType::HARDWARE));
    let decoder = factory.map_or_else(|| "none".into(), |f| f.name());
    ensure!(
        hardware == player.lib.hardware,
        "实际解码器 {decoder} 与指定模式不符"
    );
    let caps = session
        .sink
        .static_pad("sink")
        .and_then(|pad| pad.current_caps())
        .context("缺少输出格式")?;
    let format = gst_video::VideoInfo::from_caps(&caps)?.format();
    println!("decoder={decoder} format={format:?} audio_only={audio_only}");
    println!(
        "frames={frames} ms={elapsed} verify={verify} hash={:x}",
        hash.finish()
    );
    Ok(())
}
