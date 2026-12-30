//! 向后逐帧需要知道当前帧和上一帧的真实起点。精确 seek 可能裁掉
//! 目标时间之前的 PTS，因此在独立管道中从关键帧开始收集一小段时间轴。
use super::{Decode, Library, Options, Session};
use gst::{ClockTime, prelude::*};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

pub(super) fn stream_time(sample: &gst::Sample) -> Option<f64> {
    let pts = sample.buffer()?.pts()?;
    let time = sample
        .segment()?
        .downcast_ref::<ClockTime>()?
        .to_stream_time(pts)?;
    Some(time.nseconds() as f64 / 1e9)
}

struct Request {
    cancelled: Arc<AtomicBool>,
    times: Receiver<Vec<f64>>,
    cursor: f64,
    fallback: f64,
}

impl Drop for Request {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Timeline {
    times: Vec<f64>,
    pending: Option<Request>,
}
impl Timeline {
    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }
    pub fn cancel(&mut self) {
        self.pending = None;
    }
    pub fn previous(&self, cursor: f64) -> Option<f64> {
        let end = self.times.partition_point(|t| *t <= cursor + 0.000_01);
        if end == self.times.len() {
            return None;
        }
        let previous = self.times[end.checked_sub(2)?];
        let current = self.times[end - 1];
        // Matroska 的毫秒时间戳可能比上一帧的名义结束时间早，例如 60 fps 时
        // 6.967 + 1/60 > 6.983。向帧内移动，避免精确定位仍选中前一帧。
        let inset = ((current - previous) / 2.).min(0.001);
        Some(if previous == 0. { 0. } else { previous + inset })
    }
    pub fn request(&mut self, path: &Path, cursor: f64, fallback: f64) {
        if self.pending.is_some() {
            return;
        }
        let path = path.to_owned();
        let (tx, rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.pending = Some(Request {
            cancelled: cancelled.clone(),
            times: rx,
            cursor,
            fallback,
        });
        std::thread::spawn(move || {
            // 先找最近的关键帧，避免只退一帧却总要解码两秒以上的画面。
            let start = (cursor - 0.5).max(0.);
            let times =
                player_ffmpeg::frame_times(&path, start, cursor + 0.000_01, cancelled.clone());
            if cancelled.load(Ordering::Relaxed) {
                return;
            }
            let times = match times {
                Ok(times) if times.len() >= 3 => times,
                _ => read_gstreamer(&path, cursor, &cancelled).unwrap_or_default(),
            };
            let _ = tx.send(times);
        });
    }
    pub fn poll(&mut self) -> Option<f64> {
        let request = self.pending.as_ref()?;
        match request.times.try_recv() {
            Ok(times) => self.times = times,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => self.times.clear(),
        }
        let request = self.pending.take()?;
        Some(self.previous(request.cursor).unwrap_or(request.fallback))
    }
}

fn read_gstreamer(path: &Path, cursor: f64, cancelled: &AtomicBool) -> anyhow::Result<Vec<f64>> {
    let mut reader = Session::start(
        path.to_owned(),
        None,
        &Library::default(),
        &Options::default(),
        true,
        Decode::Timeline,
    )?;
    reader.sink.set_sync(false);
    reader.sink.set_drop(false);
    reader.pipeline.state(ClockTime::from_seconds(2)).0?;
    reader.pipeline.seek_simple(
        gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT | gst::SeekFlags::SNAP_BEFORE,
        ClockTime::from_nseconds(((cursor - 2.).max(0.) * 1e9) as u64),
    )?;
    reader.pause(false)?;
    let mut times = Vec::new();
    let start = Instant::now();
    while !cancelled.load(Ordering::Relaxed)
        && start.elapsed() < Duration::from_secs(3)
        && times.len() < 4096
    {
        let Some(sample) = reader.sink.try_pull_sample(ClockTime::from_mseconds(500)) else {
            if reader.sink.is_eos() {
                times.push(f64::INFINITY);
            }
            break;
        };
        let Some(time) = stream_time(&sample) else {
            continue;
        };
        if times.last().is_none_or(|last| time > *last) {
            times.push(time);
        }
        if time > cursor + 0.000_01 {
            break;
        }
    }
    Ok(times)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reverse_step_stays_inside_the_frame_even_with_rounded_timestamps() {
        let timeline = Timeline {
            times: vec![0., 6.967, 6.983, 7., 7.0005, 7.001],
            ..Default::default()
        };
        let next = timeline.previous(7.).unwrap();
        assert!(next > 6.967 + 1. / 60. && next < 7.);
        assert!((6.967..6.983).contains(&timeline.previous(next).unwrap()));
        assert_eq!(timeline.previous(6.967), Some(0.));
        assert_eq!(timeline.previous(0.), None);
        assert!((7.0..7.0005).contains(&timeline.previous(7.0005).unwrap()));
    }

    #[test]
    fn reverse_step_uses_the_requested_frame_and_discards_cancelled_results() {
        let mut timeline = Timeline::default();
        let request = |times| {
            let (tx, rx) = mpsc::channel();
            tx.send(times).unwrap();
            Request {
                cancelled: Arc::default(),
                times: rx,
                cursor: 4.9,
                fallback: 4.898,
            }
        };
        timeline.pending = Some(request(vec![4.5, 4.8, 4.9, 5.2]));
        assert!((timeline.poll().unwrap() - 4.801).abs() < 1e-9);
        assert!((timeline.previous(4.801).unwrap() - 4.501).abs() < 1e-9);
        timeline.pending = Some(request(vec![]));
        let cancelled = timeline.pending.as_ref().unwrap().cancelled.clone();
        timeline.cancel();
        assert!(cancelled.load(Ordering::Relaxed));
        assert_eq!(timeline.poll(), None);
        timeline.pending = Some(request(vec![4.9]));
        assert_eq!(timeline.poll(), Some(4.898));
    }
}
