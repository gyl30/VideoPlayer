mod playlists;
#[cfg(target_os = "linux")]
mod qt;
pub use playlists::{History, ListId, Transfer};
use rand::{Rng, seq::SliceRandom};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
};

pub const DEFAULT_VOLUME: u32 = 80;
pub const AUDIO: &[&str] = &[
    "mp3", "flac", "wav", "aac", "ogg", "m4a", "opus", "wma", "ape",
];
pub const VIDEO: &[&str] = &[
    "mp4", "mkv", "avi", "mov", "flv", "webm", "m4v", "wmv", "ts", "mts", "m2ts", "mpg", "mpeg",
    "vob", "3gp", "ogv", "rm", "rmvb",
];
pub const SUBS: &[&str] = &["srt", "ass", "ssa"];
pub fn extension(p: &Path) -> String {
    p.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

pub fn argument(s: &str) -> Option<PathBuf> {
    let path = if s.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:")) {
        url::Url::parse(s).ok()?.to_file_path().ok()?
    } else {
        PathBuf::from(s)
    };
    std::path::absolute(path).ok().filter(|p| p.exists())
}

pub fn media(path: &Path) -> bool {
    let ext = extension(path);
    if !(VIDEO.contains(&ext.as_str()) || AUDIO.contains(&ext.as_str())) || !path.is_file() {
        return false;
    }
    if ext != "ts" {
        return true;
    }
    let mut buf = [0; 4096];
    let Ok(len) = File::open(path).and_then(|mut f| f.read(&mut buf)) else {
        return false;
    };
    [188, 192]
        .into_iter()
        .any(|n| (0..n).any(|i| i + 3 * n < len && (0..4).all(|j| buf[i + j * n] == 0x47)))
}

pub fn collect(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for p in paths {
        let Ok(p) = std::path::absolute(p) else {
            continue;
        };
        if p.is_dir() {
            let start = files.len();
            files.extend(
                walkdir::WalkDir::new(p)
                    .into_iter()
                    .filter_entry(|e| {
                        e.depth() == 0 || !e.file_name().as_encoded_bytes().starts_with(b".")
                    })
                    .filter_map(Result::ok)
                    .filter(|e| e.file_type().is_file() && media(e.path()))
                    .map(|e| e.into_path()),
            );
            files[start..].sort_by_cached_key(|path| {
                use cairo::glib::CollationKey;
                (
                    CollationKey::from(path.file_name().unwrap_or_default().to_string_lossy()),
                    CollationKey::from(path.to_string_lossy()),
                )
            });
        } else if p.is_file() {
            files.push(p)
        }
    }
    files.retain(|p| p.to_str().is_some());
    files
}

pub fn subtitles(p: &Path) -> Vec<PathBuf> {
    let Some(base) = p.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let mut files: Vec<_> = p
        .parent()
        .and_then(|dir| dir.read_dir().ok())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|path| {
            if !SUBS.contains(&extension(path).as_str()) || !path.is_file() {
                return false;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                return false;
            };
            stem == base
                || stem
                    .strip_prefix(base)
                    .and_then(|s| s.strip_prefix('.'))
                    .is_some_and(|s| {
                        !s.is_empty()
                            && s.chars().count() <= 20
                            && !s.contains(['.', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9'])
                    })
        })
        .collect();
    files.sort_by(|a, b| {
        (a.file_stem() != p.file_stem())
            .cmp(&(b.file_stem() != p.file_stem()))
            .then(a.cmp(b))
    });
    files
}

#[derive(Serialize, Deserialize, Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    #[default]
    Once,
    Sequential,
    All,
    One,
    Shuffle,
}
impl Order {
    pub const ALL: [Order; 5] = [
        Self::Once,
        Self::Sequential,
        Self::All,
        Self::One,
        Self::Shuffle,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Once => "播完停止",
            Self::Sequential => "顺序播放",
            Self::All => "列表循环",
            Self::One => "单曲循环",
            Self::Shuffle => "随机播放",
        }
    }
}

#[derive(Serialize, Deserialize, Default)]
pub struct List {
    #[serde(default)]
    pub id: ListId,
    pub name: String,
    #[serde(default)]
    pub collapsed: bool,
    pub files: Vec<PathBuf>,
    pub selected: usize,
    pub positions: HashMap<PathBuf, u64>,
    #[serde(skip)]
    shuffled: Vec<PathBuf>,
}
impl List {
    pub fn new(name: String) -> Self {
        Self {
            name,
            ..Self::default()
        }
    }
    pub fn add(&mut self, files: Vec<PathBuf>) -> Option<usize> {
        let first = files.first()?;
        let index = self
            .files
            .iter()
            .position(|p| p == first)
            .unwrap_or(self.files.len());
        let mut known: HashSet<_> = self.files.iter().cloned().collect();
        self.files
            .extend(files.into_iter().filter(|p| known.insert(p.clone())));
        Some(index)
    }
    pub fn choose(&mut self, index: usize, order: Order, playing: bool) {
        let previous = self.selected;
        self.selected = index;
        if order == Order::Shuffle && previous != index && (playing || !self.shuffled.is_empty()) {
            self.place_in_shuffle(self.files[previous].clone(), playing);
        }
    }
    // 正在播放时排在当前项之后。仅高亮时插在它之前，避免把未播项当成历史。
    fn place_in_shuffle(&mut self, previous: PathBuf, playing: bool) {
        let current = &self.files[self.selected];
        if current == &previous {
            return;
        }
        self.shuffled.retain(|p| p != current);
        if let Some(i) = self.shuffled.iter().position(|p| p == &previous) {
            self.shuffled
                .insert(i + usize::from(playing), current.clone());
        } else if playing {
            self.shuffled = vec![previous, current.clone()];
        }
    }
    pub fn remove(&mut self, paths: &HashSet<PathBuf>) {
        let removed = self
            .files
            .get(self.selected)
            .filter(|p| paths.contains(*p))
            .cloned();
        let before = self
            .files
            .iter()
            .take(self.selected)
            .filter(|p| !paths.contains(*p))
            .count();
        self.files.retain(|path| !paths.contains(path));
        self.selected = before.min(self.files.len().saturating_sub(1));
        if let Some(previous) = removed
            && !self.files.is_empty()
            && !self.shuffled.is_empty()
        {
            self.place_in_shuffle(previous, false);
        }
        self.shuffled.retain(|path| !paths.contains(path));
    }
    fn insert_pending(&mut self, first: usize, mut new: Vec<PathBuf>, rng: &mut impl Rng) {
        if new.is_empty() {
            return;
        }
        new.shuffle(rng);
        // 按剩余数量抽取两组，保留原队列相对顺序，批量追加时只遍历一次。
        let mut pending = self.shuffled.split_off(first).into_iter();
        while !new.is_empty() && pending.len() > 0 {
            let inserted = rng.random_range(0..new.len() + pending.len()) < new.len();
            self.shuffled.push(if inserted {
                new.pop().unwrap()
            } else {
                pending.next().unwrap()
            });
        }
        self.shuffled.extend(pending);
        self.shuffled.extend(new);
    }

    pub fn navigation(&self, order: Order) -> (bool, bool) {
        if self.files.len() < 2 {
            return (false, false);
        }
        match order {
            Order::All => (true, true),
            Order::Shuffle => {
                let current = &self.files[self.selected];
                (
                    self.shuffled.first().is_some_and(|p| p != current),
                    self.files.iter().any(|p| p != current),
                )
            }
            _ => (self.selected > 0, self.selected + 1 < self.files.len()),
        }
    }
    pub fn adjacent(&mut self, order: Order, forward: bool, automatic: bool) -> Option<usize> {
        let current = self.files.get(self.selected)?;
        let n = self.files.len();
        if automatic {
            if order == Order::Once {
                return None;
            }
            if order == Order::One || n == 1 && matches!(order, Order::All | Order::Shuffle) {
                return Some(self.selected);
            }
        }
        if n == 1 {
            return None;
        }
        if order == Order::Shuffle {
            let mut known: HashSet<_> = self.shuffled.iter().collect();
            let new: Vec<_> = self
                .files
                .iter()
                .filter(|p| p != &current && known.insert(*p))
                .cloned()
                .collect();
            if !self.shuffled.contains(current) {
                self.shuffled.push(current.clone())
            }
            let index = self.shuffled.iter().position(|p| p == current)?;
            self.insert_pending(index + 1, new, &mut rand::rng());
            // 读取到重复路径时，随机序列可能比列表短。
            if self.shuffled.len() < 2 {
                return automatic.then_some(self.selected);
            }
            if forward && index + 1 == self.shuffled.len() {
                self.shuffled.rotate_right(1);
                self.shuffled[1..].shuffle(&mut rand::rng());
                return self.files.iter().position(|p| p == &self.shuffled[1]);
            }
            let dest = if forward {
                index + 1
            } else {
                index.checked_sub(1)?
            };
            return self.files.iter().position(|p| p == &self.shuffled[dest]);
        }
        match (forward, self.selected) {
            (true, i) if i + 1 < n => Some(i + 1),
            (false, i) if i > 0 => Some(i - 1),
            _ if order == Order::All => Some(if forward { 0 } else { n - 1 }),
            _ => None,
        }
    }
}

pub const SPEEDS: [f64; 6] = [0.5, 0.75, 1., 1.25, 1.5, 2.];

#[cfg(target_os = "linux")]
fn window_placement<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<player_x11::Placement>, D::Error> {
    let value = serde_json::Value::deserialize(input)?;
    Ok(serde_json::from_value(value).ok())
}

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub lists: Vec<List>,
    pub active: usize,
    #[serde(flatten)]
    pub history: History,
    pub order: Order,
    pub theme: String,
    light_theme: String,
    pub(crate) system_dark: Option<bool>,
    pub volume: u32,
    pub playlist_width: u32,
    #[cfg(target_os = "linux")]
    #[serde(default, deserialize_with = "window_placement")]
    pub window: Option<player_x11::Placement>,
    #[serde(skip)]
    rate: f64,
    pub hardware: bool,
    pub hide_subs: bool,
    pub deinterlace: bool,
    pub audio_language: String,
    pub audio_name: String,
    pub sub_language: String,
    pub sub_name: String,
}
impl Default for Library {
    fn default() -> Self {
        Self {
            lists: vec![List::new("默认列表".into())],
            active: 0,
            history: History::default(),
            order: Order::Once,
            theme: "dark".into(),
            light_theme: "light".into(),
            system_dark: None,
            volume: DEFAULT_VOLUME,
            playlist_width: 260,
            #[cfg(target_os = "linux")]
            window: None,
            rate: 1.,
            hardware: false,
            hide_subs: false,
            deinterlace: true,
            audio_language: String::new(),
            audio_name: String::new(),
            sub_language: String::new(),
            sub_name: String::new(),
        }
    }
}
impl Library {
    pub(crate) fn choose_theme(&mut self, theme: &str) {
        let light = if theme == "dark" { &self.theme } else { theme };
        if matches!(light, "light" | "xp" | "macos") {
            light.clone_into(&mut self.light_theme);
        }
        theme.clone_into(&mut self.theme);
    }

    // 仅在系统明暗变化时跟随，重复通知和同一模式下的重启保留手动选择。
    pub(crate) fn follow_system_theme(&mut self, dark: bool) -> bool {
        if self.system_dark == Some(dark) {
            return false;
        }
        self.system_dark = Some(dark);
        if dark {
            self.choose_theme("dark");
        } else if self.theme == "dark" {
            self.theme.clone_from(&self.light_theme);
        }
        true
    }

    pub fn rate(&self) -> f64 {
        self.rate
    }

    pub fn set_rate(&mut self, rate: f64) {
        self.rate = rate.clamp(0.5, 2.);
    }

    pub fn set_order(&mut self, order: Order) {
        if self.order == Order::Shuffle {
            for list in &mut self.lists {
                list.shuffled.clear();
            }
        }
        self.order = order;
    }

    pub fn load(dir: &Path) -> Self {
        let mut lib: Self = match fs::read(dir.join("library.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
            #[cfg(target_os = "linux")]
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                qt::import(dir).unwrap_or_default()
            }
            Err(_) => Self::default(),
        };
        if lib.lists.is_empty() {
            return Self::default();
        }
        if !matches!(lib.theme.as_str(), "dark" | "light" | "xp" | "macos") {
            lib.theme = "dark".into();
        }
        if !matches!(lib.light_theme.as_str(), "light" | "xp" | "macos") {
            lib.light_theme = "light".into();
        }
        lib.active = lib.active.min(lib.lists.len() - 1);
        lib.volume = lib.volume.min(100);
        lib.playlist_width = lib.playlist_width.clamp(220, 480);
        let mut ids = HashSet::new();
        for list in &mut lib.lists {
            while !ids.insert(list.id) {
                list.id = ListId::default();
            }
            list.selected = list.selected.min(list.files.len().saturating_sub(1))
        }
        lib
    }
    pub fn save(&self, dir: &Path) -> anyhow::Result<()> {
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        {
            let mut writer = BufWriter::new(&mut file);
            serde_json::to_writer(&mut writer, self)?;
            writer.flush()?;
        }
        file.persist(dir.join("library.json"))?;
        Ok(())
    }
    pub fn list(&self) -> &List {
        &self.lists[self.active]
    }
    pub fn list_mut(&mut self) -> &mut List {
        &mut self.lists[self.active]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "计时保存万条播放列表，使用 --ignored --nocapture 运行"]
    fn save_large_playlist() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::default();
        let list = lib.list_mut();
        list.files = (0..10_000)
            .map(|i| PathBuf::from(format!("/媒体/旅行剪辑/第{i:05}集 - 山川湖海.mkv")))
            .collect();
        list.selected = list.files.len() - 1;
        let current = list.files[list.selected].clone();
        lib.save(dir.path()).unwrap();
        lib.list_mut().positions.insert(current, 125);
        let start = std::time::Instant::now();
        lib.save(dir.path()).unwrap();
        let elapsed = start.elapsed();
        let restored = Library::load(dir.path());
        assert_eq!(restored.list().files, lib.list().files);
        assert_eq!(restored.list().selected, lib.list().selected);
        assert_eq!(restored.list().positions, lib.list().positions);
        println!("save_us={}", elapsed.as_micros());
    }

    #[test]
    fn system_theme_round_trip_survives_restart_and_duplicate_notifications() {
        for theme in ["light", "xp", "macos"] {
            let root = tempfile::tempdir().unwrap();
            let dir = root.path();
            fs::write(
                dir.join("library.json"),
                serde_json::json!({"theme": theme}).to_string(),
            )
            .unwrap();
            let mut lib = Library::load(dir);
            assert!(lib.follow_system_theme(true));
            assert_eq!(lib.theme, "dark");
            lib.save(dir).unwrap();
            let mut lib = Library::load(dir);
            assert!(!lib.follow_system_theme(true));
            assert_eq!(lib.theme, "dark");
            assert!(lib.follow_system_theme(false));
            assert_eq!(lib.theme, theme);
        }
    }

    #[test]
    fn manual_theme_survives_until_the_next_system_change() {
        let mut lib = Library::default();
        lib.follow_system_theme(false);
        assert_eq!(lib.theme, "light");
        lib.choose_theme("xp");
        lib.choose_theme("dark");
        assert!(!lib.follow_system_theme(false));
        assert_eq!(lib.theme, "dark");
        lib.follow_system_theme(true);
        lib.follow_system_theme(false);
        assert_eq!(lib.theme, "xp");
        lib.follow_system_theme(true);
        lib.choose_theme("macos");
        assert!(!lib.follow_system_theme(true));
        assert_eq!(lib.theme, "macos");
        lib.follow_system_theme(false);
        assert_eq!(lib.theme, "macos");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn invalid_geometry_preserves_playlists_and_history() {
        let dir = tempfile::tempdir().unwrap();
        let mut lib = Library::default();
        let file = dir.path().join("movie.webm");
        lib.list_mut().files.push(file.clone());
        lib.history.record(&file, lib.lists[0].id);
        let mut json = serde_json::to_value(&lib).unwrap();
        json["window"] = serde_json::json!({
            "normal": {"x": 50000, "y": 0, "width": 900, "height": 600}, "maximized": false
        });
        fs::write(dir.path().join("library.json"), json.to_string()).unwrap();
        let restored = Library::load(dir.path());
        assert!(restored.window.is_none());
        assert_eq!(restored.list().files, lib.list().files);
        assert_eq!(restored.history.paths, lib.history.paths);
    }

    #[test]
    fn scan_disambiguates_transport_streams_and_subtitles() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        for name in [
            "film.mp4",
            "film.2.srt",
            "film.zh.srt",
            "film.ass",
            "lib.ts",
        ] {
            fs::write(d.join(name), b"x").unwrap()
        }
        let mut head = [0; 768];
        for i in 0..4 {
            head[4 + i * 192] = 0x47
        }
        fs::write(d.join("news.ts"), head).unwrap();
        assert_eq!(
            collect(vec![d.to_owned()]),
            [d.join("film.mp4"), d.join("news.ts")]
        );
        assert_eq!(
            subtitles(&d.join("film.mp4")),
            [d.join("film.ass"), d.join("film.zh.srt")]
        );
        assert!(argument("https://example.invalid/movie.mp4").is_none());
    }
    #[cfg(unix)]
    #[test]
    fn explicit_paths_keep_symlink_identity_and_subtitles() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("a.webm");
        let alias = tmp.path().join("b.webm");
        let subtitle = tmp.path().join("b.srt");
        fs::write(&file, []).unwrap();
        fs::write(&subtitle, []).unwrap();
        std::os::unix::fs::symlink(&file, &alias).unwrap();
        assert_eq!(argument(alias.to_str().unwrap()), Some(alias.clone()));
        let input = vec![file, alias.clone(), subtitle.clone()];
        assert_eq!(collect(input.clone()), input);
        assert_eq!(subtitles(&alias), [subtitle]);
    }

    #[test]
    fn removal_preserves_surviving_files_and_positions() {
        let paths: Vec<_> = (0..7).map(|i| PathBuf::from(i.to_string())).collect();
        for mask in 0..1 << paths.len() {
            let (removed, kept): (Vec<_>, Vec<_>) = paths
                .iter()
                .enumerate()
                .partition(|(i, _)| mask & (1 << i) != 0);
            let removed: HashSet<_> = removed.into_iter().map(|(_, p)| p.clone()).collect();
            for selected in 0..paths.len() {
                let mut list = List::default();
                list.add([paths.clone(), paths.clone()].concat());
                list.selected = selected;
                list.positions = paths
                    .iter()
                    .enumerate()
                    .map(|(i, p)| (p.clone(), i as u64))
                    .collect();
                list.adjacent(Order::Shuffle, true, false);
                list.remove(&removed);
                let target = kept
                    .iter()
                    .find(|(i, _)| *i >= selected)
                    .or_else(|| kept.last());
                assert_eq!(list.files.get(list.selected), target.map(|(_, p)| *p));
                assert!(list.files.iter().eq(kept.iter().map(|(_, p)| *p)));
                assert_eq!(list.positions.len(), paths.len());
                for (i, path) in paths.iter().enumerate() {
                    assert_eq!(list.positions[path], i as u64);
                }
                assert!(list.shuffled.iter().all(|p| list.files.contains(p)));
            }
        }
    }

    #[test]
    fn shuffle_removal_skips_unplayed_history() {
        let order = Order::Shuffle;
        for remove_previous in [true, false] {
            let mut list = List::default();
            list.add(["a", "b", "c", "d"].map(PathBuf::from).into());
            list.selected = list.adjacent(order, true, false).unwrap();
            let current = list.files[list.selected].clone();
            let next = list.adjacent(order, true, false).unwrap();
            // 把原定下一首移到列表末尾，被删除项后继是另一首未播歌曲。
            list.files.swap(next, 3);
            list.selected = list.files.iter().position(|p| *p == current).unwrap();
            list.files.swap(1, list.selected);
            list.selected = 1;
            let mut removed = HashSet::from([current]);
            if remove_previous {
                removed.insert("a".into());
            }
            list.remove(&removed);
            assert_eq!(list.navigation(order).0, !remove_previous);
            let previous = list.adjacent(order, false, false);
            assert_eq!(previous, (!remove_previous).then_some(0));

            // 删除后仅高亮后继项。直接打开新文件时，高亮项仍未播放。
            let index = list.add(vec!["new".into()]).unwrap();
            list.choose(index, order, false);
            assert_eq!(list.adjacent(order, false, false), previous);
        }
    }

    #[test]
    fn shuffled_additions_can_precede_pending_tracks_without_disturbing_history() {
        use rand::{SeedableRng, rngs::StdRng};
        let mut observed = HashSet::new();
        let paths = ["a", "b", "c", "d", "e"].map(PathBuf::from);
        for seed in 0..64 {
            let mut list = List::default();
            list.add(paths.to_vec());
            list.selected = 1;
            list.shuffled = paths[..4].to_vec();
            list.insert_pending(2, vec![paths[4].clone()], &mut StdRng::seed_from_u64(seed));
            assert_eq!(list.adjacent(Order::Shuffle, false, false), Some(0));
            let mut order = Vec::new();
            for _ in 0..3 {
                list.selected = list.adjacent(Order::Shuffle, true, false).unwrap();
                order.push(list.selected);
            }
            observed.insert(order);
        }
        assert_eq!(
            observed,
            HashSet::from([vec![2, 3, 4], vec![2, 4, 3], vec![4, 2, 3]])
        );
    }

    #[test]
    fn reselecting_shuffle_starts_a_new_round() {
        let mut lib = Library::default();
        lib.set_order(Order::Shuffle);
        let list = lib.list_mut();
        list.files = vec!["a".into(), "b".into()];
        list.choose(1, Order::Shuffle, true);
        assert!(list.navigation(Order::Shuffle).0);
        lib.set_order(Order::Shuffle);
        assert!(!lib.list().navigation(Order::Shuffle).0);
    }

    #[test]
    fn fuzz_shuffle_edits() {
        use rand::{Rng, SeedableRng, rngs::StdRng, seq::IndexedRandom};
        let order = Order::Shuffle;
        for seed in crate::test_seeds() {
            let mut rng = StdRng::seed_from_u64(seed);
            let mut list = List::default();
            let size = rng.random_range(3..=12);
            let first = list
                .add((0..size).map(|i| PathBuf::from(i.to_string())).collect())
                .unwrap();
            list.choose(first, order, false);
            // 以实际播放过的路径为准，不预测随机排列。
            let mut history: Vec<PathBuf> = Vec::new();
            for step in 0..64 {
                let case = format!("VP_UI_SEED={seed} 第 {step} 步");
                let current = list.files[list.selected].clone();
                let pending: Vec<_> = list
                    .files
                    .iter()
                    .filter(|p| **p != current && !history.contains(p))
                    .cloned()
                    .collect();
                assert_eq!(
                    list.navigation(order),
                    (!history.is_empty(), true),
                    "{case}"
                );
                match rng.random_range(0..6) {
                    0 if !history.is_empty() => {
                        let next = list.selected;
                        list.selected = list.adjacent(order, false, false).expect(&case);
                        assert_eq!(list.files[list.selected], history.pop().unwrap(), "{case}");
                        assert_eq!(list.adjacent(order, true, false), Some(next), "{case}");
                    }
                    1 if list.files.len() > 2 => {
                        let removed = history
                            .iter()
                            .chain(&pending)
                            .nth(rng.random_range(0..list.files.len() - 1))
                            .unwrap()
                            .clone();
                        history.retain(|p| p != &removed);
                        list.remove(&HashSet::from([removed]));
                        assert_eq!(list.files[list.selected], current, "{case}");
                    }
                    op @ 2..=4 => {
                        let path = match op {
                            2 => history.choose(&mut rng).cloned(),
                            3 => pending.choose(&mut rng).cloned(),
                            _ => None,
                        }
                        .unwrap_or_else(|| PathBuf::from(format!("new-{step}")));
                        let index = list.add(vec![path.clone()]).unwrap();
                        list.choose(index, order, true);
                        assert_eq!(list.files[list.selected], path, "{case}");
                        history.retain(|p| p != &path);
                        history.push(current);
                    }
                    _ => {
                        if pending.is_empty() {
                            history.clear();
                        }
                        history.push(current);
                        list.selected = list.adjacent(order, true, rng.random()).expect(&case);
                        assert!(!history.contains(&list.files[list.selected]), "{case}");
                    }
                }
            }
        }
    }

    #[test]
    fn order_distinguishes_manual_and_automatic() {
        let mut duplicates = List {
            files: vec!["a".into(), "a".into()],
            ..List::default()
        };
        assert_eq!(duplicates.navigation(Order::Shuffle), (false, false));
        assert_eq!(duplicates.adjacent(Order::Shuffle, true, false), None);
        duplicates.files.push("b".into());
        assert_eq!(duplicates.adjacent(Order::Shuffle, true, false), Some(2));

        let mut l = List::default();
        l.add(["a", "b", "c", "b"].map(PathBuf::from).into());
        assert_eq!(l.files.len(), 3);
        assert_eq!(l.adjacent(Order::Once, true, true), None);
        assert_eq!(l.adjacent(Order::Once, true, false), Some(1));
        assert_eq!(l.adjacent(Order::One, true, true), Some(0));
        assert_eq!(l.adjacent(Order::All, false, false), Some(2));
        let second = l.adjacent(Order::Shuffle, true, true).unwrap();
        l.selected = second;
        assert_eq!(l.adjacent(Order::Shuffle, false, false), Some(0));
        let third = l.adjacent(Order::Shuffle, true, true).unwrap();
        assert_ne!(third, second);
        assert_ne!(third, 0);
    }
}
