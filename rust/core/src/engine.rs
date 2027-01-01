mod audio;
mod capture;
mod details;
mod text;
mod timeline;
mod tracks;
mod worker;
pub(crate) mod yuv;

use crate::{library::Library, subtitle::ExternalSubtitle};
use anyhow::{Result, ensure};
use player_ffmpeg::playback::{Media, Playback};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
pub(crate) use tracks::TrackLabel;

pub enum Pixels {
    Yuv(Arc<yuv::Yuv>),
    Owned(Vec<u8>),
}
impl std::ops::Deref for Pixels {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Self::Owned(p) => p,
            Self::Yuv(y) => y.bgra(),
        }
    }
}
pub struct Picture {
    pub width: i32,
    pub height: i32,
    pub bgra: Pixels,
}
impl Picture {
    pub(crate) fn rotate(&mut self, angle: i32) {
        if !matches!(angle, 90 | 180 | 270) {
            return;
        }
        let (w, h) = (self.width as usize, self.height as usize);
        let mut out = vec![0; self.bgra.len()];
        for (i, px) in self.bgra.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % w, i / w);
            let dst = match angle {
                90 => x * h + h - 1 - y,
                180 => w * h - i - 1,
                _ => (w - 1 - x) * h + y,
            };
            out[dst * 4..][..4].copy_from_slice(px);
        }
        if angle != 180 {
            std::mem::swap(&mut self.width, &mut self.height);
        }
        self.bgra = Pixels::Owned(out);
    }
}

pub(crate) type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub struct Options {
    pub audio_only: bool,
    pub yuv: bool,
    pub wake: Option<Wake>,
    pub sub_delay: i32,
    pub audio_delay: i32,
}
pub enum Event {
    Ready,
    Seeked,
    End,
    Error { message: String, hardware: bool },
}

pub struct Session {
    pub path: PathBuf,
    pub sub: Option<ExternalSubtitle>,
    pub paused: bool,
    pub ready: bool,
    pub duration: f64,
    pub position: f64,
    pub picture: Option<Arc<Picture>>,
    pub chapters: Vec<(f64, String)>,
    pub details: details::Details,
    pub shown_start: Option<f64>,
    original: Option<Arc<Picture>>,
    media: Media,
    opening: Option<mpsc::Receiver<Result<Playback, player_ffmpeg::Error>>>,
    first_frame_wake: Option<Wake>,
    _cancel: worker::Cancel,
    _probe: worker::Thread,
    video: Option<worker::VideoQueue>,
    audio: audio::Output,
    text: text::Subtitles,
    audio_index: i32,
    text_index: i32,
    audio_only: bool,
    hardware: bool,
    restore_tracks: Option<(i32, i32)>,
    timeline: timeline::Timeline,
    speed: f64,
    anchor: Option<(Instant, f64)>,
    next_pts: f64,
    seek_started: Option<Instant>,
    seeked: bool,
    changed: bool,
    last_update: Instant,
}

fn nanos(seconds: f64) -> u64 {
    (seconds * 1e9).round() as u64
}

impl Session {
    pub fn open(
        path: PathBuf,
        sub: Option<ExternalSubtitle>,
        lib: &Library,
        opts: &Options,
        paused: bool,
    ) -> Result<Self> {
        Self::start(path, sub, lib, opts, paused, lib.hardware)
    }
    fn start(
        path: PathBuf,
        sub: Option<ExternalSubtitle>,
        lib: &Library,
        opts: &Options,
        paused: bool,
        hardware: bool,
    ) -> Result<Self> {
        ensure!(path.is_file(), "文件不存在或无法访问");
        let cancel = worker::Cancel::default();
        let stop = cancel.0.clone();
        let file = path.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let retained = if opts.yuv { worker::RETAINED_FRAMES } else { 0 };
        let wake = opts.wake.clone();
        let probe = worker::Thread::spawn(move || {
            let playback = Playback::open_with_textures(&file, stop, hardware, retained);
            if tx.send(playback).is_ok()
                && let Some(wake) = wake
            {
                wake();
            }
        });
        let mut s = Self {
            details: details::Details {
                bytes: path.metadata().map_or(0, |m| m.len()),
                ..Default::default()
            },
            path,
            sub,
            ready: false,
            paused,
            hardware,
            duration: 0.,
            position: 0.,
            picture: None,
            chapters: Vec::new(),
            shown_start: None,
            original: None,
            media: Media::default(),
            opening: Some(rx),
            first_frame_wake: opts.wake.clone(),
            _cancel: cancel,
            _probe: probe,
            video: None,
            audio: audio::Output::default(),
            text: text::Subtitles::default(),
            audio_index: -1,
            text_index: -1,
            audio_only: opts.audio_only,
            restore_tracks: None,
            timeline: timeline::Timeline::default(),
            speed: lib.rate(),
            anchor: None,
            next_pts: 0.,
            seek_started: None,
            seeked: false,
            changed: false,
            last_update: Instant::now(),
        };
        s.apply(lib, opts);
        Ok(s)
    }
    fn install(&mut self, playback: Playback) {
        self.media = playback.media;
        self.duration = self.media.duration as f64 / 1e9;
        self.details.container = std::mem::take(&mut self.media.container);
        self.chapters = std::mem::take(&mut self.media.chapters);
        self.chapters
            .retain(|(t, _)| self.duration <= 0. || *t < self.duration);
        for (i, (_, title)) in self.chapters.iter_mut().enumerate() {
            if title.is_empty() {
                *title = format!("章节 {}", i + 1);
            }
        }
        self.hardware = playback.video.as_ref().is_some_and(|v| v.hardware);
        if let Some(v) = playback.video {
            let d = &mut self.details;
            d.hdr = v.hdr;
            d.fps = Some(v.fps.0 as f64 / v.fps.1 as f64);
            d.sideways = matches!(v.rotation, 90 | 270);
            d.dimensions = Some((v.format.width as i32, v.format.height as i32));
            d.video = v.codec.to_uppercase();
            d.decoder = if v.hardware {
                "FFmpeg 硬件解码"
            } else {
                "FFmpeg 软件解码"
            }
            .into();
            d.color = format!(
                "{} · {} · {}",
                if v.hdr.is_some() {
                    "BT.2020"
                } else if v.format.bt709 {
                    "BT.709"
                } else {
                    "BT.601"
                },
                if v.format.full_range {
                    "全范围"
                } else {
                    "有限范围"
                },
                v.pixel
            );
            if std::env::var_os("VP_VIDEO_TRACE").is_some() {
                eprintln!(
                    "FFmpeg playback {} {}",
                    d.video,
                    if v.hardware { "hardware" } else { "software" }
                );
            }
            self.video = Some(worker::VideoQueue::new(
                v,
                &self.path,
                self.first_frame_wake.take(),
            ));
        }
    }
    pub fn change_subtitle(&mut self, sub: Option<ExternalSubtitle>, lib: &Library) {
        self.sub = sub;
        self.text_index = -1;
        self.text = text::Subtitles::default();
        self.select_defaults(lib);
        self.changed = true;
        self.picture.clone_from(&self.original);
    }
    pub fn retry_software(&mut self, lib: &Library, opts: &Options) -> Result<bool> {
        if !self.hardware {
            return Ok(false);
        }
        let tracks = self.ready.then_some((self.audio_index, self.text_index));
        *self = Self::start(
            self.path.clone(),
            self.sub.take(),
            lib,
            opts,
            self.paused,
            false,
        )?;
        self.restore_tracks = tracks;
        Ok(true)
    }
    pub fn apply(&mut self, lib: &Library, opts: &Options) {
        self.audio.volume = lib.volume;
        if self.audio.delay != opts.audio_delay {
            self.audio.delay = opts.audio_delay;
            self.reset_audio();
        }
    }
    fn reset_audio(&mut self) {
        self.audio
            .reset(&self.path, self.audio_index, self.position, self.speed);
    }
    fn start_clock(&mut self) {
        if self.paused || self.anchor.is_some() {
            return;
        }
        let now = Instant::now();
        if !self.audio.waiting_for_first_block(now) {
            self.anchor = Some((now, self.position));
        }
    }
    pub fn pause(&mut self, paused: bool) -> Result<()> {
        if !paused {
            self.timeline.cancel();
        }
        if self.paused != paused {
            self.paused = paused;
            if paused {
                self.anchor = None;
            } else if self.shown_start.is_some() {
                self.start_clock();
            }
            self.audio.pause(paused);
        }
        Ok(())
    }
    pub fn bounded_target(&self, target: f64) -> f64 {
        if self.duration > 0. && target > self.duration {
            (self.duration - 1.).max(0.)
        } else {
            target.clamp(0., i32::MAX as f64)
        }
    }
    pub fn scrub(&mut self, fraction: Option<f64>, now: Instant) {
        let target = fraction
            .filter(|_| self.paused && !self.audio_only)
            .map(|f| nanos(self.bounded_target(f * self.duration)));
        if let Some(video) = &mut self.video {
            video.scrub(target, nanos(self.position), now);
        }
    }
    pub fn request_seek(&mut self, target: f64, speed: f64) -> Result<()> {
        self.seek(target, speed)?;
        self.seek_started = Some(Instant::now());
        Ok(())
    }
    fn device_picture(&self) -> Option<&Arc<Picture>> {
        self.original
            .as_ref()
            .filter(|pic| matches!(&pic.bgra, Pixels::Yuv(y) if y.frame.native()))
    }

    pub fn until_frame(&self) -> Option<Duration> {
        let (start, base) = self.anchor?;
        self.shown_start?;
        self.device_picture()?;
        let remaining = (self.next_pts - base) / self.speed - start.elapsed().as_secs_f64();
        // Slint 以整毫秒唤醒。向上取整避免抢在帧边界之前空转，长帧仍需处理音频和输入。
        Some(Duration::from_millis(
            (remaining * 1000.).ceil().clamp(2., 33.) as u64,
        ))
    }

    pub fn awaiting_seek_frame(&self) -> bool {
        self.paused
            && self.picture.is_some()
            && self
                .seek_started
                .is_some_and(|sent| sent.elapsed() < Duration::from_millis(500))
            && (self.shown_start.is_none()
                || self
                    .video
                    .as_ref()
                    .is_some_and(worker::VideoQueue::showing_preview))
    }
    pub fn seek(&mut self, target: f64, speed: f64) -> Result<()> {
        self.timeline.cancel();
        self.seek_started = None;
        let t = self.bounded_target(target);
        let previous = self.device_picture().cloned();
        if !self.audio_only
            && let Some(video) = &mut self.video
        {
            video.seek(nanos(t), self.paused, previous)?;
        }
        self.shown_start = None;
        self.position = t;
        self.speed = speed;
        self.anchor = None;
        self.seeked = true;
        self.reset_audio();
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
        if forward {
            if self.duration == 0. || self.next_pts < self.duration {
                return self.request_seek(self.next_pts, speed);
            }
        } else if cursor > 0. {
            if let Some(t) = self.timeline.previous(cursor) {
                return self.request_seek(t, speed);
            }
            self.timeline.request(&self.path, cursor, cursor - 0.002);
        }
        Ok(())
    }
    pub fn chapter_at(&self, position: f64) -> Option<usize> {
        self.chapters
            .partition_point(|(t, _)| *t <= position + 0.05)
            .checked_sub(1)
    }
    pub fn selected(&self, kind: &str) -> i32 {
        if kind == "audio" {
            self.audio_index
        } else {
            self.text_index
        }
    }
    pub fn request_track(&mut self, kind: &str, index: i32) {
        if kind == "audio" && index >= 0 && index < self.audio_count() && self.audio_index != index
        {
            self.audio_index = index;
            let t = &self.media.audio[index as usize];
            self.details.audio = t.codec.clone();
            self.details.rate = t.rate.map(|r| r as i32);
            self.details.channels = t.channels.map(i32::from);
            self.reset_audio();
        } else if kind == "text" && self.text_index != index {
            self.text_index = index;
            self.text = text::Subtitles::load(self, index);
        }
    }
    pub fn select_defaults(&mut self, lib: &Library) {
        if let Some((audio, text)) = self.restore_tracks.take() {
            self.request_track("audio", audio);
            if text >= 0 {
                self.request_track("text", text);
            }
            return;
        }
        if self.audio_count() > 0 {
            let i = self
                .preferred_track("audio", &lib.audio_language, &lib.audio_name)
                .unwrap_or(self.audio_index.max(0));
            self.request_track("audio", i);
        }
        if self.has_text() {
            let i = self
                .preferred_track("text", &lib.sub_language, &lib.sub_name)
                .unwrap_or(0);
            self.request_track("text", i);
        }
    }
    pub fn poll(&mut self) -> Option<Event> {
        match self.advance() {
            Ok(event) => event,
            Err(e) => Some(Event::Error {
                message: e.to_string(),
                hardware: self.hardware,
            }),
        }
    }
    fn advance(&mut self) -> Result<Option<Event>> {
        if let Some(rx) = &self.opening {
            let playback = match rx.try_recv() {
                Ok(p) => p?,
                Err(mpsc::TryRecvError::Empty) => return Ok(None),
                Err(_) => anyhow::bail!("媒体读取线程退出"),
            };
            self.opening = None;
            self.install(playback);
            self.ready = true;
            return Ok(Some(Event::Ready));
        }
        if let Some(pic) = &self.original
            && let Pixels::Yuv(yuv) = &pic.bgra
            && let Some(error) = yuv.frame.download_error()
        {
            anyhow::bail!("硬件帧下载失败：{error}");
        }
        if let Some(t) = self.timeline.poll() {
            self.request_seek(t, self.speed)?;
        }
        if let Some((start, t)) = self.anchor {
            self.position = t + start.elapsed().as_secs_f64() * self.speed;
        }
        let mut end = false;
        if !self.audio_only
            && let Some(video) = &mut self.video
        {
            let mut latest = None;
            for _ in 0..8 {
                let has_frame = latest.is_some() || self.shown_start.is_some();
                let holding = has_frame && self.paused;
                video.fill(!holding).map_err(anyhow::Error::msg)?;
                let Some(next) = &video.next else { break };
                if holding || (has_frame && next.pts as f64 / 1e9 > self.position) {
                    break;
                }
                if latest.is_some() {
                    self.details.stats.dropped += 1;
                }
                latest = video.next.take();
            }
            if let Some(frame) = latest {
                self.shown_start = Some(frame.pts as f64 / 1e9);
                self.next_pts = (frame.pts + frame.duration) as f64 / 1e9;
                self.original = Some(Arc::new(frame.data));
                self.picture.clone_from(&self.original);
                self.details.stats.presented += 1;
                self.changed = true;
                // 预览期间继续响应逐帧和续播，主解码器接手后恢复暂停时的低频刷新。
                if !video.showing_preview() {
                    self.seek_started = None;
                }
            }
            if self.shown_start.is_none() && !video.eof {
                return Ok(None);
            }
            end = video.eof && self.position >= self.next_pts;
        }
        if let Err(e) = self.audio.tick(self.position, self.speed, self.paused) {
            if self.video.is_none() {
                anyhow::bail!(e);
            }
            eprintln!("音轨解码失败 {e}");
        }
        self.start_clock();
        if std::mem::take(&mut self.seeked) {
            return Ok(Some(Event::Seeked));
        }
        if !self.paused
            && ((self.duration > 0. && self.position >= self.duration)
                || (self.duration == 0. && (end || self.video.is_none()) && self.audio.drained()))
        {
            return Ok(Some(Event::End));
        }
        Ok(None)
    }
    pub fn refresh_statistics(&mut self) -> bool {
        if self.last_update.elapsed() < Duration::from_millis(250) {
            return false;
        }
        self.last_update = Instant::now();
        self.details.stats.video = self.video.as_ref().map(worker::VideoQueue::usage);
        self.details.stats.audio = (self.audio_count() > 0).then(|| (self.audio.queued_ms(), 65));
        true
    }
    pub fn has_video(&self) -> bool {
        self.video.is_some()
    }
    pub fn set_audio_only(&mut self, enabled: bool, speed: f64) -> Result<()> {
        self.audio_only = enabled;
        if enabled {
            self.picture = None;
            self.original = None;
            self.shown_start = None;
        } else if self.has_video() {
            self.seek(self.position, speed)?;
        }
        Ok(())
    }
    pub fn update_picture(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}

#[cfg(test)]
mod tests;
