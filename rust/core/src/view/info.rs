use super::{Canvas, Layout, Player, Result, pango};
use crate::engine::Session;

const MARGIN: f64 = 10.;
const PADDING: f64 = 9.;
const CLOSE: f64 = 24.;

fn panel_width(width: f64) -> f64 {
    (width - 2. * MARGIN).clamp(0., 432.)
}

impl Layout {
    pub(crate) fn close_info(&self, p: &Player, x: f64, y: f64) -> bool {
        let left = MARGIN + panel_width(self.viewport_width(p)) - CLOSE - 3.;
        (left..left + CLOSE).contains(&(x * self.surface_width))
            && (MARGIN + 4. ..MARGIN + 4. + CLOSE).contains(&(y * self.surface_height))
    }
}

fn decimal(value: f64) -> String {
    format!("{value:.2}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}

fn container(s: &Session) -> String {
    let ext = s
        .path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_uppercase();
    let name = s.details.container.to_uppercase();
    let mut label = match (name.as_str(), ext.as_str()) {
        ("MATROSKA", "WEBM") | ("QUICKTIME", "MP4" | "MOV") | ("", _) => ext,
        _ => name,
    };
    let bytes = s.details.bytes;
    if bytes > 0 {
        let mut size = bytes as f64;
        for unit in ["B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"] {
            if size < 1024. {
                label.push_str(&format!(" · {size:.1} {unit}"));
                break;
            }
            size /= 1024.;
        }
        if s.duration > 0. {
            let kbps = bytes as f64 * 0.008 / s.duration;
            let (rate, unit) = if kbps >= 1000. {
                (kbps / 1000., "Mbps")
            } else {
                (kbps, "kbps")
            };
            label.push_str(&format!(" · 平均 {} {unit}", decimal(rate)));
        }
    }
    label
}

impl Canvas {
    pub(super) fn info(&self, p: &Player, s: &Session, width: f64, height: f64) -> Result<()> {
        if !p.has_video() {
            return Ok(());
        }
        let d = &s.details;
        let stats = &d.stats;
        let mut resolution = d
            .dimensions
            .map(|(w, h)| format!("{w} × {h}"))
            .unwrap_or_default();
        if let Some(fps) = d.fps {
            resolution.push_str(&format!(" @ {} fps", decimal(fps)));
        }
        let mut audio = vec![d.audio.clone()];
        if let Some(rate) = d.rate {
            audio.push(format!("{} kHz", decimal(f64::from(rate) / 1000.)));
        }
        if let Some(channels) = d.channels {
            audio.push(format!("{channels} 声道"));
        }
        let join = |values: &[&str]| {
            values
                .iter()
                .copied()
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join(" · ")
        };
        let mut rows = vec![
            ("文件名", p.state.title.clone(), None),
            ("格式 / 码率", container(s), None),
            (
                "视口 / 帧",
                format!(
                    "{width} × {height}  ·  丢帧 {} / {}",
                    stats.dropped,
                    stats.dropped.saturating_add(stats.presented)
                ),
                None,
            ),
            ("原始分辨率", resolution, None),
            ("视频编码", join(&[&d.video, &d.decoder]), None),
        ];
        let color = join(&[&d.color, d.hdr.unwrap_or_default()]);
        if !color.is_empty() {
            rows.push(("色彩", color, None));
        }
        audio.retain(|field| !field.is_empty());
        if !audio.is_empty() {
            rows.push(("音频编码", audio.join(" · "), None));
        }
        let mut progress = p.state.elapsed.clone();
        if s.duration > 0. {
            progress.push_str(&format!(" / {}", p.state.duration));
        }
        rows.push(("播放进度", progress, None));
        rows.push((
            "音量 / 倍速",
            format!("{}% / {}", p.state.volume, p.state.rate),
            None,
        ));
        for (label, queue) in [("视频队列", stats.video), ("音频队列", stats.audio)] {
            if let Some((used, capacity)) = queue {
                rows.push((
                    label,
                    format!("{used} / {capacity}"),
                    Some(f64::from(used) / f64::from(capacity)),
                ));
            }
        }
        let w = panel_width(width);
        let h = (height - 2. * MARGIN).clamp(0., 20. * rows.len() as f64 + 2. * PADDING);
        let step = ((h - 2. * PADDING) / rows.len() as f64).floor().max(1.);
        let px = (step - 4.).clamp(11., 13.);
        self.cr.save()?;
        self.cr.translate(MARGIN, MARGIN);
        self.cr.rectangle(0., 0., w, h);
        self.cr.clip();
        self.color_alpha(0, 195);
        self.cr.paint()?;
        self.bold(true);
        self.set_font_size(px);
        self.layout.set_width(-1);
        let label_width = rows
            .iter()
            .map(|(label, _, _)| {
                self.layout.set_text(label);
                self.layout.pixel_size().0
            })
            .max()
            .unwrap_or_default() as f64;
        for (i, (label, value, fill)) in rows.iter().enumerate() {
            let y = PADDING + (i as f64 + 0.5) * step;
            self.bold(true);
            self.layout.set_alignment(pango::Alignment::Right);
            self.text(label, PADDING, y, label_width, px, 0xeeeeee);
            self.layout.set_alignment(pango::Alignment::Left);
            self.bold(false);
            let mut x = PADDING + label_width + 12.;
            if let Some(fraction) = fill {
                let bar = ((w - x - PADDING) / 2.).clamp(0., 140.);
                self.color_alpha(0xffffff, 55);
                self.cr.rectangle(x, y - 4., bar, 8.);
                self.cr.fill()?;
                self.block(
                    x,
                    y - 4.,
                    (bar * fraction.clamp(0., 1.)).round(),
                    8.,
                    0x52b9ff,
                );
                x += bar + 9.;
            }
            let space = w - x - PADDING - if i == 0 { CLOSE } else { 0. };
            if i == 0 {
                self.layout.set_ellipsize(pango::EllipsizeMode::Middle);
            }
            self.text(value, x, y, space, px, 0xffffff);
            self.layout.set_ellipsize(pango::EllipsizeMode::End);
        }
        self.text("×", w - 20., 16., 20., 17., 0xffffff);
        self.cr.restore()?;
        Ok(())
    }

    pub(super) fn volume_hint(&self, p: &Player, width: f64) -> Result<()> {
        let text = match p.state.volume {
            0 => "已静音".to_owned(),
            v @ 1..=100 => format!("音量 {v}%"),
            v => format!("音量放大 {v}%"),
        };
        self.set_font_size(14.);
        self.layout.set_width(-1);
        self.layout.set_text(&text);
        let w = 56. + f64::from(self.layout.pixel_size().0);
        let x = if p.info && p.has_video() {
            width - w - 16.
        } else {
            16.
        };
        self.rounded_rect(x, 16., w, 38., 7.);
        self.color_alpha(0x0f131d, 224);
        self.cr.fill()?;
        if let Some(icon) = player_ui::Control::Mute.icon(&p.state) {
            let rgba = icon.rgba(22);
            let mut mask = cairo::ImageSurface::create(cairo::Format::A8, 22, 22)?;
            let stride = mask.stride() as usize;
            for (dst, src) in mask.data()?.chunks_mut(stride).zip(rgba.chunks(22 * 4)) {
                for (alpha, pixel) in dst.iter_mut().zip(src.as_chunks::<4>().0) {
                    *alpha = pixel[3];
                }
            }
            self.color(0xffffff);
            self.cr.mask_surface(&mask, x + 13., 24.)?;
        }
        self.text(&text, x + 43., 35., w - 55., 14., 0xffffff);
        Ok(())
    }
}
