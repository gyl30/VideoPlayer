//! 向后逐帧需要知道当前帧和上一帧的真实起点。精确 seek 可能裁掉
//! 目标时间之前的 PTS，因此在独立管道中从关键帧开始收集一小段时间轴。
use super::{Library, Options, Session};
use gst::{ClockTime, prelude::*};
use std::{
    path::Path,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Timeline {
    times: Vec<f64>,
    pending: Option<Receiver<Vec<f64>>>,
}
impl Timeline {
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
    pub fn request(&mut self, path: &Path, cursor: f64) {
        if self.pending.is_some() {
            return;
        }
        let path = path.to_owned();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(read(&path, cursor).unwrap_or_default());
        });
    }
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        match rx.try_recv() {
            Ok(times) => self.times = times,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => self.times.clear(),
        }
        self.pending = None;
        true
    }
}

fn read(path: &Path, cursor: f64) -> anyhow::Result<Vec<f64>> {
    let mut reader = Session::open(
        path.to_owned(),
        None,
        &Library::default(),
        &Options::default(),
        true,
        true,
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
        let Some(pts) = sample.buffer().and_then(|b| b.pts()) else {
            continue;
        };
        let Some(t) = sample
            .segment()
            .and_then(|s| s.downcast_ref::<ClockTime>())
            .and_then(|s| s.to_stream_time(pts))
        else {
            continue;
        };
        let time = t.nseconds() as f64 / 1e9;
        if times.last().is_none_or(|last| time > *last) {
            times.push(time);
        }
        if time > cursor + 0.000_01 {
            break;
        }
    }
    Ok(times)
}
