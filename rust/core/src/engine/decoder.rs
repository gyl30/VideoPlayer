use gst::{ElementFactory, ElementFactoryType as Type, glib::ValueArray, prelude::*};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Decode {
    PreferHardware,
    Ffmpeg,
    Software,
    Preview,
    Timeline,
}

impl Decode {
    pub(super) fn is_reader(self) -> bool {
        matches!(self, Self::Preview | Self::Timeline)
    }
}

fn video(factory: &ElementFactory) -> bool {
    factory.has_type(Type::DECODER | Type::MEDIA_VIDEO)
}

// 只替换解码器所在的槽位，保持解析器、解复用器及同类解码器的原始优先级。
fn prefer_hardware(factories: &mut ValueArray) {
    let (slots, mut decoders): (Vec<_>, Vec<_>) = factories
        .iter()
        .enumerate()
        .filter_map(|(i, value)| {
            let factory = value.get::<ElementFactory>().ok()?;
            video(&factory).then_some((i, factory))
        })
        .unzip();
    decoders.sort_by_key(|f| !f.has_type(Type::HARDWARE));
    for (i, decoder) in slots.into_iter().zip(decoders) {
        factories[i] = decoder.to_value();
    }
}

pub(super) fn configure(pipeline: &gst::Element, mode: Decode) {
    super::set_flag(
        pipeline,
        "force-sw-decoders",
        mode != Decode::PreferHardware,
    );
    if mode == Decode::Preview {
        pipeline.connect("element-setup", false, |args| {
            let element = args[1].get::<gst::Element>().ok()?;
            // 预览只取一个关键帧，帧级并行会在每次跳转时预解码后续画面。
            if element.factory().is_some_and(|f| f.name() == "avdec_h264")
                && element.has_property_with_type("max-threads", i32::static_type())
            {
                element.set_property("max-threads", 1i32);
            }
            None
        });
    }
    if mode != Decode::PreferHardware {
        return;
    }
    pipeline.connect("element-setup", false, |args| {
        let element = args[1].get::<gst::Element>().ok()?;
        if element.factory().is_some_and(|f| f.name() == "decodebin") {
            element.connect("autoplug-sort", false, |args| {
                let mut factories = args[3]
                    .get::<ValueArray>()
                    .expect("autoplug-sort factories");
                prefer_hardware(&mut factories);
                Some(factories.into())
            });
        }
        None
    });
}

pub(super) fn hardware_error(message: &gst::MessageRef) -> bool {
    message
        .src()
        .and_then(|src| src.downcast_ref::<gst::Element>())
        .and_then(|element| element.factory())
        .is_some_and(|factory| video(&factory) && factory.has_type(Type::HARDWARE))
}

pub(super) fn active(pipeline: &gst::Element) -> Option<gst::Element> {
    let bin = pipeline.downcast_ref::<gst::Bin>()?;
    bin.iterate_recurse()
        .into_iter()
        .flatten()
        .find(|e| e.factory().is_some_and(|f| video(&f)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Player};

    #[test]
    #[ignore = "需要 VP_HW_VIDEO 和可用的硬件解码器"]
    fn hardware_then_software() {
        let dir = tempfile::tempdir().unwrap();
        let path = std::env::var_os("VP_HW_VIDEO").unwrap().into();
        let mut library = crate::library::Library::default();
        assert!(!library.hardware);
        library.hardware = true;
        library.save(dir.path()).unwrap();
        let mut p = Player::create("decoder_check", dir.path().into(), vec![path]);
        let wait = |p: &mut Player, hardware: bool| {
            let start = std::time::Instant::now();
            loop {
                p.tick();
                let s = p.session.as_ref().unwrap();
                if s.ready
                    && let Some(pic) = &s.picture
                    && let Some(decoder) = active(&s.pipeline).and_then(|e| e.factory())
                    && decoder.has_type(Type::HARDWARE) == hardware
                {
                    eprintln!(
                        "decoder={} frame={}x{} position={}",
                        decoder.name(),
                        pic.width,
                        pic.height,
                        s.position
                    );
                    break;
                }
                assert!(start.elapsed().as_secs() < 10, "{:?}", s.details);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        wait(&mut p, true);
        let session = p.session.as_mut().unwrap();
        let multi_audio = session.tracks("audio").len() > 1;
        if multi_audio {
            session.request_track("audio", 1);
        }
        p.dispatch(Action::Toggle);
        p.dispatch(Action::Seek(0.5));
        p.tick();
        if multi_audio {
            assert_eq!(p.session.as_ref().unwrap().selected("audio"), 1);
        }
        let (before, duration) = p.times();
        assert!(duration > 0. && (before - duration / 2.).abs() < 0.1);
        // 模拟硬解器在播放中报告错误。后续会话仍须真实解码同一文件。
        let session = p.session.as_ref().unwrap();
        let error = |element: &gst::Element| {
            gst::message::Error::builder(gst::StreamError::Decode, "test decode failure")
                .src(element)
                .build()
        };
        let audio = session.pipeline.property::<gst::Element>("audio-sink");
        assert!(!hardware_error(&error(&audio)));
        let decoder = active(&session.pipeline).unwrap();
        session.bus.post(error(&decoder)).unwrap();
        wait(&mut p, false);
        assert!(p.state().paused && p.lib.hardware);
        if multi_audio {
            assert_eq!(p.session.as_ref().unwrap().selected("audio"), 1);
        }
        assert!((p.times().0 - before).abs() < 0.1);
        assert!(
            !p.session
                .as_mut()
                .unwrap()
                .retry_software(&p.lib, &p.opts)
                .unwrap()
        );
    }
}
