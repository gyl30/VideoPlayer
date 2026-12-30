//! 每条流独立拉取、独立定位。音频设备等待数据时不占用视频解码锁。
//! 所有时间戳相对同一个容器起点，单位为纳秒。
mod audio;
mod video;

pub use audio::{Audio, AudioFormat};
pub use video::{Plane, Video, VideoFormat};

use super::{Result, Source, reader::Reader};
use ffmpeg_next::{Error, media::Type};
use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

pub struct Playback {
    pub video: Video,
    pub audio: Option<Audio>,
    pub duration: u64,
    pub container: String,
}

impl Playback {
    pub fn open(path: &Path, cancelled: Arc<AtomicBool>) -> Result<Self> {
        let source = Source::open(path, cancelled.clone())?;
        let duration = source.input.duration();
        if !(1..=i32::MAX as i64 * 1_000_000).contains(&duration)
            || source.input.nb_chapters() != 0
            || source
                .input
                .streams()
                .any(|s| !matches!(s.parameters().medium(), Type::Video | Type::Audio))
        {
            return Err(Error::InvalidData);
        }
        let audio = if source
            .input
            .streams()
            .any(|s| s.parameters().medium() == Type::Audio)
        {
            Some(Audio::open(Source::open_track(
                path,
                cancelled,
                Type::Audio,
            )?)?)
        } else {
            None
        };
        let format = source.input.format();
        let container = match format.name() {
            "matroska,webm" => "Matroska",
            "mov,mp4,m4a,3gp,3g2,mj2" => "QuickTime",
            name => name,
        }
        .to_owned();
        let video = Video::open(source)?;
        Ok(Self {
            video,
            container,
            audio,
            duration: duration as u64 * 1000,
        })
    }
}

pub struct Timed<T> {
    pub pts: u64,
    pub duration: u64,
    pub data: T,
}
