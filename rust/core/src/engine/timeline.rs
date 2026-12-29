//! 向后逐帧需要知道当前帧和上一帧的真实起点。精确 seek 可能裁掉
//! 目标时间之前的 PTS，因此在独立管道中从关键帧开始收集一小段时间轴。
use super::{Decode, Library, Options, Session};
use gst::{ClockTime, prelude::*};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver},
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
    times: Receiver<Vec<f64>>,
    cursor: f64,
    fallback: f64,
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
        self.times.get(end.checked_sub(2)?).copied()
    }
    pub fn request(&mut self, path: &Path, cursor: f64, fallback: f64) {
        if self.pending.is_some() {
            return;
        }
        let path = path.to_owned();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(Request {
            times: rx,
            cursor,
            fallback,
        });
        std::thread::spawn(move || {
            let _ = tx.send(read(&path, cursor).unwrap_or_default());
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

fn read(path: &Path, cursor: f64) -> anyhow::Result<Vec<f64>> {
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
    while start.elapsed() < Duration::from_secs(3) && times.len() < 4096 {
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
    fn reverse_step_uses_the_requested_frame_and_discards_cancelled_results() {
        let mut timeline = Timeline::default();
        let request = |times| {
            let (tx, rx) = mpsc::channel();
            tx.send(times).unwrap();
            Request {
                times: rx,
                cursor: 4.9,
                fallback: 4.898,
            }
        };
        timeline.pending = Some(request(vec![4.5, 4.8, 4.9, 5.2]));
        assert_eq!(timeline.poll(), Some(4.8));
        assert_eq!(timeline.previous(4.8), Some(4.5));
        timeline.pending = Some(request(vec![]));
        timeline.cancel();
        assert_eq!(timeline.poll(), None);
        timeline.pending = Some(request(vec![4.9]));
        assert_eq!(timeline.poll(), Some(4.898));
    }
}
