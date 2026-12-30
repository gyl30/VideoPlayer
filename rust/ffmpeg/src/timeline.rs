use super::{Result, Source};
use ffmpeg_next::{Error, error::EAGAIN, frame::Video, threading};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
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
    let mut source = Source::open(path, cancelled)?;
    source.seek((start * 1e6) as i64)?;
    let mut context = source.context()?;
    context.set_threading(threading::Config {
        kind: threading::Type::Frame,
        ..threading::Config::count(4)
    });
    let mut decoder = context.decoder();
    decoder.set_packet_time_base(source.time_base);
    let mut decoder = decoder.video()?;
    let mut times = Vec::new();
    let mut first = true;
    let mut frame = Video::empty();
    // 先收尽解码器的输出，再送下一包。B 帧可能直到文件结束才按显示顺序输出。
    for _ in 0..8192 {
        if source.cancelled.load(Ordering::Relaxed) || Instant::now() >= deadline {
            return Err(Error::Exit);
        }
        match decoder.receive_frame(&mut frame) {
            Ok(()) => {
                if frame.is_corrupt() || frame.is_interlaced() {
                    return Err(Error::InvalidData);
                }
                let ticks = frame
                    .timestamp()
                    .and_then(|pts| pts.checked_sub(source.origin))
                    .ok_or(Error::InvalidData)?;
                let time = ticks as f64 * f64::from(source.time_base);
                if time < 0. || times.last().is_some_and(|&prev| time <= prev) {
                    return Err(Error::InvalidData);
                }
                times.push(time);
                if time > end {
                    return Ok(times);
                }
            }
            Err(Error::Other { errno: EAGAIN }) => {
                match source.packet(first) {
                    Ok(packet) => decoder.send_packet(&packet)?,
                    Err(Error::Eof) if !first => decoder.send_eof()?,
                    Err(error) => return Err(error),
                }
                first = false;
            }
            Err(Error::Eof) => {
                times.push(f64::INFINITY);
                return Ok(times);
            }
            Err(error) => return Err(error),
        }
    }
    Err(Error::InvalidData)
}
