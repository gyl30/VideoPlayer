use super::{Canvas, Player};
use crate::engine::Session;

impl Canvas {
    pub(super) fn info(&self, p: &Player, s: &Session, width: f64) {
        if !p.has_video() {
            return;
        }
        let details = &s.details;
        let container = if details.container.eq_ignore_ascii_case("matroska")
            && s.path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("webm"))
        {
            "WEBM".to_owned()
        } else {
            details.container.clone()
        };
        let mut media = vec![container];
        if s.duration > 0. {
            media.push(p.state.duration.clone());
        }
        let mut video = vec![details.video.clone()];
        if let Some(pic) = &s.picture {
            video.push(format!("{} × {}", pic.width, pic.height));
            if let Some(fps) = details.fps {
                video.push(format!(
                    "{} fps",
                    format!("{fps:.2}")
                        .trim_end_matches('0')
                        .trim_end_matches('.')
                ));
            }
            if let Some(hdr) = details.hdr {
                video.push(hdr.into());
            }
            video.push(details.decoder.clone());
        }
        let mut audio = vec![details.audio.clone()];
        if let Some(rate) = details.rate {
            audio.push(format!("{rate} Hz"));
        }
        if let Some(channels) = details.channels {
            audio.push(format!("{channels} 声道"));
        }
        let rows = [
            ("文件", vec![p.state.title.clone()]),
            ("媒体", media),
            ("视频", video),
            ("音频", audio),
            ("状态", vec![p.state.rate.clone()]),
        ]
        .into_iter()
        .filter_map(|(name, mut fields)| {
            fields.retain(|field| !field.is_empty());
            (!fields.is_empty()).then(|| (name, fields.join(" · ")))
        })
        .collect::<Vec<_>>();
        let max_width = (width - 24.).clamp(1., 460.);
        let w = rows
            .iter()
            .map(|(_, value)| {
                value
                    .chars()
                    .map(|ch| if ch.is_ascii() { 8. } else { 14. })
                    .sum::<f64>()
                    + 67.
            })
            .fold(160., f64::max)
            .min(max_width);
        self.block(12., 12., w, 24. + rows.len() as f64 * 20., 0x1f1f1f);
        for (i, (name, value)) in rows.iter().enumerate() {
            let y = 34. + i as f64 * 20.;
            self.text(name, 26., y, 36., 13., p.state.colors().accent);
            self.text(value, 65., y, w - 67., 13., 0xf2f2f2);
        }
    }
}
