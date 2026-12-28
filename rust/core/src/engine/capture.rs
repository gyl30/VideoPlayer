use super::{Orientation, Picture, Session};
use anyhow::{Context, Result};
use gst::{meta::CustomMeta, prelude::*};
use std::{
    path::PathBuf,
    sync::{Arc, Once},
};

const META: &str = "VideoPlayerOriginalFrame";

pub(super) fn preserve_originals(pipeline: &gst::Element) {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| CustomMeta::register_simple(META));
    pipeline.connect("element-setup", false, |args| {
        let element = args[1].get::<gst::Element>().ok()?;
        if element.factory()?.name() == "subtitleoverlay" {
            let pad = element.static_pad("video_sink")?;
            pad.add_probe(gst::PadProbeType::BUFFER, |pad, info| {
                if let (Some(caps), Some(buffer)) = (pad.current_caps(), info.buffer_mut()) {
                    // 先保留原缓冲区，再为字幕合成建立可写副本。元数据随帧通过后续色彩转换。
                    let sample = gst::Sample::builder().buffer(buffer).caps(&caps).build();
                    if let Ok(mut meta) = CustomMeta::add(buffer.make_mut(), META) {
                        meta.mut_structure().set("original", sample);
                    }
                }
                gst::PadProbeReturn::Ok
            });
        }
        None
    });
}

#[derive(Clone)]
pub(super) struct Original {
    sample: gst::Sample,
    caps: gst::Caps,
    orientation: Option<Orientation>,
}

impl Original {
    pub fn from_sample(sample: &gst::Sample, orientation: Option<Orientation>) -> Option<Self> {
        let meta = CustomMeta::from_buffer(sample.buffer()?, META).ok()?;
        Some(Self {
            sample: meta.structure().get("original").ok()?,
            caps: sample.caps_owned()?,
            orientation,
        })
    }

    fn picture(&self) -> Result<Picture> {
        let converted =
            gst_video::convert_sample(&self.sample, &self.caps, gst::ClockTime::from_seconds(2))?;
        let (mut picture, _, _) = Picture::from_sample(&converted).context("无法读取视频原帧")?;
        if let Some(method) = self.orientation {
            picture.orient(method);
        }
        Ok(picture)
    }
}

pub(crate) struct Capture {
    pub media: PathBuf,
    pub sideways: bool,
    picture: Arc<Picture>,
    original: Option<Original>,
}

impl Session {
    pub fn capture(&self) -> Option<Capture> {
        Some(Capture {
            media: self.path.clone(),
            sideways: self.details.sideways,
            picture: self.picture.clone()?,
            original: self.original.clone(),
        })
    }
}

impl Capture {
    pub fn picture(self) -> Result<Arc<Picture>> {
        match self.original {
            Some(frame) => frame.picture().map(Arc::new),
            None => Ok(self.picture),
        }
    }
}
