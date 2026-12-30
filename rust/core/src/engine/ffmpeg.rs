mod source;

use super::{Session, details::Details};
use player_ffmpeg::playback::Playback;
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

#[derive(Default)]
pub(super) enum Route {
    #[default]
    System,
    Opening(mpsc::Receiver<Option<Playback>>, Cancel),
    Playing(Cancel),
}

#[derive(Default)]
pub(super) struct Cancel(Arc<AtomicBool>);

impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

impl Route {
    pub fn probe(path: &Path) -> Self {
        let (tx, rx) = mpsc::sync_channel(1);
        let cancel = Cancel::default();
        let stop = cancel.0.clone();
        let path = path.to_owned();
        std::thread::spawn(move || {
            let _ = tx.send(Playback::open(&path, stop).ok());
        });
        Self::Opening(rx, cancel)
    }

    pub fn opening(&self) -> bool {
        matches!(self, Self::Opening(..))
    }
    pub fn playing(&self) -> bool {
        matches!(self, Self::Playing(..))
    }
    pub fn cancel(&self) {
        if let Self::Playing(stop) = self {
            stop.0.store(true, Ordering::Relaxed);
        }
    }
}

impl Session {
    pub(super) fn prepare_input(&mut self) -> anyhow::Result<()> {
        let Route::Opening(rx, _) = &self.route else {
            return Ok(());
        };
        let input = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Ok(streams) => streams,
            Err(_) => None,
        };
        let Route::Opening(_, cancel) = std::mem::take(&mut self.route) else {
            unreachable!()
        };
        if let Some(streams) = input {
            let mut details = describe(&streams, self.details.bytes);
            let duration = streams.duration;
            if let Ok(info) = source::install(&self.pipeline, streams) {
                details.set_color(&info);
                self.duration = duration as f64 / 1e9;
                self.details = details;
                self.route = Route::Playing(cancel);
            }
        }
        self.pause(self.paused)
    }
}

fn describe(streams: &Playback, bytes: u64) -> Details {
    let v = &streams.video;
    let mut details = Details {
        bytes,
        video: v.codec.to_uppercase(),
        decoder: "FFmpeg 软件解码".into(),
        container: streams.container.clone(),
        ..Default::default()
    };
    if let Some(a) = &streams.audio {
        details.audio = a.codec.to_uppercase();
        details.rate = Some(a.format.rate as i32);
        details.channels = Some(a.format.channels as i32);
    }
    details
}

// playbin 把上行 seek 交给一条流，通常由解复用器同步其余流。
// 这里各流独立读取，需把同一个事件送到所有源端口。
pub(super) fn seek(pipeline: &gst::Element, event: gst::Event) -> anyhow::Result<()> {
    use anyhow::{Context, ensure};
    use gst::prelude::*;
    let source = pipeline
        .property::<Option<gst::Element>>("source")
        .context("媒体源未就绪")?;
    let pads = source.src_pads();
    ensure!(!pads.is_empty(), "没有可定位的流");
    for pad in pads {
        ensure!(pad.send_event(event.clone()), "无法定位 {} 流", pad.name());
    }
    Ok(())
}
