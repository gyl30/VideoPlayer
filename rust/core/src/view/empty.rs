use super::{Canvas, Format, ImageSurface, Result, pango};
use crate::{Action, Player};
use player_ui::Control;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenTarget {
    File,
    Folder,
}

impl OpenTarget {
    pub fn action(self) -> Action {
        match self {
            Self::File => Action::Open,
            Self::Folder => Action::Folder,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::File => "打开文件",
            Self::Folder => "打开文件夹",
        }
    }
    fn rect(self, w: f64, h: f64) -> (f64, f64, f64, f64) {
        let x = w * 0.5 + if self == Self::File { -108. } else { 6. };
        (x, h * 0.5 + 54., 102., 34.)
    }
    pub fn hit((w, h): (u32, u32), x: f64, y: f64) -> Option<Self> {
        let (w, h) = (w as f64, h as f64);
        [Self::File, Self::Folder].into_iter().find(|target| {
            let (left, top, width, height) = target.rect(w, h);
            (left..left + width).contains(&(x * w)) && (top..top + height).contains(&(y * h))
        })
    }
}

impl Canvas {
    pub(super) fn empty(&self, p: &Player, w: f64, h: f64) -> Result<()> {
        let colors = p.state.colors();
        let center = h * 0.5;
        if let Some(icon) = Control::Open.icon(&p.state) {
            let alpha = icon
                .rgba(56)
                .as_chunks::<4>()
                .0
                .iter()
                .map(|pixel| pixel[3])
                .collect::<Vec<_>>();
            let mask = ImageSurface::create_for_data(alpha, Format::A8, 56, 56, 56)?;
            self.color(0x909090);
            self.cr
                .mask_surface(&mask, (w * 0.5 - 28.).round(), (center - 88.).round())?;
        }
        self.layout.set_alignment(pango::Alignment::Center);
        self.text("打开文件开始播放", 0., center - 9., w, 16., 0xf2f2f2);
        self.text(
            "也可以把文件或文件夹拖放到这里",
            0.,
            center + 23.,
            w,
            13.,
            0xbdbdbd,
        );
        for target in [OpenTarget::File, OpenTarget::Folder] {
            let (x, y, bw, bh) = target.rect(w, h);
            let primary = target == OpenTarget::File;
            self.color(if primary { colors.accent } else { 0x292929 });
            self.cr.set_line_width(10.);
            self.cr.set_line_join(cairo::LineJoin::Round);
            self.cr.rectangle(x + 5., y + 5., bw - 10., bh - 10.);
            self.cr.fill_preserve()?;
            self.cr.stroke()?;
            if p.interaction.open_hover == Some(target) {
                self.color(0xffffff);
                self.cr.set_line_width(1.);
                self.cr.rectangle(x + 1., y + 1., bw - 2., bh - 2.);
                self.cr.stroke()?;
            }
            self.text(
                target.label(),
                x,
                y + bh * 0.5,
                bw,
                13.,
                if primary { colors.on_accent } else { 0xffffff },
            );
        }
        self.layout.set_alignment(pango::Alignment::Left);
        Ok(())
    }
}
