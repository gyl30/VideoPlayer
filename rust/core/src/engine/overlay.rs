use crate::subtitle::placement::{dialogue, dvd, pgs, shorten_dates};
use gst::prelude::*;
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicI32, AtomicU32, Ordering},
};

#[derive(Default)]
pub(super) struct Placement {
    inset: AtomicU32,
    delay: AtomicI32,
}

// 视频和字幕在不同线程结束 flush。让首帧等待字幕分支就绪，避免暂停时显示
// 上次合成的字幕。没有字幕事件时允许超时，绝不长期阻塞视频分支。
#[derive(Default)]
struct Preroll {
    ready: Mutex<bool>,
    changed: Condvar,
}

impl Preroll {
    fn set(&self, value: bool) {
        if let Ok(mut flag) = self.ready.lock() {
            *flag = value;
            if value {
                self.changed.notify_one();
            }
        }
    }

    fn wait(&self) {
        if let Ok(flag) = self.ready.lock() {
            let _ready = self.changed.wait_timeout_while(
                flag,
                std::time::Duration::from_millis(80),
                |seen| !*seen,
            );
        }
    }
}

impl Placement {
    pub fn attach(self: &Arc<Self>, pipeline: &gst::Element) {
        let layout = self.clone();
        pipeline.connect("element-setup", false, move |args| {
            let element = args[1].get::<gst::Element>().ok()?;
            let factory = element.factory()?;
            let pad = element.static_pad(match factory.name().as_str() {
                "assrender" => {
                    element.set_property("wait-text", false);
                    "text_sink"
                }
                "textoverlay" => "text_sink",
                "dvdspu" => "subpicture",
                _ => return None,
            })?;
            let spu = factory.name() == "dvdspu";
            let plain = factory.name() == "textoverlay";
            let video = element.static_pad(if spu { "video" } else { "video_sink" })?;
            let ready = Arc::new(Preroll::default());
            let signal = ready.clone();
            let events = gst::PadProbeType::EVENT_DOWNSTREAM | gst::PadProbeType::EVENT_FLUSH;
            video.add_probe(events, move |_, info| {
                match info.event().map(|e| e.type_()) {
                    Some(gst::EventType::FlushStart) => signal.set(false),
                    Some(gst::EventType::Segment) => signal.wait(),
                    _ => {}
                }
                gst::PadProbeReturn::Ok
            });
            let layout = layout.clone();
            pad.add_probe(events | gst::PadProbeType::BUFFER, move |pad, info| {
                match info.event().map(|e| e.type_()) {
                    Some(gst::EventType::FlushStart) => ready.set(false),
                    Some(gst::EventType::Gap | gst::EventType::Eos) => ready.set(true),
                    None => {
                        if let Some(buf) = info.buffer_mut() {
                            layout.prepare(pad, buf, plain);
                        }
                        // 等上游完成本次推送，让渲染器收到字幕后再放行第一帧。
                        if !plain && let Some(peer) = pad.peer() {
                            let done = ready.clone();
                            peer.add_probe(gst::PadProbeType::IDLE, move |_, _| {
                                done.set(true);
                                gst::PadProbeReturn::Remove
                            });
                        } else {
                            ready.set(true);
                        }
                    }
                    _ => {}
                }
                gst::PadProbeReturn::Ok
            });
            None
        });
    }

    pub fn set_delay(&self, millis: i32) {
        self.delay.store(millis, Ordering::Relaxed);
    }

    pub fn set_inset(&self, fraction: f32) -> bool {
        self.inset.swap(fraction.to_bits(), Ordering::Relaxed) != fraction.to_bits()
    }

    fn prepare(&self, pad: &gst::Pad, buf: &mut gst::Buffer, plain: bool) {
        let fraction = f32::from_bits(self.inset.load(Ordering::Relaxed));
        let delay = self.delay.load(Ordering::Relaxed);
        // subtitleoverlay 只为带解析器的字幕设置偏移。直连渲染器的轨道
        // 没有这个偏移，需在进入渲染器前应用当前延迟。
        let delay = if delay != 0 && pad.peer().is_some_and(|p| p.offset() == 0) {
            delay
        } else {
            0
        };
        if plain && delay == 0 {
            return;
        }
        let Some(caps) = pad.current_caps() else {
            return;
        };
        let Some(caps) = caps.structure(0) else {
            return;
        };
        let start = match caps.name().as_str() {
            "subpicture/x-dvd" | "subpicture/x-pgs" => pad
                .sticky_event::<gst::event::Segment>(0)
                .and_then(|event| event.segment().downcast_ref::<gst::ClockTime>()?.start())
                .unwrap_or(gst::ClockTime::ZERO),
            _ => gst::ClockTime::ZERO,
        };
        clip(buf, start, caps.name() == "subpicture/x-dvd", delay);
        if !plain
            && fraction > 0.
            && let Some(adjusted) = adjust(buf, caps, fraction)
        {
            *buf = adjusted;
        }
    }
}

// dvdspu 会丢弃 PTS 早于新分段的包，即使其中的字幕仍在显示。
fn clip(buf: &mut gst::Buffer, start: gst::ClockTime, dvd: bool, delay: i32) {
    let Some(pts) = buf.pts() else { return };
    let time = i128::from(pts.nseconds()) + i128::from(delay) * 1_000_000;
    if delay == 0 && pts >= start {
        return;
    }
    let elapsed = (i128::from(start.nseconds()) - time).max(0);
    let ns = |t: i128| gst::ClockTime::from_nseconds(t.min(i128::from(u64::MAX - 1)) as u64);
    let b = buf.make_mut();
    if dvd && elapsed > 0 {
        // DVD SP_DCSQ 时间单位为 1024 / 90000 秒，起点跟随包的 PTS。
        let ticks = (elapsed * 90 / 1_024_000_000).min(i128::from(u16::MAX));
        let Ok(mut data) = b.map_writable() else {
            return;
        };
        if shorten_dates(&mut data, ticks as u16).is_none() {
            return;
        }
    }
    b.set_pts(ns(time + elapsed));
    if let Some(len) = b.duration() {
        b.set_duration(len.saturating_sub(ns(elapsed)));
    }
}

fn adjust(buf: &gst::BufferRef, caps: &gst::StructureRef, fraction: f32) -> Option<gst::Buffer> {
    let data = buf.map_readable().ok()?;
    let adjusted = if caps.name() == "subpicture/x-pgs" {
        pgs(&data, fraction)?
    } else {
        let codec = caps.get::<gst::Buffer>("codec_data").ok()?;
        let header = codec.map_readable().ok()?;
        let header = std::str::from_utf8(&header).ok()?;
        if caps.name() == "subpicture/x-dvd" {
            let size = header.lines().find_map(|line| line.strip_prefix("size:"))?;
            let height = size.trim().split_once('x')?.1.parse().ok()?;
            dvd(&data, height, fraction)?
        } else {
            dialogue(std::str::from_utf8(&data).ok()?, header, fraction)?
        }
    };
    let mut new = gst::Buffer::from_mut_slice(adjusted);
    buf.copy_into(new.make_mut(), gst::BUFFER_COPY_METADATA, ..)
        .ok()?;
    Some(new)
}
