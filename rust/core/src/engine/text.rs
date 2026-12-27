use super::Session;
use crate::subtitle::placement::Bounds;
use gst::prelude::*;

#[derive(PartialEq)]
pub(super) struct TextLayout {
    font: i32,
    xpad: i32,
    ypad: i32,
    bounds: Bounds,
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
            bounds: Bounds {
                width: pic.width as u16,
                height: pic.height as u16,
                top: ((th - h) * 0.5 / th).clamp(0., 1.) as f32,
                bottom: (((th - h) * 0.5 + covered) / th).clamp(0., 1.) as f32,
            },
            track: (!lib.hide_subs).then(|| self.selected("text")),
            delay,
        };
        if self.text_layout.as_ref() == Some(&layout) {
            return;
        }
        if self.paused && self.pipeline.state(gst::ClockTime::ZERO).1 != gst::State::Paused {
            return;
        }
        let renderer = self.pipeline.downcast_ref::<gst::Bin>().and_then(|bin| {
            bin.iterate_recurse().into_iter().flatten().find(|e| {
                e.factory().is_some_and(|f| {
                    matches!(f.name().as_str(), "textoverlay" | "assrender" | "dvdspu")
                })
            })
        });
        let overlay = renderer
            .as_ref()
            .filter(|e| e.factory().is_some_and(|f| f.name() == "textoverlay"));
        if let Some(text) = overlay {
            text.set_property("wait-text", true);
            text.set_property("auto-resize", false);
            text.set_property("font-desc", format!("Sans Semi-Bold {}px", layout.font));
            text.set_property("xpad", layout.xpad);
            text.set_property("ypad", layout.ypad);
        }
        let bitmap = renderer
            .as_ref()
            .and_then(|e| e.factory())
            .is_some_and(|f| f.name() == "dvdspu");
        let bounds = if bitmap {
            layout.bounds
        } else {
            Bounds {
                bottom: layout.bounds.bottom,
                ..Bounds::default()
            }
        };
        let shifted = self.placement.set_bounds(bounds);
        let retimed = self
            .text_layout
            .as_ref()
            .is_some_and(|old| old.delay != layout.delay);
        let changed_track = self
            .text_layout
            .as_ref()
            .is_some_and(|old| old.track != layout.track);
        // assrender 和 dvdspu 会缓存已解码的字幕，分段刷新让插件重新排版。
        let refresh = renderer.is_some()
            && layout.track.is_some_and(|id| id >= 0)
            && (retimed || (shifted && overlay.is_none()));
        if (refresh || self.paused && (changed_track || overlay.is_some()))
            && let Err(error) = self.seek(self.position, lib.rate())
        {
            eprintln!("刷新字幕失败 {error}");
        }
        self.text_layout = Some(layout);
    }
}
