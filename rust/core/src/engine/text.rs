use super::Session;
use gst::prelude::*;

#[derive(PartialEq)]
pub(super) struct TextLayout {
    font: i32,
    xpad: i32,
    ypad: i32,
    track: Option<i32>,
    delay: i32,
}

impl Session {
    pub fn layout_text(
        &mut self,
        viewport: (f64, f64),
        display: (f64, f64),
        covered: f64,
        delay: i32,
        lib: &super::Library,
    ) {
        let Some(pic) = &self.picture else { return };
        if !self.ready {
            return;
        }
        let (w, h) = viewport;
        let (tw, th) = display;
        let scale = pic.height as f64 / th;
        let layout = TextLayout {
            font: ((h.min(w * 9. / 16.) * 0.05).max(16.) * scale)
                .round()
                .clamp(4., 512.) as i32,
            xpad: ((tw - w * 0.9).max(0.) / tw * pic.width as f64 * 0.5).round() as i32,
            ypad: (((th - h) * 0.5 + covered + h * 0.04) * scale)
                .round()
                .clamp(0., pic.height as f64 * 0.9) as i32,
            track: (!lib.hide_subs).then(|| self.selected("text")),
            delay,
        };
        if self.text_layout.as_ref() == Some(&layout) {
            return;
        }
        if self.paused && self.pipeline.state(gst::ClockTime::ZERO).1 != gst::State::Paused {
            return;
        }
        let changed_track = self
            .text_layout
            .as_ref()
            .is_some_and(|old| old.track != layout.track || old.delay != layout.delay);
        let overlay = self.pipeline.downcast_ref::<gst::Bin>().and_then(|bin| {
            bin.iterate_recurse()
                .into_iter()
                .flatten()
                .find(|e| e.factory().is_some_and(|f| f.name() == "textoverlay"))
        });
        if let Some(text) = &overlay {
            text.set_property("wait-text", true);
            text.set_property("auto-resize", false);
            text.set_property("font-desc", format!("Sans Semi-Bold {}px", layout.font));
            text.set_property("xpad", layout.xpad);
            text.set_property("ypad", layout.ypad);
        }
        if self.paused
            && (changed_track || overlay.is_some())
            && let Err(error) = self.seek(self.position, lib.rate())
        {
            eprintln!("刷新字幕失败 {error}");
        }
        self.text_layout = Some(layout);
    }
}
