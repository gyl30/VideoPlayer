#[macro_use]
mod dialog_style;
mod browser;
mod empty;
mod help;
pub(crate) use help::HelpWindow;
mod info;
mod list_bar;
mod manager;
mod menu;
pub(crate) use manager::Manager;
#[cfg(target_os = "linux")]
mod toolbar_popup;
#[cfg(target_os = "linux")]
pub(crate) use toolbar_popup::ToolbarPopup;
mod playlist;
mod quarter;
pub(crate) use list_bar::ListBarState;
mod title;
use crate::{Frame, Player, engine::Picture, menu::Panel, player::clock};
use anyhow::Result;
use cairo::{Context, Format, ImageSurface};
pub(crate) use empty::OpenTarget;
use pangocairo::{
    functions::{create_layout, show_layout},
    pango,
};
use std::path::Path;
pub use title::TitleBar;

pub(crate) fn picture_size(pic: &Picture, w: f64, h: f64, fit: usize) -> (f64, f64) {
    let ratio = forced_ratio(fit).unwrap_or({
        if fit == 5 {
            w / h
        } else {
            pic.width as f64 / pic.height as f64
        }
    });
    if (ratio > w / h) ^ (fit == 4) {
        (w, w / ratio)
    } else {
        (h * ratio, h)
    }
}

fn overlay_bottom(p: &Player) -> f64 {
    let inset = if p.state.fullscreen {
        player_ui::layout::BAR_HEIGHT
    } else {
        0
    };
    p.size.1.saturating_sub(inset).max(1) as f64
}

pub struct Layout {
    pub capacity: usize,
    x: f64,
    splitter: Option<f64>,
    help_close: std::ops::Range<f64>,
    w: f64,
    h: f64,
    surface_width: f64,
    surface_height: f64,
    rows_top: f64,
    separators: [Option<usize>; 3],
    row: f64,
    top: f64,
    offset: f64,
}
impl Layout {
    // 底栏下边距 8、按钮行半高 27、工具按钮半高 18、弹出间距 6。
    const BUTTON_INSET: u32 = 8 + 27 + 19 + 6;
    const SPLITTER: f64 = 7.;
    const MIN_VIDEO: f64 = 320.;

    fn sidebar_width(width: f64, requested: f64) -> f64 {
        let limit = (width - Self::MIN_VIDEO - Self::SPLITTER).clamp(220., 480.);
        requested.clamp(220., limit)
    }

    pub fn new(p: &Player) -> Self {
        Self::for_menu(p, &p.menu)
    }
    pub(crate) fn for_menu(p: &Player, menu: &crate::menu::Menu) -> Self {
        let (width, height) = (p.size.0 as f64, overlay_bottom(p));
        if menu.panel == Panel::Help {
            return Self::help_dialog(p);
        }
        let anchored = p.toolbar_parent(menu.panel).is_some();
        let height = if anchored && menu.panel == Panel::Main {
            height + f64::from(player_ui::layout::BAR_HEIGHT)
        } else if anchored {
            height + (player_ui::layout::BAR_HEIGHT - Self::BUTTON_INSET) as f64
        } else {
            height
        };
        let split = menu.panel.is_playlist() && !p.state.fullscreen;
        let popup = menu.panel.is_popup();
        let side = menu
            .main
            .as_deref()
            .filter(|_| Self::side_fits(width, menu.panel));
        let rows_top = match menu.panel {
            Panel::List => 52.,
            _ if popup && (!menu.nested() || side.is_some()) => Self::PADDING,
            _ => 44.,
        };
        let w = width.min(match menu.panel {
            _ if split => Self::sidebar_width(width, p.lib.playlist_width as f64),
            panel if panel.is_playlist() => p.lib.playlist_width as f64,
            Panel::Main => Self::MAIN_WIDTH,
            Panel::Speed => 174.,
            Panel::History => menu.history_width.max(174.),
            _ if popup => Self::submenu_width(menu.panel),
            _ => 340.,
        });
        let row: f64 = match (popup, height) {
            _ if menu.panel == Panel::List => 34.,
            (true, _) if anchored => 32.,
            (true, h) if h >= 440. => 32.,
            (false, h) if h >= 540. => 32.,
            _ => 27.,
        };
        let count = menu.rows_cache.as_ref().map_or(1, |rows| rows.len().max(1));
        let mut separators = if popup {
            Self::menu_separators(menu)
        } else {
            [None; 3]
        };
        let gaps = separators.iter().flatten().count() as f64 * Self::SEPARATOR;
        let padding = rows_top + gaps + Self::PADDING;
        let row = if !anchored && menu.panel == Panel::Main {
            row.min(((height - padding) / count as f64).floor().max(18.))
        } else {
            row
        };
        let needed = padding + count as f64 * row;
        let capacity = if menu.panel == Panel::List {
            ((height - rows_top - Self::LIST_MARGIN) / row)
                .floor()
                .max(1.) as usize
        } else if anchored || popup && needed <= height {
            count
        } else {
            separators = [None; 3];
            ((height - rows_top - 42.) / row).floor().max(1.) as usize
        };
        let x = match menu.panel {
            Panel::Speed => player_ui::layout::positions(p.size.0)
                .find(|(button, _)| *button == player_ui::Control::Speed)
                .map_or(0., |(_, x)| f64::from(x)),
            Panel::Main => p
                .interaction
                .menu_origin
                .map_or(width / 2., |(x, _)| (x * width).round()),
            Panel::History => ((width - w) / 2.).floor(),
            _ if let Some(parent) = side => {
                let root = Self::for_menu(p, parent);
                if root.x >= w {
                    root.x - w + Self::PADDING
                } else {
                    root.x + root.w - Self::PADDING
                }
            }
            _ if popup => width - w - Self::GAP,
            _ => width - w,
        }
        .clamp(0., width - w);
        let (top, bottom) = if !popup || (!anchored && needed >= height) {
            (0., height)
        } else if let Some(parent) = side {
            let root = Self::for_menu(p, parent);
            let line = parent.focus.unwrap_or(0).saturating_sub(parent.scroll);
            let top = (root.top + root.row_top(line) - Self::PADDING
                + ((row - root.row) / 2.).round())
            .clamp(0., height - needed);
            (top, top + needed)
        } else if menu.panel == Panel::Main {
            let y = p.interaction.menu_origin.map_or(0.5, |(_, y)| y);
            let top = (y * f64::from(p.size.1))
                .round()
                .clamp(0., (height - needed).max(0.));
            (top, top + needed)
        } else if menu.panel == Panel::History {
            let top = (height - needed).min(8.);
            (top, top + needed)
        } else {
            (height - needed, height)
        };
        let offset = if p.state.fullscreen && menu.panel.is_playlist() {
            p.interaction.offset() * w
        } else {
            0.
        };
        Self {
            capacity,
            x,
            help_close: 0. ..0.,
            splitter: split.then_some(width - w - Self::SPLITTER),
            w,
            h: bottom,
            surface_width: width,
            rows_top,
            separators,
            surface_height: p.size.1 as f64,
            row,
            top,
            offset,
        }
    }
    pub fn viewport_width(&self, p: &Player) -> f64 {
        self.splitter.unwrap_or(f64::from(p.size.0)).max(1.)
    }
    fn x_range(&self, left: f64, right: f64) -> std::ops::Range<f64> {
        let width = self.surface_width;
        left / width..right / width
    }
    pub fn in_viewport(&self, p: &Player, x: f64) -> bool {
        p.menu.panel == Panel::List
            && self
                .splitter
                .is_some_and(|left| self.x_range(0., left).contains(&x))
    }
    pub fn split_grab(&self, x: f64) -> Option<f64> {
        self.x_range(self.splitter?, self.x)
            .contains(&x)
            .then_some(self.x - x * self.surface_width)
    }
    pub fn dragged_width(&self, x: f64, grab: f64) -> u32 {
        let width = self.surface_width;
        Self::sidebar_width(width, width * (1. - x) - grab).round() as u32
    }
    pub fn back_hit(&self, x: f64, y: f64) -> bool {
        let left = self.x + self.offset;
        self.rows_top >= 44.
            && self.x_range(left, left + 44.).contains(&x)
            && (self.top..self.top + 44.).contains(&(y * self.surface_height))
    }
    pub fn hit(&self, x: f64, y: f64) -> Option<usize> {
        let left = self.x + self.offset;
        let y = y * self.surface_height - self.top;
        if !self.x_range(left, left + self.w).contains(&x)
            || !(self.rows_top..self.h - self.top).contains(&y)
        {
            return None;
        }
        if self.h - self.top - self.row_top(self.capacity) >= 40. && y >= self.h - self.top - 40. {
            let x = x * self.surface_width - left;
            return Some(self.capacity + (3. * x / self.w) as usize);
        }
        let mut distance = y - self.rows_top;
        for &i in self.separators.iter().flatten() {
            let start = self.row * i as f64;
            if distance < start {
                break;
            }
            distance -= Self::SEPARATOR;
            if distance < start {
                return None;
            }
        }
        let i = (distance / self.row) as usize;
        (i < self.capacity).then_some(i)
    }
}
struct Canvas {
    cr: Context,
    layout: pango::Layout,
}
impl Canvas {
    fn new(canvas: &impl AsRef<cairo::Surface>) -> Result<Self> {
        let cr = Context::new(canvas)?;
        let layout = create_layout(&cr);
        layout.set_ellipsize(pango::EllipsizeMode::End);
        layout.set_single_paragraph_mode(true);
        Ok(Self { cr, layout })
    }

    fn color(&self, rgb: u32) {
        self.color_alpha(rgb, 255);
    }
    fn color_alpha(&self, rgb: u32, opacity: u8) {
        let [_, r, g, b] = rgb.to_be_bytes();
        let [r, g, b, a] = [r, g, b, opacity].map(|v| f64::from(v) / 255.);
        self.cr.set_source_rgba(r, g, b, a);
    }
    fn block(&self, x: f64, y: f64, w: f64, h: f64, c: u32) {
        self.color(c);
        self.cr.rectangle(x, y, w, h);
        let _ = self.cr.fill();
    }
    fn font(px: f64) -> pango::FontDescription {
        let mut font = pango::FontDescription::from_string("sans-serif");
        font.set_absolute_size(px * pango::SCALE as f64);
        font
    }
    fn set_font_size(&self, px: f64) {
        self.layout.set_font_description(Some(&Self::font(px)));
    }
    fn text(&self, text: &str, x: f64, y: f64, width: f64, px: f64, color: u32) {
        self.set_font_size(px);
        self.layout
            .set_width((width.max(1.) * pango::SCALE as f64) as i32);
        self.layout.set_text(text);
        self.color(color);
        self.cr
            .move_to(x, y - (self.layout.pixel_size().1 as f64) / 2.);
        show_layout(&self.cr, &self.layout);
    }
    fn picture(&self, pic: &Picture, w: f64, h: f64, fit: usize) -> Result<()> {
        let (tw, th) = picture_size(pic, w, h, fit);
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
        if self.cr.matrix() == cairo::Matrix::identity()
            && let Some(small) = quarter::for_target(pic, w, h, tw, th)
        {
            return self.paint(&small, w, h, tw, th);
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
pub(crate) const PREVIEW_WIDTH: f64 = 208.;
pub(crate) const PREVIEW_HEIGHT: f64 = 117.;

pub(crate) fn thumbnail(pic: Picture) -> Option<Picture> {
    let (w, h) = picture_size(&pic, PREVIEW_WIDTH, PREVIEW_HEIGHT, 0);
    let (width, height) = (w.round().max(1.) as i32, h.round().max(1.) as i32);
    let mut image = ImageSurface::create(Format::Rgb24, width, height).ok()?;
    let (w, h) = (f64::from(width), f64::from(height));
    Canvas::new(&image).ok()?.paint(&pic, w, h, w, h).ok()?;
    let bgra = crate::engine::Pixels::Owned(image.data().ok()?.to_vec());
    Some(Picture {
        width,
        height,
        bgra,
    })
}

fn forced_ratio(fit: usize) -> Option<f64> {
    match fit {
        1 => Some(4. / 3.),
        2 => Some(16. / 9.),
        3 => Some(2.35),
        _ => None,
    }
}

pub fn screenshot(p: &Picture, path: &Path, fit: usize, sideways: bool) -> Result<()> {
    let mut out = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    let image = if let Some(ratio) = forced_ratio(fit) {
        let (w, h) = if sideways {
            (p.width, (p.width as f64 / ratio).round().max(1.) as i32)
        } else {
            ((p.height as f64 * ratio).round().max(1.) as i32, p.height)
        };
        anyhow::ensure!(i64::from(w) * i64::from(h) <= 8192 * 4320, "截图尺寸过大");
        let image = ImageSurface::create(Format::Rgb24, w, h)?;
        Canvas::new(&image)?.paint(p, w as f64, h as f64, w as f64, h as f64)?;
        image
    } else {
        surface(p)?
    };
    image.write_to_png(&mut out)?;
    out.persist(path)?;
    Ok(())
}

pub(crate) struct Backdrop {
    picture: std::sync::Weak<Picture>,
    size: (u32, u32),
    viewport: f64,
    fit: usize,
    pixels: Vec<u8>,
}

fn media_layer(p: &mut Player) -> Result<(ImageSurface, Canvas)> {
    let (width, height) = p.size;
    let viewport = Layout::new(p).viewport_width(p);
    let picture = p
        .session
        .as_ref()
        .filter(|s| s.paused && p.preview.fraction.is_some() && !p.opts.audio_only && !p.info)
        .and_then(|s| s.picture.as_ref());
    if let (Some(pic), Some(layer)) = (picture, &p.preview.backdrop)
        && layer.picture.as_ptr() == std::sync::Arc::as_ptr(pic)
        && layer.size == p.size
        && layer.viewport == viewport
        && layer.fit == p.fit
    {
        let image = ImageSurface::create_for_data(
            layer.pixels.clone(),
            Format::Rgb24,
            width as i32,
            height as i32,
            width as i32 * 4,
        )?;
        let canvas = Canvas::new(&image)?;
        return Ok((image, canvas));
    }
    p.preview.backdrop = None;
    let image = ImageSurface::create(Format::Rgb24, width as i32, height as i32)?;
    let c = Canvas::new(&image)?;
    c.cr.save()?;
    c.cr.rectangle(0., 0., viewport, height as f64);
    c.cr.clip();
    c.media(p, viewport, height as f64)?;
    c.cr.restore()?;
    if let Some(pic) = picture {
        image.with_data(|pixels| {
            p.preview.backdrop = Some(Backdrop {
                picture: std::sync::Arc::downgrade(pic),
                size: p.size,
                viewport,
                fit: p.fit,
                pixels: pixels.to_vec(),
            });
        })?;
    }
    Ok((image, c))
}

pub fn draw(p: &mut Player) -> Result<Frame> {
    let (width, height) = p.size;
    if matches!(p.fit, 0 | 4 | 5)
        && let Some(pic) = p.plain_video()
    {
        let size = (pic.width as u32, pic.height as u32);
        if size == (width, height) {
            return Ok(frame(width, height, &pic.bgra));
        }
        if size == (2 * width, 2 * height) {
            return Ok(half_frame(pic));
        }
    }
    let (mut canvas, c) = media_layer(p)?;
    if p.menu.panel != Panel::Closed
        && (p.menu.panel != Panel::List || p.state.controls || p.interaction.over_drawer)
    {
        p.cache_rows();
        if !p.menu.help.has_native_window() {
            c.menu(p, &p.menu)?;
        }
    } else if let Some(menu) = &p.interaction.closing {
        c.menu(p, menu)?;
    }
    draw_hints(&c, p)?;
    if let Some(browser) = &p.browser {
        c.browser(browser, &p.state.theme, p.size)?;
    }
    drop(c);
    Ok(frame(width, height, &canvas.data()?))
}

fn draw_hints(c: &Canvas, p: &Player) -> Result<()> {
    let w = f64::from(p.size.0);
    let h = overlay_bottom(p);
    if let Some(fraction) = p.preview.fraction {
        c.preview(p, w, h, fraction)?;
    }
    if let Some((msg, _)) = &p.hint {
        let width = (msg.chars().count() as f64 * 16. + 32.).min(w - 24.);
        if let Some((x, y)) = p.hint_pointer {
            let left = (f64::from(x) + 2.).clamp(0., (w - width).max(0.));
            let title = if p.state.fullscreen {
                0
            } else {
                player_ui::title::Layout::for_theme(&p.state.theme).height
            };
            let top = (f64::from(y) + 16. - f64::from(title)).clamp(0., (h - 48.).max(0.));
            c.block(left, top, width, 48., 0x2a2a2a);
            for (i, line) in msg.splitn(2, '\n').enumerate() {
                c.text(
                    line,
                    left + 9.,
                    top + 14. + i as f64 * 20.,
                    width - 18.,
                    13.,
                    0xf2f2f2,
                );
            }
        } else {
            c.block(12., h - 62., width, 42., 0x242931);
            c.text(msg, 26., h - 41., width - 26., 15., 0xffffff);
        }
    }
    if p.interaction.volume_hint.is_some() {
        c.volume_hint(p, w)?;
    }
    Ok(())
}

pub(crate) fn overlay(p: &Player) -> Result<Option<crate::Overlay>> {
    let (w, h) = (f64::from(p.size.0), f64::from(p.size.1));
    let recording = cairo::RecordingSurface::create(
        cairo::Content::ColorAlpha,
        Some(cairo::Rectangle::new(0., 0., w, h)),
    )?;
    let c = Canvas::new(&recording)?;
    if p.info
        && let Some(s) = &p.session
    {
        c.info(p, s, w, h)?;
    }
    draw_hints(&c, p)?;
    drop(c);

    let (x, y, width, height) = recording.ink_extents();
    let left = x.floor().max(0.);
    let top = y.floor().max(0.);
    let width = ((x + width).ceil().min(w) - left) as u32;
    let height = ((y + height).ceil().min(h) - top) as u32;
    if width == 0 || height == 0 {
        return Ok(None);
    }
    let mut image = ImageSurface::create(Format::ARgb32, width as i32, height as i32)?;
    let cr = Context::new(&image)?;
    cr.set_source_surface(&recording, -left, -top)?;
    cr.paint()?;
    drop(cr);
    let premultiplied_rgba = image
        .data()?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&pixel| {
            let [a, r, g, b] = u32::from_ne_bytes(pixel).to_be_bytes();
            [r, g, b, a]
        })
        .collect::<Vec<_>>()
        .into_flattened();
    Ok(Some(crate::Overlay {
        origin: [left as u32, top as u32],
        viewport: p.size.into(),
        width,
        height,
        premultiplied_rgba,
    }))
}

fn half_frame(pic: &Picture) -> Frame {
    let (width, height) = (pic.width as u32 / 2, pic.height as u32 / 2);
    let stride = pic.width as usize * 4;
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for rows in pic.bgra.chunks_exact(2 * stride) {
        let (top, bottom) = rows.split_at(stride);
        let pairs = top.as_chunks::<8>().0.iter().zip(bottom.as_chunks::<8>().0);
        pixels.extend(pairs.map(|(a, b)| {
            let mean = |i: usize| {
                let sum =
                    u16::from(a[i]) + u16::from(a[i + 4]) + u16::from(b[i]) + u16::from(b[i + 4]);
                (sum / 4) as u8
            };
            [mean(2), mean(1), mean(0), 255]
        }));
    }
    Frame {
        width,
        height,
        rgba: pixels.into_flattened(),
    }
}

#[test]
fn half_size_matches_the_composited_video() {
    for w in [1, 2, 3, 11, 64, 135] {
        let h = 13;
        let pic = Picture {
            width: w * 2,
            height: h * 2,
            bgra: crate::engine::Pixels::Owned(
                (0..w * h * 16)
                    .map(|i| ((i * 37) ^ (i >> 5)) as u8)
                    .collect(),
            ),
        };
        let mut image = ImageSurface::create(Format::Rgb24, w, h).unwrap();
        Canvas::new(&image)
            .unwrap()
            .picture(&pic, f64::from(w), f64::from(h), 0)
            .unwrap();
        let expected = frame(w as u32, h as u32, &image.data().unwrap());
        let actual = half_frame(&pic);
        assert_eq!(
            (actual.width, actual.height),
            (expected.width, expected.height)
        );
        assert_eq!(actual.rgba, expected.rgba);
    }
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

impl Canvas {
    fn media(&self, p: &Player, w: f64, h: f64) -> Result<()> {
        let c = self;
        c.block(0., 0., w, h, 0x000000);
        if let Some(s) = &p.session {
            if let Some(pic) = &s.picture
                && !p.opts.audio_only
            {
                c.picture(pic, w, h, p.fit)?;
            } else {
                let hint = if p.opts.audio_only && s.has_video() {
                    "仅音频模式，画面已隐藏"
                } else if s.ready {
                    "音频文件"
                } else {
                    "正在打开…"
                };
                c.audio(&p.state.title, hint, w, h, &p.state.theme)?;
            }
            if p.info {
                self.info(p, s, w, h)?;
            }
        } else {
            self.empty(p, w, h)?;
        }
        Ok(())
    }

    fn preview(&self, p: &Player, w: f64, bottom: f64, fraction: f64) -> Result<()> {
        let edge = player_ui::layout::TIME_GUTTER as f64;
        let x = edge + fraction * (w - 2. * edge);
        let t = (fraction * p.times().1).round();
        let mut label = clock(t);
        if let Some(s) = &p.session
            && let Some(i) = s.chapter_at(t)
        {
            label.push_str("  ");
            label.push_str(&s.chapters[i].1);
        }
        self.set_font_size(13.);
        self.layout.set_width(-1);
        self.layout.set_text(&label);
        let (label_width, label_height) = self.layout.pixel_size();
        self.layout.set_text(&clock(t));
        let max_text = self.layout.pixel_size().0 + 320;
        let tw = w.min(f64::from(label_width.min(max_text) + 18));
        let th = f64::from(label_height + 10);
        let left = (x - tw * 0.5).clamp(0., w - tw);
        let top = bottom - 6. - th;
        let (bg, fg, border) = match p.lib.theme.as_str() {
            "light" => (0xffffff, 0x1a1a1a, 0xb0b4b8),
            "macos" => (0xffffcc, 0x000000, 0xa8a88c),
            "xp" => (0xffffe1, 0x000000, 0x000000),
            _ => (0x2a2a2a, 0xf2f2f2, 0x3a3a3a),
        };
        self.block(left, top, tw, th, border);
        self.block(left + 1., top + 1., tw - 2., th - 2., bg);
        self.text(&label, left + 9., top + th / 2., tw - 18., 13., fg);
        if let Some((_, pic)) = p.preview.image() {
            let (pw, ph) = picture_size(
                pic,
                (w - 2.).clamp(1., PREVIEW_WIDTH),
                (top - 4.).clamp(1., PREVIEW_HEIGHT),
                0,
            );
            let (pw, ph) = (pw.round().max(1.), ph.round().max(1.));
            let x = (left + (tw - pw - 2.) * 0.5).clamp(0., (w - pw - 2.).max(0.));
            self.cr.save()?;
            self.cr.translate(x.floor(), top - ph - 4.);
            self.block(0., 0., pw + 2., ph + 2., border);
            self.cr.translate(1., 1.);
            self.paint(pic, pw, ph, pw, ph)?;
            self.cr.restore()?;
        }
        Ok(())
    }
}
