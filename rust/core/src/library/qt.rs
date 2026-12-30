use super::{Library, List, Order};
use cairo::glib::{KeyFile, KeyFileFlags};
use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
};

// QSettings 的 QStringList 使用逗号分隔，含逗号或边界空白的元素用引号包围。
fn strings(raw: &str) -> Vec<String> {
    if matches!(raw, "@Invalid()" | "") {
        return Vec::new();
    }
    let mut quoted = false;
    let mut chars = raw.chars().peekable();
    let mut value = String::new();
    let mut items = vec![];
    while let Some(c) = chars.next() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                items.push(std::mem::take(&mut value));
                chars.next_if_eq(&' ');
            }
            '\\' => match chars.next() {
                Some('n') => value.push('\n'),
                Some('r') => value.push('\r'),
                Some('t') => value.push('\t'),
                Some(c @ ('"' | '\\')) => value.push(c),
                _ => return vec![],
            },
            _ => value.push(c),
        }
    }
    if quoted {
        return vec![];
    }
    items.push(value);
    items
}

fn path_key(path: &Path) -> String {
    use std::fmt::Write;
    let mut key = String::new();
    for &byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            key.push(byte as char);
        } else {
            write!(key, "%25{byte:02X}").unwrap();
        }
    }
    key
}

// QUrl 先将路径转成 UTF-8 百分号编码，QSettings 写入键时再将 % 转成 %25。
fn position_path(mut key: &str) -> Option<PathBuf> {
    let mut bytes = Vec::with_capacity(key.len());
    while let Some((plain, escaped)) = key.split_once('%') {
        bytes.extend_from_slice(plain.as_bytes());
        let (hex, rest) = escaped.strip_prefix("25")?.split_at_checked(2)?;
        bytes.push(u8::from_str_radix(hex, 16).ok()?);
        key = rest;
    }
    bytes.extend_from_slice(key.as_bytes());
    let path = String::from_utf8(bytes).ok()?;
    (path.starts_with('/') && !path.contains('\0')).then(|| path.into())
}

fn read_settings(file: &Path) -> Option<KeyFile> {
    const MAX_BYTES: u64 = 16 * 1024 * 1024;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        return None;
    }
    let file = std::fs::File::open(file).ok()?;
    let mut data = String::new();
    if file.take(MAX_BYTES + 1).read_to_string(&mut data).ok()? as u64 > MAX_BYTES
        || data.contains('\0')
    {
        return None;
    }
    let settings = KeyFile::new();
    settings.load_from_data(&data, KeyFileFlags::NONE).ok()?;
    Some(settings)
}

pub(super) fn import(dir: &Path) -> Option<Library> {
    if !dir.file_name()?.to_str()?.starts_with("videoplayer-") {
        return None;
    }
    let settings = read_settings(&dir.parent()?.join("gyl30/VideoPlayer.conf"))?;
    let get = |group: &str, key: &str| settings.value(group, key).unwrap_or_default();
    let mut lib = Library::default();
    let mut ids = HashMap::new();
    let mut order = strings(&get("playlists", "order"));
    if order.is_empty() {
        order.push(String::new());
    }
    lib.lists.clear();
    let active = get("playlists", "active");
    for id in order {
        if ids.contains_key(&id) || id.contains(['\\', '/']) {
            continue;
        }
        let field = |name: &str| {
            if id.is_empty() {
                get(
                    "playlist",
                    if name == "current_row" {
                        "currentRow"
                    } else {
                        name
                    },
                )
            } else {
                get("playlists", &format!(r"{id}\{name}"))
            }
        };
        let name = strings(&field("name"))
            .into_iter()
            .next()
            .filter(|s| !s.is_empty());
        let mut list = List::new(name.unwrap_or_else(|| "默认列表".into()));
        list.files = strings(&field("paths"))
            .into_iter()
            .map(PathBuf::from)
            .collect();
        list.collapsed = field("collapsed") == "true";
        list.selected = field("current_row").parse().unwrap_or_default();
        if id == active.as_str() {
            lib.active = lib.lists.len();
        }
        ids.insert(id, lib.lists.len());
        lib.lists.push(list);
    }
    if lib.lists.is_empty() {
        return None;
    }
    let mut legacy = HashMap::new();
    for key in settings.keys("playback").unwrap_or_default().iter() {
        let (id, suffix) = match key.strip_prefix("by_playlist\\") {
            Some(key) => {
                let Some((id, suffix)) = key.split_once('\\') else {
                    continue;
                };
                (Some(id), suffix)
            }
            None => (None, key.as_str()),
        };
        let Some(path) = suffix.strip_prefix("positions\\").and_then(position_path) else {
            continue;
        };
        let Ok(position) = get("playback", key).parse::<u64>() else {
            continue;
        };
        match id {
            Some(id) => {
                if let Some(&index) = ids.get(id) {
                    lib.lists[index].positions.insert(path, position);
                }
            }
            None => {
                legacy.insert(path, position);
            }
        }
    }
    for list in &mut lib.lists {
        for path in &list.files {
            if let Some(&pos) = legacy.get(path) {
                list.positions.entry(path.clone()).or_insert(pos);
            }
        }
    }
    for (path, pos) in legacy {
        lib.list_mut().positions.entry(path).or_insert(pos);
    }
    for raw in strings(&get("history", "order"))
        .into_iter()
        .take(100)
        .rev()
    {
        let path = Path::new(&raw);
        let key = format!(r"items\{}", path_key(path));
        let index = ids
            .get(get("history", &format!(r"{key}\playlist_id")).as_str())
            .copied()
            .unwrap_or(lib.active);
        let source = &mut lib.lists[index];
        if let Ok(pos) = get("history", &format!(r"{key}\position")).parse::<u64>() {
            source.positions.entry(path.to_owned()).or_insert(pos);
        }
        lib.history.record(path, source.id);
    }
    let track = |key| {
        let mut saved = strings(&get("playback", key)).into_iter();
        (
            saved.next().unwrap_or_default(),
            saved.next().unwrap_or_default(),
        )
    };
    (lib.audio_language, lib.audio_name) = track("audio_track");
    (lib.sub_language, lib.sub_name) = track("subtitle_track");
    if let Ok(order) = get("playback", "order").parse::<usize>() {
        lib.order = Order::ALL.get(order).copied().unwrap_or_default();
    }
    lib.volume = get("audio", "volume").parse().unwrap_or(lib.volume);
    lib.playlist_width = get("window", "playlist_width")
        .parse()
        .unwrap_or(lib.playlist_width);
    lib.hardware = get("playback", "hardware_decode_enabled") == "true";
    lib.deinterlace = get("playback", "deinterlace") != "false";
    lib.hide_subs = get("playback", "subtitles_visible") == "false";
    let theme = get("appearance", "theme");
    if matches!(theme.as_str(), "dark" | "light" | "xp" | "macos") {
        lib.theme = theme.to_string();
    }
    lib.light_theme = get("appearance", "light_theme").to_string();
    lib.system_dark = get("appearance", "system_dark").parse().ok();
    Some(lib)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_qsettings_once_preserving_library_and_distinct_positions() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("videoplayer-slint");
        let qt = root.path().join("gyl30");
        std::fs::create_dir(&qt).unwrap();
        std::fs::write(
            qt.join("VideoPlayer.conf"),
            r#"[appearance]
theme=dark
light_theme=macos
system_dark=true
[playlists]
order=a, b
active=b
a\name=甲
a\paths=/a.webm
b\name=乙
b\paths=/a.webm, "/电影,1.webm"
b\current_row=1
[playback]
order=3
positions\%252Fa.webm=81
by_playlist\b\positions\%252Fa.webm=12
[history]
order=/a.webm
items\%252Fa.webm\playlist_id=b
"#,
        )
        .unwrap();
        let mut lib = Library::load(&dir);
        assert_eq!(lib.theme, "dark");
        assert!(!lib.follow_system_theme(true));
        assert!(lib.follow_system_theme(false));
        assert_eq!(lib.theme, "macos");
        assert_eq!(lib.order, Order::One);
        assert_eq!(lib.list().name, "乙");
        assert_eq!(
            lib.list().files[lib.list().selected],
            Path::new("/电影,1.webm")
        );
        let film = Path::new("/a.webm");
        assert_eq!(lib.lists[0].positions[film], 81);
        assert_eq!(lib.list().positions[film], 12);
        assert_eq!(lib.recent_list(film), Some(1));
        lib.clear_history();
        lib.save(&dir).unwrap();
        assert!(Library::load(&dir).history.paths.is_empty());
    }

    #[test]
    fn imports_removed_tracks_history_fallback_and_track_preferences() {
        let root = tempfile::tempdir().unwrap();
        let qt = root.path().join("gyl30");
        std::fs::create_dir(&qt).unwrap();
        std::fs::write(
            qt.join("VideoPlayer.conf"),
            r#"[history]
items\%252F%25E7%2594%25B5%25E5%25BD%25B1%252C1%2525%2520%2523.webm\position=123
items\%252Ftest.webm\playlist_id=b
items\%252Ftest.webm\position=47
order=/test.webm

[playback]
audio_track=chi, "普通话, 解说"
by_playlist\a\positions\%252F%25E7%2594%25B5%25E5%25BD%25B1%252C1%2525%2520%2523.webm=123
subtitle_track=, 中英

[playlists]
a\paths=/测试.webm
b\paths=/韩语.webm, /实验.webm
order=a, b
"#,
        )
        .unwrap();
        let dir = root.path().join("videoplayer-slint");
        let mut lib = Library::load(&dir);
        let removed = Path::new("/电影,1% #.webm");
        assert!(!lib.list().files.iter().any(|path| path == removed));
        lib.list_mut().add(vec![removed.into()]);
        assert_eq!(lib.list().positions[removed], 123);
        assert_eq!(lib.lists[1].positions[Path::new("/test.webm")], 47);
        assert_eq!(lib.audio_language, "chi");
        assert_eq!(lib.audio_name, "普通话, 解说");
        assert_eq!(lib.sub_language, "");
        assert_eq!(lib.sub_name, "中英");
    }

    #[test]
    fn ignores_oversized_settings_and_invalid_bookmark_keys() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("VideoPlayer.conf");
        std::fs::File::create(&file)
            .unwrap()
            .set_len(16 * 1024 * 1024 + 1)
            .unwrap();
        assert!(read_settings(&file).is_none());
        for key in ["%252", "%252F%25FF", "%252F%2500", "relative"] {
            assert_eq!(position_path(key), None);
        }
    }
}
