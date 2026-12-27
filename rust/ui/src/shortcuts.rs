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
    Binding("依次设置 AB 循环的起点、终点，再按取消", &[("L", LoopMark)]),
    Binding(
        "上一章 / 下一章",
        &[("PageUp", Chapter(false)), ("PageDown", Chapter(true))],
    ),
    Binding("显示快捷键说明", &[("?", Help)]),
    Binding("播放/暂停", &[("Space", Toggle)]),
    Binding("快退 / 快进 15 秒", &[("Left", Back), ("Right", Forward)]),
    Binding(
        "音量加 / 减，最大 150%",
        &[("Up", Scroll(1.)), ("Down", Scroll(-1.))],
    ),
    Binding("窗口置顶", &[("T", OnTop)]),
    Binding("切换全屏", &[("F", Fullscreen), ("F11", Fullscreen)]),
    Binding("退出全屏", &[("Esc", ExitFullscreen)]),
];

const EXTRA: &[(&str, Action)] = &[
    ("F10", Menu),
    ("Ctrl+P", Playlist),
    ("Ctrl+Shift+O", Folder),
    ("M", Mute),
    ("MediaPlayPause", Toggle),
    ("MediaPause", Pause),
    ("MediaStop", Stop),
    ("MediaTrackPrevious", Previous),
    ("MediaTrackNext", Next),
];

fn bindings() -> impl Iterator<Item = &'static (&'static str, Action)> {
    BINDINGS.iter().flat_map(|group| group.1).chain(EXTRA)
}

pub fn help() -> impl ExactSizeIterator<Item = String> {
    BINDINGS.iter().map(|Binding(label, bindings)| {
        let mut keys = bindings
            .iter()
            .map(|(key, _)| *key)
            .collect::<Vec<_>>()
            .join(" / ");
        if matches!(bindings.first(), Some((_, Fullscreen))) {
            keys.push_str(" / 双击画面");
        }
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
        "←" => "Left",
        "→" => "Right",
        "↑" => "Up",
        "↓" => "Down",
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
    bindings()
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
    fn help_lists_the_main_commands_and_keeps_extra_shortcuts_available() {
        let rows: Vec<_> = help().collect();
        assert_eq!(rows.len(), 18);
        assert_eq!(rows[13], "快退 / 快进 15 秒   Left / Right");
        assert_eq!(rows[16], "切换全屏   F / F11 / 双击画面");
        assert_eq!(rows[17], "退出全屏   Esc");
        assert!(matches!(lookup("←"), Some(Back)));
        assert!(matches!(lookup("ctrl+p"), Some(Playlist)));
        assert!(matches!(lookup("xf86audiopause"), Some(Pause)));
    }

    #[test]
    fn shortcuts_are_unique_and_reachable() {
        let mut keys = std::collections::HashSet::new();
        for (name, _) in bindings() {
            let normalized = name.to_ascii_lowercase();
            assert!(lookup(&normalized).is_some());
            assert!(keys.insert(normalized));
        }
        assert!(matches!(lookup("right"), Some(Forward)));
        assert!(matches!(lookup("ctrl+bracketleft"), Some(AudioDelay(-100))));
    }
}
