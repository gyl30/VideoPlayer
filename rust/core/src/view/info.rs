use super::{Canvas, Player, Result, pango, show_layout};
use crate::engine::Session;

impl Canvas {
    pub(super) fn info(&self, p: &Player, s: &Session, width: f64, height: f64) -> Result<()> {
        if !p.has_video() {
            return Ok(());
        }
        let details = &s.details;
        let container = if details.container.eq_ignore_ascii_case("matroska")
            && s.path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("webm"))
        {
            "WEBM".to_owned()
        } else {
            details.container.to_uppercase()
        };
        let mut media = vec![container];
        if s.duration > 0. {
            media.push(p.state.duration.clone());
        }
        let mut video = vec![details.video.clone()];
        if let Some((w, h)) = details.dimensions {
            video.push(format!("{w}x{h}"));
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
        let colors = p.state.colors();
        let markup = rows
            .iter()
            .map(|(name, value)| {
                format!(
                    r##"<span foreground="#{accent:06x}" weight="bold">{name}</span> {value}"##,
                    accent = colors.accent,
                    value = gst::glib::markup_escape_text(value)
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        self.set_font_size(13.);
        let label = self.layout.copy();
        label.set_single_paragraph_mode(false);
        label.set_spacing(-pango::SCALE);
        label.set_width(-1);
        label.set_markup(&markup);
        let max_width = (width - 24.).clamp(1., 460.);
        let w = (f64::from(label.pixel_size().0) + 30.)
            .clamp(160., 460.)
            .min(max_width);
        label.set_width(((w - 30.).max(1.) * f64::from(pango::SCALE)) as i32);
        label.set_wrap(pango::WrapMode::WordChar);
        label.set_height(((height - 50.).max(1.) * f64::from(pango::SCALE)) as i32);
        let h = f64::from(label.pixel_size().1) + 25.;
        self.info_background(&p.lib.theme, w, h)?;
        self.color(colors.text);
        self.cr.move_to(27., 24.);
        show_layout(&self.cr, &label);
        Ok(())
    }

    fn info_background(&self, theme: &str, w: f64, h: f64) -> Result<()> {
        let (background, opacity, border, edge, radius) = match theme {
            "light" => (0xffffff, 240, 0x000000, 40, 8_f64),
            "macos" => (0xf6f6f6, 240, 0x000000, 90, 6.),
            "xp" => (0xffffe1, 255, 0x000000, 255, 0.),
            _ => (0x1f1f1f, 236, 0xffffff, 28, 8.),
        };
        let radius = radius.min((w - 1.) / 2.);
        let cr = &self.cr;
        cr.save()?;
        for (x, y, quarter) in [
            (12.5 + radius, 12.5 + radius, 2.),
            (11.5 + w - radius, 12.5 + radius, 3.),
            (11.5 + w - radius, 11.5 + h - radius, 0.),
            (12.5 + radius, 11.5 + h - radius, 1.),
        ] {
            let turn = std::f64::consts::FRAC_PI_2;
            cr.arc(x, y, radius, quarter * turn, (quarter + 1.) * turn);
        }
        cr.close_path();
        self.color_alpha(background, opacity);
        cr.fill_preserve()?;
        cr.set_line_width(1.);
        self.color_alpha(border, edge);
        cr.stroke()?;
        cr.restore()?;
        Ok(())
    }
}
