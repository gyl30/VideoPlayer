use super::Session;
use gst::prelude::*;

pub(super) fn codec_name(tag: &str) -> String {
    match tag {
        "MPEG-4 AAC" | "MPEG-2 AAC" => "AAC".into(),
        "AC-3 (ATSC A/52)" | "AC-3" => "AC3".into(),
        "E-AC-3 (ATSC A/52B)" | "E-AC-3" => "EAC3".into(),
        "MPEG-1 Layer 3 (MP3)" => "MP3".into(),
        _ => tag.to_uppercase(),
    }
}

#[derive(Default, Debug)]
pub(crate) struct Details {
    pub container: String,
    pub video: String,
    pub dimensions: Option<(i32, i32)>,
    pub sideways: bool,
    pub decoder: String,
    pub audio: String,
    pub rate: Option<i32>,
    pub channels: Option<i32>,
    pub hdr: Option<&'static str>,
    pub fps: Option<f64>,
}

impl Details {
    pub(super) fn tags(&mut self, tags: &gst::TagListRef) {
        if let Some(tag) = tags.get::<gst::tags::ContainerFormat>() {
            tag.get().clone_into(&mut self.container);
        }
        if let Some(tag) = tags.get::<gst::tags::VideoCodec>() {
            self.video = match tag.get().split_whitespace().next().unwrap_or_default() {
                codec @ ("VP8" | "VP9" | "AV1") => codec.to_owned(),
                "H.264" => "H264".into(),
                "H.265" => "HEVC".into(),
                _ => tag.get().to_uppercase(),
            };
        }
        if let Some(tag) = tags.get::<gst::tags::AudioCodec>() {
            self.audio = codec_name(tag.get());
        }
    }
}

impl Session {
    pub(super) fn audio_format(&self, index: i32) -> (Option<i32>, Option<i32>) {
        let caps = self
            .pipeline
            .emit_by_name::<Option<gst::Pad>>("get-audio-pad", &[&index])
            .and_then(|pad| pad.current_caps());
        let field = |name: &str| caps.as_ref()?.structure(0)?.get::<i32>(name).ok();
        (field("rate"), field("channels"))
    }

    pub(super) fn audio_details(&mut self, index: i32) {
        if index < 0 {
            return;
        }
        (self.details.rate, self.details.channels) = self.audio_format(index);
        if let Some(tags) = self
            .pipeline
            .emit_by_name::<Option<gst::TagList>>("get-audio-tags", &[&index])
            && let Some(codec) = tags.get::<gst::tags::AudioCodec>()
        {
            self.details.audio = codec_name(codec.get());
        }
    }
}
