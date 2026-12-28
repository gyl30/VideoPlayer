#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub background: u32,
    pub seek_row: u32,
    pub slider_groove: u32,
    pub splitter: u32,
    pub splitter_border: u32,
    pub splitter_hover: u32,
    pub text: u32,
    pub accent: u32,
    pub selected: u32,
    pub on_accent: u32,
    pub disabled: u32,
    pub danger: u32,
    pub warning: u32,
}
impl Colors {
    pub fn for_theme(name: &str) -> Self {
        let (background, text, accent, selected) = palette(name);
        let dark = background == 0x191c21;
        let (seek_row, slider_groove) = match name {
            "light" => (0xffffff, 0xc4c8cc),
            "xp" => (0xece9d8, 0xf0efe6),
            "macos" => (0xd6d6d6, 0xececec),
            _ => (0x191c21, 0x515965),
        };
        let (splitter, splitter_border, splitter_hover) = match name {
            "light" => (0xf7f8f9, 0xe1e4e7, 0xdfe2e5),
            "xp" => (0xece9d8, 0xaca899, 0xc1d2ee),
            "macos" => (0xd6dde5, 0x8a8a8a, 0xb9c6d6),
            _ => (0x191c21, 0x2a3038, 0x383f49),
        };
        Self {
            background,
            seek_row,
            slider_groove,
            splitter,
            splitter_border,
            splitter_hover,
            text,
            accent,
            selected,
            on_accent: if dark { 0x111111 } else { 0xffffff },
            disabled: if dark { 0x777f85 } else { 0x82868b },
            warning: match name {
                "light" => 0x975300,
                "xp" => 0x884800,
                "macos" => 0x643300,
                _ => 0xe5a83b,
            },
            danger: if dark { 0xff9389 } else { 0x9a261e },
        }
    }
}
/// 按顺序返回背景、文字、强调色和选中背景，均为 RGB。
pub fn palette(theme: &str) -> (u32, u32, u32, u32) {
    match theme {
        "light" => (0xffffff, 0x1a1a1a, 0x087848, 0xddefe5),
        "xp" => (0xece9d8, 0x000000, 0x0046d5, 0xc8daff),
        "macos" => (0xe9ebed, 0x1a1a1a, 0x1d4f91, 0xcddff4),
        _ => (0x191c21, 0xf2f2f2, 0x41da98, 0x204039),
    }
}
