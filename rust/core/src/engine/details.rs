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
    pub bytes: u64,
    pub color: String,
    pub stats: Statistics,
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

/// 只在媒体信息可见时采样。管线会随切轨重建，不能长期持有队列元素。
#[derive(Default, Debug)]
pub(crate) struct Statistics {
    pub dropped: u64,
    pub presented: u64,
    pub video: Option<(u32, u32)>,
    pub audio: Option<(u32, u32)>,
    updated: Option<std::time::Instant>,
}

impl Session {
    pub(crate) fn refresh_statistics(&mut self) -> bool {
        let stats = &mut self.details.stats;
        if stats
            .updated
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(250))
        {
            return false;
        }
        let counters = self.sink.property::<gst::Structure>("stats");
        stats.dropped = counters.get("dropped").unwrap_or(0);
        stats.updated = Some(std::time::Instant::now());
        stats.video = None;
        stats.audio = None;
        let Some(bin) = self.pipeline.downcast_ref::<gst::Bin>() else {
            return true;
        };
        for element in bin.iterate_recurse().into_iter().flatten() {
            if !element.factory().is_some_and(|f| f.name() == "queue") {
                continue;
            }
            let Some(caps) = element.static_pad("src").and_then(|pad| pad.current_caps()) else {
                continue;
            };
            let Some(format) = caps.structure(0) else {
                continue;
            };
            let queue = match format.name().as_str() {
                "video/x-raw" => &mut stats.video,
                "audio/x-raw" => &mut stats.audio,
                _ => continue,
            };
            let capacity = element.property::<u32>("max-size-buffers");
            if capacity > 0 {
                *queue = Some((element.property("current-level-buffers"), capacity));
            }
        }
        true
    }

    pub(super) fn decoder_details(&mut self) {
        let Some(decoder) = super::decoder::active(&self.pipeline) else {
            return;
        };
        self.details.decoder = if decoder
            .factory()
            .is_some_and(|f| f.has_type(gst::ElementFactoryType::HARDWARE))
        {
            "硬件解码"
        } else {
            "软件解码"
        }
        .into();
        // appsink 已经转成 BGRA，原始色彩和像素格式要从解码器输出读取。
        let Some(info) = decoder
            .static_pad("src")
            .and_then(|pad| pad.current_caps())
            .and_then(|caps| gst_video::VideoInfo::from_caps(&caps).ok())
        else {
            return;
        };
        self.details.set_color(&info);
    }
}

impl Details {
    pub(super) fn set_color(&mut self, info: &gst_video::VideoInfo) {
        let color = info.colorimetry();
        let matrix = match color.matrix() {
            gst_video::VideoColorMatrix::Bt709 => "BT.709",
            gst_video::VideoColorMatrix::Bt2020 => "BT.2020",
            gst_video::VideoColorMatrix::Bt601 => "BT.601",
            _ => "",
        };
        let range = match color.range() {
            gst_video::VideoColorRange::Range0_255 => "全范围",
            gst_video::VideoColorRange::Range16_235 => "有限范围",
            _ => "",
        };
        let pixel = match info.format() {
            gst_video::VideoFormat::I420 => "yuv420p".to_owned(),
            format => format.to_str().to_ascii_lowercase(),
        };
        self.color = [matrix, range, &pixel]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
    }
}
