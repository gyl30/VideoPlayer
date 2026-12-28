//! 键位、帮助文字和搜索别名来自同一张表。面板导航和文本编辑优先处理按键。
use crate::Action::{self, *};

struct Binding(
    &'static str,
    &'static [(&'static str, Action)],
    &'static str,
);

const GROUPS: &[(&str, &[Binding])] = &[
    (
        "常用操作",
        &[
            Binding("播放 / 暂停", &[("Space", Toggle)], ""),
            Binding(
                "快退 / 快进 15 秒",
                &[("Left", Back), ("Right", Forward)],
                "",
            ),
            Binding(
                "音量增加 / 减少 5%（最高 150%）",
                &[("Up", Scroll(1.)), ("Down", Scroll(-1.))],
                "",
            ),
            Binding(
                "切换全屏",
                &[("F", Fullscreen), ("F11", Fullscreen)],
                "全屏播放",
            ),
            Binding("退出全屏", &[("Esc", ExitFullscreen)], "Escape"),
            Binding(
                "上一帧 / 下一帧",
                &[(",", Step(false)), (".", Step(true))],
                "逐帧",
            ),
            Binding(
                "上一章 / 下一章",
                &[("PageUp", Chapter(false)), ("PageDown", Chapter(true))],
                "章节 PgUp PgDn",
            ),
            Binding(
                "AB 循环（起点 → 终点 → 取消）",
                &[("L", LoopMark)],
                "AB循环",
            ),
        ],
    ),
    (
        "字幕与声音",
        &[
            Binding("显示 / 隐藏字幕", &[("Ctrl+T", Subtitles)], "开关字幕"),
            Binding(
                "字幕提前 / 推后 0.2 秒",
                &[("[", SubtitleDelay(-200)), ("]", SubtitleDelay(200))],
                "字幕延迟",
            ),
            Binding(
                "声音提前 / 推后 0.1 秒",
                &[("Ctrl+[", AudioDelay(-100)), ("Ctrl+]", AudioDelay(100))],
                "音频延迟",
            ),
        ],
    ),
    (
        "文件与列表",
        &[
            Binding("打开文件或文件夹", &[("Ctrl+O", OpenMenu)], "打开媒体"),
            Binding("最近播放", &[("Ctrl+H", History)], "历史记录"),
            Binding("切换播放顺序", &[("Ctrl+L", CycleOrder)], "列表循环"),
            Binding("保存截图", &[("Ctrl+Shift+S", Screenshot)], "截屏"),
        ],
    ),
    (
        "窗口与帮助",
        &[
            Binding("窗口置顶", &[("T", OnTop)], "始终在前"),
            Binding("显示 / 隐藏媒体信息", &[("Ctrl+I", Info)], "媒体信息浮层"),
            Binding("打开当前区域的菜单", &[("Shift+F10", Menu)], "右键菜单"),
            Binding("快捷键说明", &[("?", Help)], "帮助 ？"),
        ],
    ),
];

const EXTRA: &[(&str, Action)] = &[
    ("MediaPlayPause", Toggle),
    ("MediaPause", Pause),
    ("MediaStop", Stop),
    ("MediaTrackPrevious", Previous),
    ("MediaTrackNext", Next),
];

fn bindings() -> impl Iterator<Item = &'static (&'static str, Action)> {
    GROUPS
        .iter()
        .flat_map(|(_, group)| *group)
        .flat_map(|entry| entry.1)
        .chain(EXTRA)
}

pub struct HelpRow {
    pub group: &'static str,
    pub column: usize,
    pub label: &'static str,
    pub keys: String,
}

pub fn help_rows(query: &str) -> impl Iterator<Item = HelpRow> {
    let query = query.to_lowercase().replace(' ', "");
    let letter = query.len() == 1 && query.as_bytes()[0].is_ascii_alphabetic();
    GROUPS
        .iter()
        .enumerate()
        .flat_map(|(index, &(group, entries))| {
            entries.iter().map(move |entry| (index, group, entry))
        })
        .filter_map(move |(index, group, Binding(label, bindings, aliases))| {
            let mut keys = bindings
                .iter()
                .map(|&(key, _)| match key {
                    "Space" => "空格",
                    "Left" => "←",
                    "Right" => "→",
                    "Up" => "↑",
                    "Down" => "↓",
                    key => key,
                })
                .collect::<Vec<_>>()
                .join(" / ");
            if matches!(bindings.first(), Some((_, Fullscreen))) {
                keys.push_str(" / 双击画面");
            }
            let matches = if letter {
                keys.split(['+', ' '])
                    .any(|k| k.eq_ignore_ascii_case(&query))
            } else {
                query.is_empty()
                    || format!("{group}{label}{keys}{aliases}")
                        .to_lowercase()
                        .replace(' ', "")
                        .contains(&query)
                    || bindings
                        .iter()
                        .any(|(key, _)| key.to_lowercase().contains(&query))
            };
            matches.then_some(HelpRow {
                group,
                column: index / 2,
                label,
                keys,
            })
        })
}

pub fn filtered_help(query: &str) -> impl Iterator<Item = String> {
    help_rows(query).map(|row| format!("{}   {}", row.label, row.keys))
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
    fn help_and_extra_bindings_match_the_player_shortcuts() {
        assert_eq!(help_rows("").count(), 19);
        assert_eq!(
            filtered_help("Right").next().unwrap(),
            "快退 / 快进 15 秒   ← / →"
        );
        assert_eq!(
            filtered_help("F11").next().unwrap(),
            "切换全屏   F / F11 / 双击画面"
        );
        for query in ["Space", "ctrl + shift + s", "字幕提前", "F11", "右键菜单"] {
            assert_eq!(help_rows(query).count(), 1, "{query}");
        }
        assert_eq!(help_rows("T").count(), 2);
        assert_eq!(help_rows("不存在的功能").count(), 0);
        assert!(matches!(lookup("ctrl+o"), Some(OpenMenu)));
        assert!(matches!(lookup("shift+f10"), Some(Menu)));
        assert!(matches!(lookup("←"), Some(Back)));
        for key in ["ctrl+p", "ctrl+shift+o", "m", "f10"] {
            assert!(lookup(key).is_none());
        }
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
