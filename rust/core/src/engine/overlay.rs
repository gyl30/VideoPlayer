use crate::subtitle::placement::{Bounds, dialogue, dvd, pgs, shorten_dates};
use gst::prelude::*;
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicI32, Ordering},
};

#[derive(Default)]
pub(super) struct Placement {
    bounds: Mutex<Bounds>,
    delay: AtomicI32,
}

// 初次播放两路的分段序号可能不同。跳转后只有与视频 flush 同序号的字幕分段能放行首帧。
#[derive(Default)]
struct PrerollState {
    video_seek: Option<gst::Seqnum>,
    text_ready: Option<gst::Seqnum>,
}

impl PrerollState {
    fn waiting(&self) -> bool {
        self.text_ready.is_none() || self.video_seek.is_some() && self.text_ready != self.video_seek
    }
}

#[derive(Default)]
struct Preroll {
    state: Mutex<PrerollState>,
    changed: Condvar,
}

impl Preroll {
    fn text_ready(&self, segment: Option<gst::Seqnum>) {
        if let Ok(mut state) = self.state.lock() {
            state.text_ready = segment;
            if !state.waiting() {
                self.changed.notify_one();
            }
        }
    }

    fn wait(&self) {
        if let Ok(state) = self.state.lock() {
            let _ready = self.changed.wait_timeout_while(
                state,
                std::time::Duration::from_millis(80),
                |state| state.waiting(),
            );
        }
    }
}

// 一个 PGS 显示组可能分多次推送。
#[derive(Default)]
struct PgsGroup {
    partial: Option<gst::Buffer>,
    next: usize,
}

impl PgsGroup {
    fn push(&mut self, mut buf: gst::Buffer) -> Option<gst::Buffer> {
        if buf.flags().contains(gst::BufferFlags::DISCONT) {
            *self = Self::default();
        }
        if buf.size() == 0 {
            return None;
        }
        let mut tag = [0];
        let new_composition = self
            .partial
            .as_ref()
            .is_some_and(|head| self.next == head.size())
            && buf.copy_to_slice(0, &mut tag).is_ok()
            && tag[0] == 0x16;
        if new_composition {
            *self = Self::default();
        }
        if let Some(mut head) = self.partial.take() {
            head.append(buf);
            buf = head;
        }
        let mut at = std::mem::take(&mut self.next);
        let size = buf.size();
        let mut header = [0u8; 3];
        while at + 3 <= size {
            if buf.copy_to_slice(at, &mut header).is_err() {
                return Some(buf);
            }
            if at == 0 && header[0] != 0x16 {
                return Some(buf);
            }
            let len = usize::from(u16::from_be_bytes([header[1], header[2]]));
            if at + 3 + len > size {
                break;
            }
            if header[0] == 0x80 {
                return Some(buf);
            }
            at += 3 + len;
        }
        if size > 32 * 1024 * 1024 {
            return Some(buf);
        }
        self.next = at;
        self.partial = Some(buf);
        None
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
                match info.event().map(|e| e.view()) {
                    Some(gst::EventView::FlushStart(event)) => {
                        if let Ok(mut state) = signal.state.lock() {
                            state.video_seek = Some(event.seqnum());
                        }
                    }
                    Some(gst::EventView::Segment(_)) => signal.wait(),
                    _ => {}
                }
                gst::PadProbeReturn::Ok
            });
            let layout = layout.clone();
            let group = Mutex::new(PgsGroup::default());
            pad.add_probe(events | gst::PadProbeType::BUFFER, move |pad, info| {
                let segment = || {
                    pad.sticky_event::<gst::event::Segment>(0)
                        .map(|event| event.seqnum())
                };
                match info.event().map(|e| e.type_()) {
                    Some(gst::EventType::FlushStart) => {
                        ready.text_ready(None);
                        *group.lock().unwrap() = PgsGroup::default();
                    }
                    Some(gst::EventType::Caps | gst::EventType::Segment) => {
                        *group.lock().unwrap() = PgsGroup::default();
                    }
                    Some(gst::EventType::Gap | gst::EventType::Eos) => ready.text_ready(segment()),
                    None => {
                        if let Some(buf) = info.take_buffer() {
                            let Some(buf) = layout.prepare(pad, buf, plain, &group) else {
                                return gst::PadProbeReturn::Handled;
                            };
                            info.data = Some(gst::PadProbeData::Buffer(buf));
                        }
                        // 等上游完成本次推送，让渲染器收到字幕后再放行第一帧。
                        if !plain && let Some(peer) = pad.peer() {
                            let done = ready.clone();
                            let sequence = segment();
                            peer.add_probe(gst::PadProbeType::IDLE, move |_, _| {
                                done.text_ready(sequence);
                                gst::PadProbeReturn::Remove
                            });
                        } else {
                            ready.text_ready(segment());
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

    pub fn set_bounds(&self, bounds: Bounds) -> bool {
        std::mem::replace(&mut *self.bounds.lock().unwrap(), bounds) != bounds
    }

    fn prepare(
        &self,
        pad: &gst::Pad,
        mut buf: gst::Buffer,
        plain: bool,
        group: &Mutex<PgsGroup>,
    ) -> Option<gst::Buffer> {
        let delay = self.delay.load(Ordering::Relaxed);
        // subtitleoverlay 只为带解析器的字幕设置偏移。直连渲染器的轨道
        // 没有这个偏移，需在进入渲染器前应用当前延迟。
        let delay = if delay != 0 && pad.peer().is_some_and(|p| p.offset() == 0) {
            delay
        } else {
            0
        };
        if plain && delay == 0 {
            return Some(buf);
        }
        let Some(caps) = pad.current_caps() else {
            return Some(buf);
        };
        let Some(caps) = caps.structure(0) else {
            return Some(buf);
        };
        if caps.name() == "subpicture/x-pgs" {
            buf = group.lock().unwrap().push(buf)?;
        }
        let start = match caps.name().as_str() {
            "subpicture/x-dvd" | "subpicture/x-pgs" => pad
                .sticky_event::<gst::event::Segment>(0)
                .and_then(|event| event.segment().downcast_ref::<gst::ClockTime>()?.start())
                .unwrap_or(gst::ClockTime::ZERO),
            _ => gst::ClockTime::ZERO,
        };
        clip(&mut buf, start, caps.name() == "subpicture/x-dvd", delay);
        let bounds = *self.bounds.lock().unwrap();
        if !plain && let Some(adjusted) = adjust(&buf, caps, bounds) {
            buf = adjusted;
        }
        Some(buf)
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

fn adjust(buf: &gst::BufferRef, caps: &gst::StructureRef, bounds: Bounds) -> Option<gst::Buffer> {
    let codec = caps.get::<gst::Buffer>("codec_data").ok();
    let bytes = codec.as_ref().and_then(|value| value.map_readable().ok());
    let header = bytes
        .as_ref()
        .and_then(|value| std::str::from_utf8(value).ok());
    let data = buf.map_readable().ok()?;
    let adjusted = match caps.name().as_str() {
        "subpicture/x-pgs" => pgs(&data, bounds)?,
        "subpicture/x-dvd" => {
            let canvas = header
                .and_then(|text| text.lines().find_map(|line| line.strip_prefix("size:")))
                .and_then(|size| size.trim().split_once('x')?.1.parse().ok())
                .unwrap_or(bounds.height);
            dvd(&data, canvas, bounds)?
        }
        _ if bounds.bottom > 0. => {
            dialogue(std::str::from_utf8(&data).ok()?, header?, bounds.bottom)?
        }
        _ => return None,
    };
    let mut new = gst::Buffer::from_mut_slice(adjusted);
    buf.copy_into(new.make_mut(), gst::BUFFER_COPY_METADATA, ..)
        .ok()?;
    Some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previous_gap_cannot_release_the_first_video_frame_after_a_seek() {
        gst::init().unwrap();
        let mut state = PrerollState::default();
        assert!(state.waiting());
        let previous = gst::Seqnum::next();
        state.text_ready = Some(previous);
        assert!(!state.waiting());
        let seek = gst::Seqnum::next();
        state.video_seek = Some(seek);
        state.text_ready = Some(previous);
        assert!(state.waiting());
        state.text_ready = Some(seek);
        assert!(!state.waiting());
    }

    #[test]
    fn split_display_set_keeps_start_time_and_moves_the_window_with_the_object() {
        gst::init().unwrap();
        let layout = Placement::default();
        layout.set_bounds(Bounds {
            width: 720,
            height: 480,
            top: 0.,
            bottom: 0.2,
        });
        let pad = gst::Pad::new(gst::PadDirection::Sink);
        pad.set_active(true).unwrap();
        let caps = gst::Caps::builder("subpicture/x-pgs").build();
        pad.store_sticky_event(&gst::event::Caps::new(&caps))
            .unwrap();
        let packet = [
            0x16, 0, 19, 2, 208, 1, 224, 16, 0, 0, 128, 0, 0, 1, 0, 0, 0, 0, 0, 144, 1, 146, 0x17,
            0, 10, 1, 0, 0, 144, 1, 146, 0, 180, 0, 64, 0x15, 0, 11, 0, 0, 0, 192, 0, 0, 4, 0, 180,
            0, 64, 0x80, 0, 0,
        ];
        let mut expected = packet;
        for at in [20, 29] {
            expected[at..at + 2].copy_from_slice(&320u16.to_be_bytes());
        }
        for split in 1..packet.len() {
            let pending = Mutex::new(PgsGroup::default());
            let mut first = gst::Buffer::from_slice(packet[..split].to_vec());
            first.make_mut().set_pts(gst::ClockTime::SECOND);
            assert!(layout.prepare(&pad, first, false, &pending).is_none());
            assert!(
                layout
                    .prepare(&pad, gst::Buffer::new(), false, &pending)
                    .is_none()
            );
            let last = gst::Buffer::from_slice(packet[split..].to_vec());
            let out = layout.prepare(&pad, last, false, &pending).unwrap();
            assert_eq!(out.pts(), Some(gst::ClockTime::SECOND));
            assert_eq!(out.map_readable().unwrap().as_slice(), expected);
        }
    }

    #[test]
    fn new_composition_after_missing_end_keeps_its_own_time() {
        gst::init().unwrap();
        let mut group = PgsGroup::default();
        let mut first =
            gst::Buffer::from_slice([0x16, 0, 11, 2, 208, 1, 224, 16, 0, 0, 128, 0, 0, 0]);
        first.make_mut().set_pts(gst::ClockTime::SECOND);
        assert!(group.push(first).is_none());
        let clear = [
            0x16, 0, 11, 2, 208, 1, 224, 16, 0, 1, 0, 0, 0, 0, 0x80, 0, 0,
        ];
        let mut next = gst::Buffer::from_slice(clear);
        next.make_mut().set_pts(gst::ClockTime::from_seconds(4));
        let out = group.push(next).unwrap();
        assert_eq!(out.pts(), Some(gst::ClockTime::from_seconds(4)));
        assert_eq!(out.map_readable().unwrap().as_slice(), clear);
    }

    #[test]
    fn dvd_without_codec_data_uses_visible_video_rows() {
        gst::init().unwrap();
        let packet = gst::Buffer::from_slice([
            0, 22, 0, 4, 0, 0, 0, 16, 5, 0, 0, 0, 0x19, 0x21, 0xd1, 0xff, 1, 7, 0, 16, 2, 0xff,
        ]);
        let bounds = Bounds {
            width: 720,
            height: 480,
            top: 0.125,
            bottom: 0.125,
        };
        let caps = gst::Structure::builder("subpicture/x-dvd").build();
        let output = adjust(&packet, &caps, bounds).unwrap();
        let data = output.map_readable().unwrap();
        assert_eq!(&data[12..15], &[0x16, 0x41, 0xa3]);
    }
}
