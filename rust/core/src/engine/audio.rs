use anyhow::{Context, Result};
use gst::prelude::*;
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

#[derive(Default)]
pub(super) struct Gain(Arc<AtomicU32>);

pub(super) fn gain(percent: u32) -> f32 {
    if percent == 0 {
        return 0.;
    }
    (percent as f32 / 100.).powi(3).max(1. / 128.)
}

fn amplify(sample: f32, gain: f32) -> f32 {
    let level = sample.clamp(-1., 1.) * gain;
    if gain <= 1. || level.abs() <= 0.8 {
        return level;
    }
    (0.8 + 0.2 * ((level.abs() - 0.8) / 0.2).tanh()).copysign(level)
}

impl Gain {
    pub fn set(&self, percent: u32) {
        self.0.store(percent, Ordering::Relaxed);
    }

    pub fn attach(pipeline: &gst::Element) -> Option<Self> {
        if let Ok(tempo) = gst::ElementFactory::make("scaletempo").build() {
            pipeline.set_property("audio-filter", tempo);
        }
        let gain = Self::default();
        match gain.sink() {
            Ok(sink) => {
                pipeline.set_property("audio-sink", sink);
                Some(gain)
            }
            Err(err) => {
                eprintln!("无法安装音频滤镜，改用系统音量控制 {err}");
                None
            }
        }
    }

    // 音量在播放队列之后生效，避免调节后仍然输出已缓存的旧音量。
    fn sink(&self) -> Result<gst::Bin> {
        let sink_name = if cfg!(test) {
            "fakesink"
        } else {
            "autoaudiosink"
        };
        let output = gst::ElementFactory::make(sink_name)
            .property("sync", true)
            .build()?;
        let bin = gst::Bin::new();
        let filter = self.filter()?;
        bin.add_many([filter.upcast_ref::<gst::Element>(), &output])?;
        filter.link(&output)?;
        let pad = filter.static_pad("sink").context("缺少音频滤镜端口")?;
        bin.add_pad(&gst::GhostPad::with_target(&pad)?)?;
        Ok(bin)
    }

    fn filter(&self) -> Result<gst::Bin> {
        let filter = gst::parse::bin_from_description(
            "audioconvert ! audio/x-raw,format=F32LE,layout=interleaved ! audioconvert name=output",
            true,
        )?;
        let pad = filter
            .by_name("output")
            .and_then(|e| e.static_pad("sink"))
            .context("缺少音频输入端口")?;
        let volume = self.0.clone();
        pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
            let factor = gain(volume.load(Ordering::Relaxed));
            if factor == 1. {
                return gst::PadProbeReturn::Ok;
            }
            let Some(buffer) = info.buffer_mut() else {
                return gst::PadProbeReturn::Ok;
            };
            let Ok(mut bytes) = buffer.make_mut().map_writable() else {
                return gst::PadProbeReturn::Drop;
            };
            if factor == 0. {
                bytes.fill(0);
            } else {
                for sample in bytes.as_chunks_mut::<4>().0 {
                    *sample = amplify(f32::from_le_bytes(*sample), factor).to_le_bytes();
                }
            }
            gst::PadProbeReturn::Ok
        })
        .context("无法安装音量控制")?;
        Ok(filter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gain_is_symmetric_monotone_and_limited() {
        assert_eq!(gain(0), 0.);
        assert_eq!(gain(1), 1. / 128.);
        assert_eq!(gain(80), 0.8f32.powi(3));
        for volume in 0..=150 {
            let factor = gain(volume);
            let mut prev = 0.;
            for n in 0..=1024 {
                let x = n as f32 / 1024.;
                let y = amplify(x, factor);
                assert_eq!(y, -amplify(-x, factor));
                assert!((prev..=1.).contains(&y));
                prev = y;
            }
        }
    }

    #[test]
    fn actual_filter_applies_live_volume_and_soft_limits_peaks() {
        gst::init().unwrap();
        let input = gst_app::AppSrc::builder()
            .caps(
                &gst::Caps::builder("audio/x-raw")
                    .field("format", "F32LE")
                    .field("layout", "interleaved")
                    .field("rate", 48000)
                    .field("channels", 1)
                    .build(),
            )
            .format(gst::Format::Time)
            .build();
        let level = Gain::default();
        let filter = level.filter().unwrap();
        let output = gst_app::AppSink::builder().sync(false).build();
        let pipeline = gst::Pipeline::new();
        let elements: [&gst::Element; 3] =
            [input.upcast_ref(), filter.upcast_ref(), output.upcast_ref()];
        pipeline.add_many(elements).unwrap();
        gst::Element::link_many(elements).unwrap();
        pipeline.set_state(gst::State::Playing).unwrap();
        for (percent, expected) in [
            (0, 0.),
            (5, 0.5 / 128.),
            (100, 0.5),
            (125, 0.8 + 0.2 * (0.1765625f32 / 0.2).tanh()),
        ] {
            level.set(percent);
            input
                .push_buffer(gst::Buffer::from_mut_slice(0.5f32.to_le_bytes()))
                .unwrap();
            let sample = output
                .try_pull_sample(gst::ClockTime::from_seconds(2))
                .unwrap();
            let bytes = sample.buffer().unwrap().map_readable().unwrap();
            let value = f32::from_le_bytes(bytes.as_slice().try_into().unwrap());
            assert!((value - expected).abs() < 1e-6, "{percent}%: {value}");
        }
        pipeline.set_state(gst::State::Null).unwrap();
    }
}
