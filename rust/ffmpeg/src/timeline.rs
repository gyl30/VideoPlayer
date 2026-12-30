use super::{Result, Source, reader::Reader};
use ffmpeg_next::{Error, frame::Video};
use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

/// 从起点之前的关键帧开始，读到第一张晚于 end 的画面。
/// 只保存按显示顺序输出的时间戳，片尾用正无穷作为最后一帧的右边界。
pub fn frame_times(
    path: &Path,
    start: f64,
    end: f64,
    cancelled: Arc<AtomicBool>,
) -> Result<Vec<f64>> {
    if !(0.0..=end).contains(&start) || end > i32::MAX as f64 {
        return Err(Error::InvalidData);
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut reader = Reader::new(Source::open(path, cancelled)?, 4)?;
    reader.seek((start * 1e9) as u64)?;
    let mut times = Vec::new();
    let mut frame = Video::empty();
    while times.len() < 4096 && Instant::now() < deadline {
        let Some(pts) = reader.receive(&mut frame)? else {
            times.push(f64::INFINITY);
            return Ok(times);
        };
        let time = pts as f64 / 1e9;
        if frame.is_interlaced() || time < 0. || times.last().is_some_and(|&prev| time <= prev) {
            return Err(Error::InvalidData);
        }
        times.push(time);
        if time > end {
            return Ok(times);
        }
    }
    Err(Error::InvalidData)
}
