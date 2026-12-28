//! 前端可以直接缩放解码帧。媒体上的菜单、预览和提示仍由共享画布合成。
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

impl Player {
    pub(crate) fn plain_video(&self) -> Option<&Arc<Picture>> {
        if self.opts.audio_only
            || self.interaction.closing.is_some()
            || self.browser.is_some()
            || self.info
            || self.interaction.volume_hint.is_some()
            || self.hint.is_some()
            || self.preview.fraction.is_some()
            || self.menu.panel != Panel::Closed
        {
            return None;
        }
        self.session.as_ref()?.picture.as_ref()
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
