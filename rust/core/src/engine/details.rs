use super::Session;
use gst::prelude::*;

#[derive(Default, Debug)]
pub(crate) struct Details {
    pub container: String,
    pub video: String,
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
            tag.get().clone_into(&mut self.video);
        }
        if let Some(tag) = tags.get::<gst::tags::AudioCodec>() {
            tag.get().clone_into(&mut self.audio);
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
            codec.get().clone_into(&mut self.details.audio);
        }
    }
}
