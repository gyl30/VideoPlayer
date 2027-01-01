use crate::{Frame, Player, ambient, engine::Picture, menu::Panel};
use std::sync::Arc;

pub struct Texture(Arc<Picture>);

impl Texture {
    pub fn size(&self) -> [usize; 2] {
        [self.0.width as usize, self.0.height as usize]
    }
}

/// 紧密排列的 BGRA。纹理持有映射，窗口在下一帧到达后仍可读取上一帧。
impl AsRef<[u8]> for Texture {
    fn as_ref(&self) -> &[u8] {
        &self.0.bgra
    }
}

pub enum Presentation {
    Video {
        picture: Texture,
        background: Option<Texture>,
    },
    Canvas(Frame),
}

/// 相对视频视口左上角定位的浮层。缩放时按 viewport 同步缩放位置和尺寸。
pub struct Overlay {
    pub origin: [u32; 2],
    pub viewport: [u32; 2],
    pub width: u32,
    pub height: u32,
    pub premultiplied_rgba: Vec<u8>,
}

impl Player {
    fn video_layer(&self) -> Option<&Arc<Picture>> {
        if self.opts.audio_only
            || self.interaction.closing.is_some()
            || self.browser.is_some()
            || self.menu.panel != Panel::Closed
        {
            return None;
        }
        self.session.as_ref()?.picture.as_ref()
    }

    fn has_overlay(&self) -> bool {
        self.info
            || self.interaction.volume_hint.is_some()
            || self.hint.is_some()
            || self.preview.fraction.is_some()
    }

    pub(crate) fn plain_video(&self) -> Option<&Arc<Picture>> {
        self.video_layer().filter(|_| !self.has_overlay())
    }

    /// 有背景时把视频等比居中显示，否则铺满视口。
    pub fn presentation(&mut self) -> Option<Presentation> {
        if !self.dirty {
            return None;
        }
        if matches!(self.fit, 0 | 5)
            && let Some(pic) = self.plain_video()
        {
            let (w, h) = self.size;
            let bars = self.fit == 0 && w as i64 * pic.height as i64 != h as i64 * pic.width as i64;
            let background = bars.then(|| Texture(Arc::new(ambient::background(pic))));
            let picture = Texture(Arc::clone(pic));
            self.dirty = false;
            Some(Presentation::Video {
                picture,
                background,
            })
        } else {
            self.frame().map(Presentation::Canvas)
        }
    }
}

#[derive(Clone)]
pub struct YuvFrame {
    pixels: Arc<crate::engine::yuv::Yuv>,
    uv_scale: [f32; 2],
}

impl YuvFrame {
    pub fn same_image(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.pixels, &other.pixels) && self.uv_scale == other.uv_scale
    }

    pub fn size(&self) -> [usize; 2] {
        self.pixels.size()
    }

    pub fn native(&self) -> Option<&player_ffmpeg::playback::YuvData> {
        self.pixels.frame.native().then_some(&self.pixels.frame)
    }

    /// 有值时三个平面均为低 10 位有效的小端 u16，返回 HLG 标志和相对 SDR 白的峰值。
    pub fn hdr10(&self) -> Option<(bool, f32)> {
        self.pixels.hdr.map(|m| (m.is_hlg(), m.peak()))
    }

    /// 两个平面表示 NV12 的 Y、UV，三个平面表示 I420 或 10 位的 Y、U、V。
    pub fn planes(&self) -> Vec<crate::YuvPlane<'_>> {
        self.pixels.planes()
    }

    /// 每行与归一化的 [Y, U, V, 1] 点乘，依次得到 R、G、B。
    pub fn matrix(&self) -> [[f32; 4]; 3] {
        self.pixels.matrix
    }

    /// 归一化色度坐标等于亮度坐标乘前两项，再加后两项。
    pub fn chroma_transform(&self) -> [f32; 4] {
        self.pixels.chroma_transform()
    }

    /// 以画面中心为原点，视口坐标乘此比例得到纹理坐标。
    pub fn uv_scale(&self) -> [f32; 2] {
        self.uv_scale
    }

    pub fn background(&self) -> Option<Texture> {
        self.uv_scale
            .iter()
            .any(|&scale| scale > 1.)
            .then(|| Texture(Arc::new(self.pixels.background())))
    }
}

impl Player {
    pub fn invalidate_frame(&mut self) {
        self.dirty = true;
    }

    pub fn disable_yuv(&mut self) {
        self.opts.yuv = false;
        self.invalidate_frame();
    }

    pub fn take_yuv_frame(&mut self) -> Option<(YuvFrame, Option<Overlay>)> {
        if !self.opts.yuv || !self.dirty {
            return None;
        }
        let pic = self.video_layer()?;
        let crate::engine::Pixels::Yuv(pixels) = &pic.bgra else {
            return None;
        };
        let (w, h) = (f64::from(self.size.0), f64::from(self.size.1));
        let (tw, th) = crate::view::picture_size(pic, w, h, self.fit);
        let frame = YuvFrame {
            pixels: Arc::clone(pixels),
            uv_scale: [(w / tw) as f32, (h / th) as f32],
        };
        let overlay = if self.has_overlay() {
            crate::view::overlay(self).ok()?
        } else {
            None
        };
        self.dirty = false;
        Some((frame, overlay))
    }
}
