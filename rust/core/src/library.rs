use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const MEDIA: &[&str] = &[
    "mp3", "flac", "wav", "aac", "ogg", "m4a", "opus", "wma", "ape", "mp4", "mkv", "avi", "mov",
    "flv", "webm", "m4v", "wmv", "ts", "mts", "m2ts", "mpg", "mpeg", "vob", "3gp", "ogv", "rm",
    "rmvb",
];
pub const SUBS: &[&str] = &["srt", "ass", "ssa", "vtt"];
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
    path.canonicalize().ok()
}

fn media(path: &Path) -> bool {
    let ext = extension(path);
    if !MEDIA.contains(&ext.as_str()) || !path.is_file() {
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
        let Ok(p) = p.canonicalize() else { continue };
        if p.is_dir() {
            let start = files.len();
            files.extend(
                walkdir::WalkDir::new(p)
                    .into_iter()
                    .filter_map(Result::ok)
                    .filter(|e| e.file_type().is_file() && media(e.path()))
                    .map(|e| e.into_path()),
            );
            files[start..].sort_by(|a, b| a.file_name().cmp(&b.file_name()).then(a.cmp(b)));
        } else if media(&p) {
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
    files.sort();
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
    pub name: String,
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
    pub fn add(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        self.selected = self
            .files
            .iter()
            .position(|p| p == &files[0])
            .unwrap_or(self.files.len());
        let mut known: HashSet<_> = self.files.iter().cloned().collect();
        self.files
            .extend(files.into_iter().filter(|p| known.insert(p.clone())));
    }
    pub fn remove(&mut self, paths: &HashSet<PathBuf>) {
        let before = self
            .files
            .iter()
            .take(self.selected)
            .filter(|p| !paths.contains(*p))
            .count();
        self.files.retain(|path| !paths.contains(path));
        self.shuffled.retain(|path| !paths.contains(path));
        self.positions.retain(|path, _| !paths.contains(path));
        self.selected = before.min(self.files.len().saturating_sub(1));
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
            let mut new: Vec<_> = self
                .files
                .iter()
                .filter(|p| p != &current && known.insert(*p))
                .cloned()
                .collect();
            new.shuffle(&mut rand::rng());
            if !self.shuffled.contains(current) {
                self.shuffled.push(current.clone())
            }
            self.shuffled.extend(new);
            let index = self.shuffled.iter().position(|p| p == current)?;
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

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub lists: Vec<List>,
    pub active: usize,
    pub history: Vec<PathBuf>,
    pub order: Order,
    pub theme: String,
    pub volume: u32,
    pub playlist_width: u32,
    pub speed: usize,
    pub hardware: bool,
    pub deinterlace: bool,
    pub audio_language: String,
    pub sub_language: String,
}
impl Default for Library {
    fn default() -> Self {
        Self {
            lists: vec![List::new("默认播放列表".into())],
            active: 0,
            history: Vec::new(),
            order: Order::Once,
            theme: "dark".into(),
            volume: 80,
            playlist_width: 260,
            speed: 2,
            hardware: true,
            deinterlace: true,
            audio_language: String::new(),
            sub_language: String::new(),
        }
    }
}
impl Library {
    pub fn load(dir: &Path) -> Self {
        let mut lib: Self = fs::read(dir.join("library.json"))
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        if lib.lists.is_empty() {
            return Self::default();
        }
        lib.active = lib.active.min(lib.lists.len() - 1);
        lib.speed = lib.speed.min(5);
        lib.volume = lib.volume.min(150);
        lib.playlist_width = lib.playlist_width.clamp(220, 480);
        for list in &mut lib.lists {
            list.selected = list.selected.min(list.files.len().saturating_sub(1))
        }
        lib
    }
    pub fn save(&self, dir: &Path) -> anyhow::Result<()> {
        fs::create_dir_all(dir)?;
        let mut f = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut f, self)?;
        f.flush()?;
        f.persist(dir.join("library.json"))?;
        Ok(())
    }
    pub fn list(&self) -> &List {
        &self.lists[self.active]
    }
    pub fn list_mut(&mut self) -> &mut List {
        &mut self.lists[self.active]
    }
    pub fn record(&mut self, path: &Path) {
        self.history.retain(|p| p != path);
        self.history.insert(0, path.to_owned());
        self.history.truncate(100);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
                assert_eq!(list.positions.len(), kept.len());
                for &(i, path) in &kept {
                    assert_eq!(list.positions[path], i as u64);
                }
                assert!(list.shuffled.iter().all(|p| list.files.contains(p)));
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
