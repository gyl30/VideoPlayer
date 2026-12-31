use super::{Cancel, Thread, read_picture};
use crate::engine::Picture;
use crossbeam_channel::{self as channel, Receiver};
use player_ffmpeg::playback::{Timed, Video, VideoFormat};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub(super) struct PreviewSource {
    path: PathBuf,
    format: VideoFormat,
    rotation: i32,
}

pub(super) struct SeekPreview {
    frames: Receiver<Timed<Picture>>,
    pub(super) through: Option<u64>,
    _cancel: Cancel,
    _thread: Thread,
}

impl PreviewSource {
    pub(super) fn new(video: &Video, path: &Path) -> Option<Self> {
        (video.hardware
            && video.codec == "h264"
            && video.pixel == "nv12"
            && video.hdr.is_none()
            && video.format.height >= 1080)
            .then(|| Self {
                path: path.to_owned(),
                format: video.format,
                rotation: video.rotation,
            })
    }

    pub(super) fn start(&self, target: u64, previous: Option<Arc<Picture>>) -> Option<SeekPreview> {
        let (path, format, rotation) = (self.path.clone(), self.format, self.rotation);
        let cancel = Cancel::default();
        let stop = cancel.0.clone();
        let (tx, frames) = channel::bounded(1);
        let thread = std::thread::Builder::new()
            .spawn(move || {
                let Ok(mut video) = Video::seek_preview(&path, stop, target) else {
                    return;
                };
                if video.format != format || video.rotation != rotation || video.codec != "h264" {
                    return;
                }
                // 只覆盖硬解追赶期间的短暂续播。暂停后即使主队列未消费也要释放软解器。
                while let Ok(Some(frame)) = read_picture(&mut video) {
                    if frame.pts.saturating_sub(target) > 2_000_000_000
                        || tx.send_timeout(frame, Duration::from_millis(300)).is_err()
                    {
                        break;
                    }
                }
                // 旧帧可能持有跳转前的整个解码池。让预览线程在交接或超时后释放它。
                drop(previous);
            })
            .ok()?;
        Some(SeekPreview {
            frames,
            through: None,
            _cancel: cancel,
            _thread: Thread(Some(thread)),
        })
    }
}

impl SeekPreview {
    pub(super) fn try_next(&mut self) -> Option<Timed<Picture>> {
        let frame = self.frames.try_recv().ok()?;
        if self.through.is_none() && std::env::var_os("VP_VIDEO_TRACE").is_some() {
            eprintln!("FFmpeg seek preview software {}", frame.pts);
        }
        self.through = Some(frame.pts);
        Some(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Pixels, worker::VideoQueue};

    fn picture(pts: u64, level: u8) -> Timed<Picture> {
        Timed {
            pts,
            duration: 10,
            data: Picture {
                width: 1,
                height: 1,
                bgra: Pixels::Owned(vec![level, level, level, 255]),
            },
        }
    }

    #[test]
    fn handoff_never_replays_a_preview_or_publishes_a_late_one() {
        let (main, frames) = channel::unbounded();
        let (software, preview) = channel::unbounded();
        let mut queue = VideoQueue {
            frames,
            preview_source: None,
            preview: Some(SeekPreview {
                frames: preview,
                through: None,
                _cancel: Cancel::default(),
                _thread: Thread::default(),
            }),
            requests: channel::unbounded().0,
            next: None,
            eof: false,
            _thread: Thread::default(),
        };
        let mut take = |allow_preview| {
            queue.fill(allow_preview).unwrap();
            queue
                .next
                .take()
                .map(|f| (f.pts, f.data.bgra[0], queue.showing_preview()))
        };
        software.send(picture(100, 1)).unwrap();
        software.send(picture(110, 2)).unwrap();
        software.send(picture(120, 3)).unwrap();
        assert_eq!(take(true), Some((100, 1, true)));
        assert_eq!(take(false), None);
        main.send(Ok(picture(90, 4))).unwrap();
        assert_eq!(take(true), Some((110, 2, true)));
        main.send(Ok(picture(100, 5))).unwrap();
        main.send(Ok(picture(110, 6))).unwrap();
        assert_eq!(take(true), None);
        main.send(Ok(picture(120, 7))).unwrap();
        assert_eq!(take(true), Some((120, 7, false)));
        drop(main);
        assert_eq!(take(true), None);
        assert!(queue.eof);
    }
}
