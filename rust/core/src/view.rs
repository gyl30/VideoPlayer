use crate::{Frame, Player, engine::Picture, menu::Panel, player::clock};
use anyhow::Result;
use cairo::{Context, Format, ImageSurface};
use pangocairo::{
    functions::{create_layout, show_layout},
    pango,
};
use std::path::Path;

pub struct Layout {
    pub capacity: usize,
    x: f64,
    w: f64,
    h: f64,
    row: f64,
}
impl Layout {
    pub fn new(p: &Player) -> Self {
        let (width, height) = (p.size.0 as f64, p.size.1 as f64);
        let w = width.min(match p.menu.panel {
            Panel::List
            | Panel::Batch
            | Panel::Manage
            | Panel::Item(_)
            | Panel::ListActions(_)
            | Panel::TransferTo(..) => p.lib.playlist_width as f64,
            _ => 340.,
        });
        let row = if height >= 540. { 32. } else { 27. };
        let capacity = ((height - 86.) / row).floor().max(1.) as usize;
        Self {
            capacity,
            x: width - w,
            w,
            h: height,
            row,
        }
    }
    pub fn back_hit(&self, x: f64, y: f64) -> bool {
        (0.0..44.).contains(&(x * (self.x + self.w) - self.x)) && y * self.h < 44.
    }
    pub fn hit(&self, x: f64, y: f64) -> Option<usize> {
        let x = x * (self.x + self.w) - self.x;
        let y = y * self.h;
        if x < 0. || y < 44. {
            return None;
        }
        if y >= self.h - 40. {
            return Some(self.capacity + (3. * x / self.w) as usize);
        }
        let i = ((y - 44.) / self.row) as usize;
        (i < self.capacity).then_some(i)
    }
}
struct Canvas {
    cr: Context,
    layout: pango::Layout,
}
impl Canvas {
    fn color(&self, rgb: u32) {
        self.cr.set_source_rgb(
            (rgb >> 16) as f64 / 255.,
            ((rgb >> 8) & 255) as f64 / 255.,
            (rgb & 255) as f64 / 255.,
        );
    }
    fn block(&self, x: f64, y: f64, w: f64, h: f64, c: u32) {
        self.color(c);
        self.cr.rectangle(x, y, w, h);
        let _ = self.cr.fill();
    }
    fn text(&self, text: &str, x: f64, y: f64, width: f64, px: f64, color: u32) {
        let mut font = pango::FontDescription::from_string("Noto Sans CJK SC, sans-serif");
        font.set_absolute_size(px * pango::SCALE as f64);
        self.layout.set_font_description(Some(&font));
        self.layout
            .set_width((width.max(1.) * pango::SCALE as f64) as i32);
        self.layout.set_text(text);
        self.color(color);
        self.cr
            .move_to(x, y - (self.layout.pixel_size().1 as f64) / 2.);
        show_layout(&self.cr, &self.layout);
    }
    fn picture(&self, pic: &Picture, w: f64, h: f64, fit: usize) -> Result<()> {
        let ratio = match fit {
            1 => 4. / 3.,
            2 => 16. / 9.,
            3 => 2.35,
            5 => w / h,
            _ => pic.width as f64 / pic.height as f64,
        };
        let (tw, th) = if (ratio > w / h) ^ (fit == 4) {
            (w, w / ratio)
        } else {
            (h * ratio, h)
        };
        if tw + 0.5 < w || th + 0.5 < h {
            let bg = crate::ambient::background(pic);
            // 整像素内区由不透明视频覆盖。边缘仍绘制背景，保留亚像素混合。
            self.cr.save()?;
            // 预览图可能落在半像素位置，沿用完整背景，避免二次裁剪。
            if self.cr.matrix() == cairo::Matrix::identity() {
                let x = ((w - tw) * 0.5).ceil();
                let y = ((h - th) * 0.5).ceil();
                self.cr.rectangle(0., 0., w, h);
                self.cr
                    .rectangle(x, y, (w - 2. * x).max(0.), (h - 2. * y).max(0.));
                self.cr.set_fill_rule(cairo::FillRule::EvenOdd);
                self.cr.clip();
            }
            self.paint(&bg, w, h, w, h)?;
            self.cr.restore()?;
        }
        self.paint(pic, w, h, tw, th)
    }
    fn paint(&self, pic: &Picture, w: f64, h: f64, tw: f64, th: f64) -> Result<()> {
        let img = surface(pic)?;
        self.cr.save()?;
        self.cr.rectangle(0., 0., w, h);
        self.cr.clip();
        self.cr.translate((w - tw) * 0.5, (h - th) * 0.5);
        self.cr.scale(tw / pic.width as f64, th / pic.height as f64);
        self.cr.set_source_surface(&img, 0., 0.)?;
        self.cr.source().set_extend(cairo::Extend::Pad);
        self.cr
            .rectangle(0., 0., pic.width as f64, pic.height as f64);
        self.cr.fill()?;
        self.cr.restore()?;
        Ok(())
    }
}
fn surface(p: &Picture) -> Result<ImageSurface> {
    Ok(ImageSurface::create_for_data(
        p.bgra.to_vec(),
        Format::Rgb24,
        p.width,
        p.height,
        p.width * 4,
    )?)
}
pub fn screenshot(p: &Picture, path: &Path) -> Result<()> {
    let mut out = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    surface(p)?.write_to_png(&mut out)?;
    out.persist(path)?;
    Ok(())
}

pub fn draw(p: &mut Player) -> Result<Frame> {
    let (width, height) = p.size;
    let (w, h) = (width as f64, height as f64);
    // 原尺寸播放且没有叠层时，无需分配额外的 Cairo 输入和输出画布。
    if !p.opts.audio_only
        && !p.info
        && p.hint.is_none()
        && p.preview.image.is_none()
        && p.menu.panel == Panel::Closed
        && matches!(p.fit, 0 | 4 | 5)
        && let Some(pic) = p.session.as_ref().and_then(|s| s.picture.as_ref())
        && (pic.width as u32, pic.height as u32) == (width, height)
    {
        return Ok(frame(width, height, &pic.bgra));
    }
    let mut canvas = ImageSurface::create(Format::Rgb24, width as i32, height as i32)?;
    let cr = Context::new(&canvas)?;
    let layout = create_layout(&cr);
    layout.set_ellipsize(pango::EllipsizeMode::End);
    layout.set_single_paragraph_mode(true);
    let c = Canvas { cr, layout };
    let colors = p.state.colors();
    let (bg, fg, accent, hover) = crate::palette(&p.lib.theme);
    c.block(0., 0., w, h, 0x0e0f11);
    if let Some(s) = &p.session {
        if let Some(pic) = &s.picture
            && !p.opts.audio_only
        {
            c.picture(pic, w, h, p.fit)?;
        } else {
            c.text(
                if s.ready {
                    "♫  正在播放音频"
                } else {
                    "正在打开…"
                },
                w * 0.12,
                h * 0.43,
                w * 0.76,
                18.,
                0x28d588,
            );
            c.text(&p.state.title, w * 0.12, h * 0.52, w * 0.76, 24., 0xeeeeee);
        }
        if p.info {
            let mut lines = vec![
                p.state.title.clone(),
                format!("{} / {}", p.state.elapsed, p.state.duration),
            ];
            if let Some(pic) = &s.picture {
                lines.push(format!("{} × {}", pic.width, pic.height))
            }
            lines.extend(s.details.clone());
            c.block(
                16.,
                16.,
                w.min(460.) - 32.,
                lines.len() as f64 * 26. + 20.,
                0x141619,
            );
            for (i, l) in lines.iter().enumerate() {
                c.text(
                    l,
                    30.,
                    40. + i as f64 * 26.,
                    w.min(460.) - 60.,
                    14.,
                    0xffffff,
                )
            }
        }
    } else {
        let x = w * 0.5 - 112.;
        let y = h * 0.48;
        c.color(0x20cb7a);
        c.cr.move_to(x, y - 24.);
        c.cr.line_to(x + 36., y);
        c.cr.line_to(x, y + 24.);
        c.cr.close_path();
        c.cr.fill()?;
        c.text("VideoPlayer", x + 52., y, 230., 29., 0xffffff);
        c.text(
            "点击打开文件，或拖入媒体和文件夹",
            w * 0.5 - 124.,
            y + 58.,
            285.,
            15.,
            0xb1b7bf,
        );
    }
    if let Some((t, pic)) = &p.preview.image {
        let pw = w.min(216.);
        let ph = pw * 9. / 16.;
        c.cr.save()?;
        c.cr.translate((w - pw) * 0.5, h - ph - 42.);
        c.block(0., 0., pw, ph + 30., 0x151719);
        c.picture(pic, pw, ph, 0)?;
        let mut label = clock(*t as f64);
        if let Some(s) = &p.session
            && let Some(i) = s.chapter_at(*t as f64)
        {
            label.push_str("  ");
            label.push_str(&s.chapters[i].1);
        }
        c.text(&label, 10., ph + 15., pw - 20., 14., 0xffffff);
        c.cr.restore()?;
    }
    if p.menu.panel != Panel::Closed {
        let l = Layout::new(p);
        if p.menu.rows_cache.is_none() {
            p.menu.rows_cache = Some(p.rows())
        }
        let rows = p.menu.rows_cache.as_ref().unwrap();
        p.menu.scroll = p
            .menu
            .scroll
            .min(rows.len().saturating_sub(1) / l.capacity * l.capacity);
        let title = match p.menu.panel {
            Panel::OpenMedia => "打开媒体",
            Panel::Cleared => "最近播放",
            Panel::ConfirmClear => "清空播放历史？",
            Panel::Main => "更多",
            Panel::Speed => "播放速度",
            Panel::List => &p.lib.list().name,
            Panel::Manage => "管理播放列表",
            Panel::Batch => "批量管理文件",
            Panel::ListActions(i) => &p.lib.lists[i].name,
            Panel::TransferTo(crate::library::Transfer::Copy, _) => "复制到播放列表",
            Panel::TransferTo(crate::library::Transfer::Move, _) => "移动到播放列表",
            Panel::Delete(_) => "删除播放列表",
            Panel::Name(_) => "播放列表名称",
            Panel::History => "最近播放",
            Panel::Chapters => "章节",
            Panel::Audio => "音轨",
            Panel::Sub => "字幕",
            Panel::Order => "播放顺序",
            Panel::Theme => "界面风格",
            Panel::Help => "快捷键说明",
            Panel::Picture => "画面",
            Panel::Item(_) => "管理文件",
            Panel::Closed => unreachable!(),
        };
        c.block(l.x, 0., l.w, h, bg);
        c.block(l.x, 0., 2., h, accent);
        let inset = if p.menu.nested() {
            c.text("‹", l.x + 14., 20., 30., 26., fg);
            44.
        } else {
            16.
        };
        c.text(title, l.x + inset, 22., l.w - inset - 52., 17., accent);
        c.text("×", w - 32., 22., 30., 22., fg);
        if rows.is_empty() {
            c.text("暂无可用条目", l.x + 16., 70., l.w - 32., 14., fg)
        }
        for (i, row) in rows.iter().skip(p.menu.scroll).take(l.capacity).enumerate() {
            let y = 44. + l.row * i as f64;
            let selected = row.selected;
            let focused = p.menu.focus == Some(i + p.menu.scroll) && row.enabled;
            let destructive = matches!(
                row.choice,
                crate::menu::Choice::Clear { .. }
                    | crate::menu::Choice::DropList(_)
                    | crate::menu::Choice::Show(Panel::ConfirmClear)
            );
            if selected {
                c.block(l.x + 6., y, l.w - 12., l.row, hover)
            }
            if focused {
                c.color(accent);
                c.cr.set_line_width(2.);
                c.cr.rectangle(l.x + 7., y + 1., l.w - 14., l.row - 2.);
                c.cr.stroke()?;
            }
            if selected {
                c.text("✓", l.x + 14., y + l.row / 2., 20., 14., accent);
            }
            let indent = if selected { 36. } else { 16. };
            let has_context = row.choice.context(p.menu.panel).is_some();
            c.text(
                &row.label,
                l.x + indent,
                y + l.row / 2.,
                l.w - indent - if has_context { 54. } else { 16. },
                14.,
                if !row.enabled && !matches!(row.choice, crate::menu::Choice::Note) {
                    colors.disabled
                } else if destructive {
                    colors.danger
                } else if selected {
                    accent
                } else {
                    fg
                },
            );
            if has_context {
                c.text("•••", w - 38., y + l.row / 2., 32., 15., fg)
            }
        }
        let pages = rows.len().div_ceil(l.capacity).max(1);
        if pages > 1 {
            for (i, text) in [
                "‹ 上页".into(),
                format!("{} / {pages}", p.menu.scroll / l.capacity + 1),
                "下页 ›".into(),
            ]
            .iter()
            .enumerate()
            {
                c.text(
                    text,
                    l.x + 16. + i as f64 * l.w / 3.,
                    h - 20.,
                    l.w / 3. - 16.,
                    13.,
                    fg,
                );
            }
        }
    }
    if let Some((msg, _)) = &p.hint {
        let width = (msg.chars().count() as f64 * 16. + 32.).min(w - 24.);
        c.block(12., h - 62., width, 42., 0x242931);
        c.text(msg, 26., h - 41., width - 26., 15., 0xffffff);
    }
    drop(c);
    Ok(frame(width, height, &canvas.data()?))
}

fn frame(width: u32, height: u32, bgra: &[u8]) -> Frame {
    let rgba = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[b, g, r, _]| [r, g, b, 255])
        .collect::<Vec<_>>()
        .into_flattened();
    Frame {
        width,
        height,
        rgba,
    }
}

#[test]
fn frame_preserves_rgb_and_forces_opaque_alpha() {
    for width in 1..=65 {
        let pixels: Vec<_> = (0..width * 7)
            .flat_map(|i| [i as u8, (i * 7) as u8, (255 - i) as u8, (i * 3) as u8])
            .collect();
        let out = frame(width as u32, 7, &pixels);
        assert_eq!(out.rgba.len(), pixels.len());
        for (a, b) in pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(out.rgba.as_chunks::<4>().0)
        {
            assert_eq!(*b, [a[2], a[1], a[0], 255]);
        }
    }
}
