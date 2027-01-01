//! 独立读取各流，以容器起点为零。所有帧时间戳和时长均以纳秒表示。
mod audio;
mod hdr;
pub use hdr::ToneMap;
mod texture;
pub use texture::{TextureUpload, YuvData};
pub mod subtitles;
pub(crate) mod video;
pub use audio::{Audio, AudioFormat};
pub use video::{Image, Plane, Video, VideoFormat};

use super::{Result, Source, reader::Reader};
use ffmpeg_next::{Error, format::stream::Disposition, media::Type};
use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

#[derive(Default)]
pub struct Track {
    pub language: String,
    pub title: String,
    pub codec: String,
    pub channels: Option<u16>,
    pub rate: Option<u32>,
}
#[derive(Default)]
pub struct Media {
    pub container: String,
    pub audio: Vec<Track>,
    pub subtitles: Vec<Track>,
    pub chapters: Vec<(f64, String)>,
    pub duration: u64,
}

pub struct Playback {
    pub video: Option<Video>,
    pub media: Media,
}

impl Playback {
    pub fn open(path: &Path, cancelled: Arc<AtomicBool>, hardware: bool) -> Result<Self> {
        Self::open_with_textures(path, cancelled, hardware, 0)
    }

    /// retained 为显示端可同时持有的设备帧数。传 0 只交付主存画面。
    pub fn open_with_textures(
        path: &Path,
        cancelled: Arc<AtomicBool>,
        hardware: bool,
        retained: usize,
    ) -> Result<Self> {
        let input = Source::input(path, &cancelled)?;
        let mut media = Media::default();
        let format = input.format();
        media.container = match format.name() {
            "matroska,webm" => "Matroska",
            "mov,mp4,m4a,3gp,3g2,mj2" => "QuickTime",
            name => name,
        }
        .to_owned();
        media.duration = (input.duration().clamp(0, i32::MAX as i64 * 1_000_000) as u64) * 1000;
        for c in input.chapters() {
            let t = c.start() as f64 * f64::from(c.time_base());
            if t.is_finite() && t >= 0. {
                media.chapters.push((
                    t,
                    c.metadata()
                        .get("title")
                        .unwrap_or_default()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" "),
                ));
            }
        }
        media.chapters.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut has_video = false;
        for s in input.streams() {
            if s.disposition().contains(Disposition::ATTACHED_PIC) {
                continue;
            }
            let target = match s.parameters().medium() {
                Type::Audio => &mut media.audio,
                Type::Subtitle => &mut media.subtitles,
                Type::Video => {
                    has_video = true;
                    continue;
                }
                _ => continue,
            };
            let tags = s.metadata();
            let audio = if s.parameters().medium() == Type::Audio {
                ffmpeg_next::codec::Context::from_parameters(s.parameters())
                    .ok()
                    .and_then(|c| c.decoder().audio().ok())
            } else {
                None
            };
            target.push(Track {
                channels: audio.as_ref().map(|a| a.channels()),
                rate: audio.as_ref().map(|a| a.rate()),
                language: tags.get("language").unwrap_or_default().to_lowercase(),
                title: tags
                    .get("title")
                    .unwrap_or_default()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
                codec: s.parameters().id().name().to_uppercase(),
            });
        }
        let video = if has_video {
            let source = Source::select(input, cancelled, Type::Video, 0)?;
            match Video::open(source, hardware, retained) {
                Ok(v) => Some(v),
                Err(e) if !hardware && !media.audio.is_empty() => {
                    eprintln!("无法解码视频 {e}");
                    None
                }
                Err(e) => return Err(e),
            }
        } else {
            None
        };
        if video.is_none() && media.audio.is_empty() {
            return Err(Error::StreamNotFound);
        }
        Ok(Self { video, media })
    }
}

pub struct Timed<T> {
    pub pts: u64,
    pub duration: u64,
    pub data: T,
}
