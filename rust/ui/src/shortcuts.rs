//! 键位和帮助来自同一张表。面板导航、文本编辑和原生控件优先处理自己的按键。
use crate::Action::{self, *};

struct Binding(&'static str, &'static [(&'static str, Action)]);

const BINDINGS: &[Binding] = &[
    Binding("打开文件", &[("Ctrl+O", Open)]),
    Binding("最近播放", &[("Ctrl+H", History)]),
    Binding("截图", &[("Ctrl+Shift+S", Screenshot)]),
    Binding("切换播放顺序", &[("Ctrl+L", CycleOrder)]),
    Binding("媒体信息浮层", &[("Ctrl+I", Info)]),
    Binding("显示 / 隐藏字幕", &[("Ctrl+T", Subtitles)]),
    Binding(
        "字幕提前 / 推后 0.2 秒",
        &[("[", SubtitleDelay(-200)), ("]", SubtitleDelay(200))],
    ),
    Binding(
        "声音提前 / 推后 0.1 秒",
        &[("Ctrl+[", AudioDelay(-100)), ("Ctrl+]", AudioDelay(100))],
    ),
    Binding("上一帧 / 下一帧", &[(",", Step(false)), (".", Step(true))]),
    Binding("设置 AB 循环起点、终点，再按取消", &[("L", LoopMark)]),
    Binding(
        "上一章 / 下一章",
        &[("PageUp", Chapter(false)), ("PageDown", Chapter(true))],
    ),
    Binding("显示快捷键说明", &[("?", Help)]),
    Binding("播放 / 暂停", &[("Space", Toggle)]),
    Binding("快退 / 快进 15 秒", &[("←", Back), ("→", Forward)]),
    Binding(
        "音量加 / 减，最大 150%",
        &[("↑", Scroll(1.)), ("↓", Scroll(-1.))],
    ),
    Binding("窗口置顶", &[("T", OnTop)]),
    Binding(
        "切换全屏，也可双击画面",
        &[("F", Fullscreen), ("F11", Fullscreen)],
    ),
    Binding("退出全屏", &[("Esc", ExitFullscreen)]),
    Binding("更多", &[("F10", Menu)]),
    Binding("播放列表", &[("Ctrl+P", Playlist)]),
    Binding("打开文件夹", &[("Ctrl+Shift+O", Folder)]),
    Binding("静音", &[("M", Mute)]),
    Binding("播放 / 暂停", &[("MediaPlayPause", Toggle)]),
    Binding("暂停", &[("MediaPause", Pause)]),
    Binding("停止", &[("MediaStop", Stop)]),
    Binding("上一项", &[("MediaTrackPrevious", Previous)]),
    Binding("下一项", &[("MediaTrackNext", Next)]),
];

pub fn help() -> impl ExactSizeIterator<Item = String> {
    BINDINGS.iter().map(|Binding(label, bindings)| {
        let keys = bindings
            .iter()
            .map(|(key, _)| *key)
            .collect::<Vec<_>>()
            .join(" / ");
        format!("{label}   {keys}")
    })
}

pub fn chord(name: &str, ctrl: bool, shift: bool, alt: bool) -> String {
    let ctrl = if ctrl { "Ctrl+" } else { "" };
    let alt = if alt { "Alt+" } else { "" };
    let shift = if shift && name != "?" { "Shift+" } else { "" };
    format!("{ctrl}{alt}{shift}{name}")
}

pub fn lookup(normalized: &str) -> Option<Action> {
    let key = match normalized {
        "escape" => "Esc",
        " " => "Space",
        "left" => "←",
        "right" => "→",
        "up" => "↑",
        "down" => "↓",
        "mediaplay" | "media play" | "toggle media play/pause" | "audioplay" | "xf86audioplay" => {
            "MediaPlayPause"
        }
        "media pause" | "audiopause" | "xf86audiopause" => "MediaPause",
        "media stop" | "audiostop" | "xf86audiostop" => "MediaStop",
        "media previous" | "audioprev" | "xf86audioprev" => "MediaTrackPrevious",
        "media next" | "audionext" | "xf86audionext" => "MediaTrackNext",
        "shift+ctrl+o" => "Ctrl+Shift+O",
        "shift+ctrl+s" => "Ctrl+Shift+S",
        "bracketleft" | "openbracket" => "[",
        "bracketright" | "closebracket" => "]",
        "ctrl+bracketleft" | "ctrl+openbracket" => "Ctrl+[",
        "ctrl+bracketright" | "ctrl+closebracket" => "Ctrl+]",
        "comma" => ",",
        "period" => ".",
        "shift+/" | "shift+slash" | "questionmark" => "?",
        name => name,
    };
    BINDINGS
        .iter()
        .flat_map(|group| group.1)
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map(|(_, action)| action.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modified_keys_do_not_trigger_plain_shortcuts() {
        let press =
            |name, ctrl, shift, alt| lookup(&chord(name, ctrl, shift, alt).to_ascii_lowercase());
        for key in ["Right", "Left", "Space", "F", "F11", "MediaPlay"] {
            assert!(press(key, false, true, false).is_none(), "Shift+{key}");
            assert!(press(key, false, false, true).is_none(), "Alt+{key}");
        }
        assert!(matches!(press("Right", false, false, false), Some(Forward)));
        assert!(matches!(press("?", false, true, false), Some(Help)));
        assert!(matches!(press("/", false, true, false), Some(Help)));
        assert!(matches!(press("s", true, true, false), Some(Screenshot)));
        assert!(matches!(
            press("[", true, false, false),
            Some(AudioDelay(-100))
        ));
        assert_eq!(chord("Tab", false, true, false), "Shift+Tab");
    }

    #[test]
    fn media_keys_do_not_claim_unrelated_shortcuts() {
        for key in [
            "pause",
            "break",
            "play",
            "stop",
            "ctrl+mediaplay",
            "shift+xf86audiopause",
        ] {
            assert!(lookup(key).is_none(), "{key}");
        }
    }

    #[test]
    fn shortcuts_are_unique_and_reachable() {
        let mut keys = std::collections::HashSet::new();
        for (name, _) in BINDINGS.iter().flat_map(|group| group.1) {
            let normalized = name.to_ascii_lowercase();
            assert!(lookup(&normalized).is_some());
            assert!(keys.insert(normalized));
        }
        assert!(matches!(lookup("right"), Some(Forward)));
        assert!(matches!(lookup("ctrl+bracketleft"), Some(AudioDelay(-100))));
    }
}
