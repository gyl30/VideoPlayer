#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub background: u32,
    pub text: u32,
    pub accent: u32,
    pub selected: u32,
    pub on_accent: u32,
    pub disabled: u32,
    pub danger: u32,
}
impl Colors {
    pub fn for_theme(name: &str) -> Self {
        let (background, text, accent, selected) = palette(name);
        let dark = background == 0x1a1c1f;
        Self {
            background,
            text,
            accent,
            selected,
            on_accent: if dark { 0x101915 } else { 0xffffff },
            disabled: if dark { 0x777f85 } else { 0x82868b },
            danger: if dark { 0xff9389 } else { 0x9a261e },
        }
    }
}
/// 按顺序返回背景、文字、强调色和选中背景，均为 RGB。
pub fn palette(theme: &str) -> (u32, u32, u32, u32) {
    match theme {
        "light" => (0xf6f7f8, 0x20252a, 0x087848, 0xddefe5),
        "xp" => (0xece9d8, 0x142342, 0x204fc0, 0xc8daff),
        "macos" => (0xe9ebed, 0x20232a, 0x0059bb, 0xcddff4),
        _ => (0x1a1c1f, 0xeeeeee, 0x28d588, 0x293c36),
    }
}
