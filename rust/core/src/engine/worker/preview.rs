use super::{Cancel, Thread, read_picture};
use crate::engine::{Picture, Wake};
use crossbeam_channel::{self as channel, Receiver, Sender};
use player_ffmpeg::playback::{Timed, Video, VideoFormat};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) struct PreviewSource {
    path: PathBuf,
    format: VideoFormat,
    rotation: i32,
    scrub: Option<Scrub>,
    wake: Option<Wake>,
}

const SECOND: u64 = 1_000_000_000;
const DELAY: Duration = Duration::from_millis(35);

struct Scrub {
    second: u64,
    since: Instant,
    last: u64,
    moved: Instant,
    prepared: Option<Prepared>,
}

struct Prepared {
    start: u64,
    release: Sender<(u64, Option<Arc<Picture>>)>,
    preview: SeekPreview,
}

impl Prepared {
    fn covers(&self, target: u64) -> bool {
        target
            .checked_sub(self.start)
            .is_some_and(|delta| delta < SECOND)
    }
}

pub(super) struct SeekPreview {
    frames: Receiver<Timed<Picture>>,
    pub(super) through: Option<u64>,
    _cancel: Cancel,
    _thread: Thread,
}

impl PreviewSource {
    pub(super) fn new(video: &Video, path: &Path, wake: Option<Wake>) -> Option<Self> {
        (video.hardware
            && video.codec == "h264"
            && video.pixel == "nv12"
            && video.hdr.is_none()
            && video.format.height >= 1080)
            .then(|| Self {
                path: path.to_owned(),
                format: video.format,
                rotation: video.rotation,
                scrub: None,
                wake,
            })
    }

    pub(super) fn scrub(&mut self, target: Option<u64>, position: u64, now: Instant) {
        let Some(ns) = target else {
            self.scrub = None;
            return;
        };
        // 往回拖时，只有不晚于落点的预读才能复用。越过整秒就准备前一秒。
        let bias = if ns < position { 0 } else { SECOND / 2 };
        let second = (ns + bias) / SECOND;
        let mut scrub = self
            .scrub
            .take()
            .filter(|s| s.second == second)
            .unwrap_or(Scrub {
                second,
                since: now,
                last: ns,
                moved: now,
                prepared: None,
            });
        if scrub.last != ns {
            scrub.last = ns;
            scrub.moved = now;
        }
        let start = if now.duration_since(scrub.moved) >= DELAY {
            Some(ns)
        } else if now.duration_since(scrub.since) >= DELAY && second != (position + bias) / SECOND {
            Some(second * SECOND)
        } else {
            None
        };
        if let Some(start) = start
            && start != position
            && scrub.prepared.as_ref().is_none_or(|p| !p.covers(start))
        {
            scrub.prepared = None;
            scrub.prepared = self.prepare(start);
        }
        self.scrub = Some(scrub);
    }

    pub(super) fn start(
        &mut self,
        target: u64,
        previous: Option<Arc<Picture>>,
    ) -> Option<SeekPreview> {
        if let Some(p) = self.scrub.take().and_then(|s| s.prepared)
            && p.covers(target)
            && p.release.send((target, previous.clone())).is_ok()
        {
            if std::env::var_os("VP_VIDEO_TRACE").is_some() {
                eprintln!("FFmpeg scrub prepared {} -> {target}", p.start);
            }
            return Some(p.preview);
        }
        let p = self.prepare(target)?;
        p.release.send((target, previous)).ok()?;
        Some(p.preview)
    }

    fn prepare(&self, target: u64) -> Option<Prepared> {
        let (release, committed) = channel::bounded(1);
        let (path, format, rotation) = (self.path.clone(), self.format, self.rotation);
        let mut wake = self.wake.clone();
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
                let Ok(Some(mut frame)) = read_picture(&mut video) else {
                    return;
                };
                let Ok((target, previous)) = committed.recv_timeout(Duration::from_secs(2)) else {
                    return;
                };
                // 只覆盖硬解追赶期间的短暂续播。暂停后即使主队列未消费也要释放软解器。
                loop {
                    if frame.pts.saturating_sub(target) > 2 * SECOND {
                        break;
                    }
                    if frame.pts.saturating_add(frame.duration) > target {
                        if tx.send_timeout(frame, Duration::from_millis(300)).is_err() {
                            break;
                        }
                        if let Some(wake) = wake.take() {
                            wake();
                        }
                    }
                    let Ok(Some(next)) = read_picture(&mut video) else {
                        break;
                    };
                    frame = next;
                }
                // 旧帧可能持有跳转前的整个解码池。让预览线程在交接或超时后释放它。
                drop(previous);
            })
            .ok()?;
        Some(Prepared {
            start: target,
            release,
            preview: SeekPreview {
                frames,
                through: None,
                _cancel: cancel,
                _thread: Thread(Some(thread)),
            },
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
    fn scrub_only_publishes_the_committed_frame() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scrub.mkv");
        crate::player::tests::fixture(&path, "blink10");
        let format = Video::seek_preview(&path, Arc::default(), 0)
            .unwrap()
            .format;
        let (tx, ready) = channel::unbounded();
        let mut source = PreviewSource {
            path,
            format,
            rotation: 0,
            scrub: None,
            wake: Some(Arc::new(move || {
                tx.send(()).unwrap();
            })),
        };
        let mut start = Instant::now();
        for (position, from, release, expected) in [
            (0, 1_200_000_000, None, 0),
            (0, 1_200_000_000, Some(1_230_000_000), 12),
            (0, 1_200_000_000, Some(999_999_999), 9),
            (0, 1_200_000_000, Some(SECOND), 10),
            (2 * SECOND, 1_990_000_000, Some(1_850_000_000), 18),
            (2 * SECOND, 1_990_000_000, Some(SECOND), 10),
            (2 * SECOND, 1_990_000_000, Some(999_999_999), 9),
        ] {
            source.scrub(Some(from), position, start);
            source.scrub(Some(from - 100_000_000), position, start + DELAY);
            assert!(ready.is_empty());
            start += DELAY * 2;
            if let Some(target) = release {
                let mut preview = source.start(target, None).unwrap();
                ready.recv_timeout(Duration::from_secs(3)).unwrap();
                let frame = preview.try_next().unwrap();
                assert_eq!(frame.pts, expected * 100_000_000);
                assert_eq!(frame.data.bgra[0] > 128, expected % 2 == 1);
            } else {
                source.scrub(None, 0, start);
                assert!(ready.is_empty());
            }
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
