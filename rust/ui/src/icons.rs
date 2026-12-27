use resvg::{tiny_skia, usvg};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct Icon {
    pub(crate) source: &'static str,
    pub(crate) color: u32,
}
impl Icon {
    pub const MUSIC: Self = Self {
        source: include_str!("../../../icons/music.svg"),
        color: 0x8a8a8a,
    };
    pub fn color(self) -> u32 {
        self.color
    }
    pub fn with_color(self, color: u32) -> Self {
        Self { color, ..self }
    }
    pub fn svg(self) -> String {
        self.source
            .replace("#EEF8FF", &format!("#{:06x}", self.color))
    }
    /// 仅解析编译时嵌入的项目图标。原生前端可缓存为各自的纹理句柄。
    pub fn rgba(self, size: u32) -> Vec<u8> {
        let mut bytes = render(&self.svg(), size).take();
        let [_, r, g, b] = self.color.to_be_bytes();
        for pixel in bytes.as_chunks_mut::<4>().0 {
            pixel[..3].copy_from_slice(&[r, g, b]);
        }
        bytes
    }
}

pub(crate) fn render(svg: &str, size: u32) -> tiny_skia::Pixmap {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).expect("仓库 SVG 无效");
    let mut pix = tiny_skia::Pixmap::new(size, size).expect("图标尺寸无效");
    let scale = size as f32 / tree.size().width();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pix.as_mut(),
    );
    pix
}

#[derive(Clone, Copy)]
pub enum PlaylistIcon {
    Manage,
    Batch,
    Open,
    Add,
    Folder,
    Expanded,
    Video,
    Audio,
    Playing,
}

impl PlaylistIcon {
    pub fn mask(self) -> &'static [u8] {
        use std::sync::LazyLock;
        macro_rules! mask {
            ($name:literal) => {{
                static ALPHA: LazyLock<Vec<u8>> = LazyLock::new(|| {
                    render(include_str!(concat!("../../../icons/", $name, ".svg")), 20)
                        .data()
                        .chunks_exact(4)
                        .map(|pixel| pixel[3])
                        .collect()
                });
                &ALPHA
            }};
        }
        match self {
            Self::Manage => mask!("playlist-manage"),
            Self::Batch => mask!("playlist"),
            Self::Open => mask!("open-media"),
            Self::Add => mask!("playlist-add"),
            Self::Folder => mask!("playlist-folder"),
            Self::Expanded => mask!("playlist-folder-open"),
            Self::Video => mask!("video-file"),
            Self::Audio => mask!("music"),
            Self::Playing => mask!("play"),
        }
    }
}
