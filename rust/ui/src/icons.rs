use resvg::{tiny_skia, usvg};
use std::{collections::HashMap, sync::LazyLock};

// scripts/export-icons.sh 从仓库 SVG 导出 Qt 在常用尺寸下的像素。
// 源文件内容也是键，SVG 一旦变化，旧缓存自动失效。
type RasterKey = (&'static [u8], u32, u8);

static RASTERS: LazyLock<HashMap<RasterKey, &'static [u8]>> = LazyLock::new(|| {
    let mut data = include_bytes!("../assets/icons.bin").as_slice();
    let mut entries = HashMap::new();
    while !data.is_empty() {
        let end = data
            .iter()
            .position(|&c| c == 0)
            .expect("缺少 SVG 结束标记");
        let (svg, rest) = data.split_at(end);
        let size = usize::from(rest[1]);
        let channels = rest[2];
        let (pixels, tail) = rest[3..].split_at(size * size * usize::from(channels));
        entries.insert((svg, size as u32, channels), pixels);
        data = tail;
    }
    entries
});

pub(crate) fn raster(svg: &'static str, size: u32, channels: u8) -> Option<&'static [u8]> {
    RASTERS.get(&(svg.as_bytes(), size, channels)).copied()
}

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
        let [_, r, g, b] = self.color.to_be_bytes();
        if let Some(mask) = raster(self.source, size, 1) {
            return mask.iter().flat_map(|&a| [r, g, b, a]).collect();
        }
        let mut bytes = render(self.source, size).take();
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
        macro_rules! mask {
            ($name:literal) => {{
                const SVG: &str = include_str!(concat!("../../../icons/", $name, ".svg"));
                static ALPHA: LazyLock<Vec<u8>> = LazyLock::new(|| {
                    render(SVG, 20)
                        .data()
                        .chunks_exact(4)
                        .map(|pixel| pixel[3])
                        .collect()
                });
                raster(SVG, 20, 1).unwrap_or_else(|| ALPHA.as_slice())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raster_sources_match_the_current_icons() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../icons");
        let mut icons = std::collections::HashSet::new();
        for folder in ["", "xp", "macos"] {
            for entry in std::fs::read_dir(root.join(folder)).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().is_some_and(|ext| ext == "svg") {
                    icons.insert(std::fs::read(path).unwrap());
                }
            }
        }
        for &(source, _, _) in RASTERS.keys() {
            assert!(
                icons.contains(source),
                "请运行 scripts/export-icons.sh 更新图标"
            );
        }
        assert!(raster(crate::title::APP_ICON, 22, 4).is_some());
        for theme in ["dark", "light", "macos", "xp"] {
            for button in crate::title::BUTTONS {
                for maximized in [true, false] {
                    let icon = button.icon(theme, maximized);
                    let size = if theme == "macos" { 10 } else { 14 };
                    assert!(raster(icon.source, size, 1).is_some());
                }
            }
        }
    }
}
