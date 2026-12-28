//! 媒体选择器在播放画布内显示。目录读取及元数据查询留在后台线程。
mod layout;
use super::{PathBuf, Picker, library, mpsc};
use crate::Action;
pub(crate) use layout::{Control, Layout, Rect};
use player_ui::SurfaceEvent;
use std::{collections::BTreeSet, fs, io, path::Path};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Filter {
    #[default]
    Media,
    Video,
    Audio,
    All,
}

impl Filter {
    pub const OPTIONS: [Self; 4] = [Self::Media, Self::Video, Self::Audio, Self::All];

    pub fn label(self) -> &'static str {
        match self {
            Self::Media => "媒体文件",
            Self::Video => "视频文件",
            Self::Audio => "音频文件",
            Self::All => "所有文件",
        }
    }

    fn accepts(self, kind: Kind) -> bool {
        match kind {
            Kind::Directory => true,
            Kind::Audio => self != Self::Video,
            Kind::Video => self != Self::Audio,
            Kind::Other => self == Self::All,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Directory,
    Video,
    Audio,
    Other,
}

pub(crate) struct Entry {
    pub name: String,
    pub kind: Kind,
    pub bytes: u64,
    pub modified: i64,
}

impl Entry {
    pub fn description(&self) -> String {
        let ext = library::extension(Path::new(&self.name)).to_ascii_uppercase();
        match self.kind {
            Kind::Directory => "文件夹".into(),
            Kind::Audio => format!("{ext} 音频"),
            Kind::Video if ext == "MP4" => "MPEG-4 视频".into(),
            Kind::Video => format!("{ext} 视频"),
            Kind::Other => format!("{ext} 文件"),
        }
    }
}

enum Scan {
    Files(PathBuf, Vec<Entry>),
    Open(PathBuf),
}

fn scan(path: PathBuf, create: bool) -> io::Result<Scan> {
    if create {
        fs::create_dir(&path)?;
    }
    if path.is_file() {
        return Ok(Scan::Open(path));
    }
    let mut rows = vec![];
    for item in fs::read_dir(&path)? {
        let item = item?;
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let Ok(meta) = fs::metadata(item.path()) else {
            continue;
        };
        let ext = library::extension(Path::new(&name));
        let kind = if meta.is_dir() {
            Kind::Directory
        } else if !meta.is_file() {
            continue;
        } else if library::VIDEO.contains(&ext.as_str()) {
            Kind::Video
        } else if library::AUDIO.contains(&ext.as_str()) {
            Kind::Audio
        } else {
            Kind::Other
        };
        rows.push(Entry {
            name,
            kind,
            bytes: meta.len(),
            modified: meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |t| t.as_secs() as i64),
        });
    }
    Ok(Scan::Files(path, rows))
}

pub(crate) enum Outcome {
    Idle,
    Redraw,
    Close,
    Open(Vec<PathBuf>),
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Focus {
    #[default]
    Name,
    Location,
    Create,
    Files,
    Filters,
}

#[derive(Clone, Copy)]
enum Drag {
    Title(f64, f64),
    Scroll(f64),
}

pub(crate) struct MediaBrowser {
    origin: Option<(f64, f64)>,
    drag: Option<Drag>,
    pub(super) picker: Picker,
    pub dir: PathBuf,
    pub history: Vec<PathBuf>,
    pub position: usize,
    pub entries: Vec<Entry>,
    visible: Vec<usize>,
    pub filter: Filter,
    pub details: bool,
    pub selected: BTreeSet<usize>,
    pub scroll: usize,
    pub focus: Focus,
    pub draft: String,
    pub replace: bool,
    pub hover: Option<Control>,
    pub error: String,
    pub sort: usize,
    pub reverse: bool,
    cursor: Option<usize>,
    anchor: Option<usize>,
    pending: Option<mpsc::Receiver<io::Result<Scan>>>,
    destination: Option<usize>,
}

impl MediaBrowser {
    pub(super) fn new(picker: Picker, directory: Option<PathBuf>) -> Self {
        let dir = directory
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."));
        let mut browser = Self {
            origin: None,
            drag: None,
            picker,
            dir: dir.clone(),
            history: vec![],
            position: 0,
            entries: vec![],
            visible: vec![],
            filter: Filter::Media,
            details: true,
            selected: BTreeSet::new(),
            scroll: 0,
            focus: Focus::Name,
            draft: String::new(),
            replace: false,
            hover: None,
            error: String::new(),
            sort: 0,
            reverse: false,
            cursor: None,
            anchor: None,
            pending: None,
            destination: None,
        };
        browser.load(dir, None, false);
        browser
    }

    pub(crate) fn editing(&self) -> bool {
        matches!(self.focus, Focus::Name | Focus::Create | Focus::Location)
    }
    pub(crate) fn dragging_scrollbar(&self) -> bool {
        matches!(self.drag, Some(Drag::Scroll(_)))
    }
    pub(crate) fn loading(&self) -> bool {
        self.pending.is_some()
    }
    pub(crate) fn len(&self) -> usize {
        self.visible.len()
    }
    pub(crate) fn entry(&self, index: usize) -> &Entry {
        &self.entries[self.visible[index]]
    }

    fn load(&mut self, path: PathBuf, destination: Option<usize>, create: bool) {
        if self.loading() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.destination = destination;
        self.pending = Some(rx);
        self.error.clear();
        std::thread::spawn(move || {
            let _ = tx.send(scan(path, create));
        });
    }

    pub(super) fn poll(&mut self) -> Outcome {
        let Some(rx) = &self.pending else {
            return Outcome::Idle;
        };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return Outcome::Idle,
            Err(_) => Err(io::Error::other("读取目录失败")),
            Ok(result) => result,
        };
        self.pending = None;
        match result {
            Err(e) => self.error = format!("无法打开路径 · {e}"),
            Ok(Scan::Open(path)) => return Outcome::Open(vec![path]),
            Ok(Scan::Files(dir, entries)) => {
                if let Some(index) = self.destination.take() {
                    self.position = index;
                } else if self.history.get(self.position) != Some(&dir) {
                    self.history.truncate(self.position + 1);
                    self.history.push(dir.clone());
                    self.position = self.history.len() - 1;
                }
                self.dir = dir;
                self.entries = entries;
                self.rebuild();
                self.focus = Focus::Name;
            }
        }
        Outcome::Redraw
    }

    fn rebuild(&mut self) {
        self.visible = (0..self.entries.len())
            .filter(|&i| self.filter.accepts(self.entries[i].kind))
            .collect();
        let entries = &self.entries;
        self.visible.sort_by(|&a, &b| {
            let (a, b) = (&entries[a], &entries[b]);
            let order = match self.sort {
                1 => a.bytes.cmp(&b.bytes),
                2 => a.description().cmp(&b.description()),
                3 => a.modified.cmp(&b.modified),
                _ => a.name.cmp(&b.name),
            };
            (b.kind == Kind::Directory)
                .cmp(&(a.kind == Kind::Directory))
                .then(if self.reverse { order.reverse() } else { order })
        });
        self.selected.clear();
        self.anchor = None;
        self.cursor = None;
        self.scroll = 0;
        self.draft.clear();
        self.hover = None;
    }

    fn select(&mut self, index: usize, event: SurfaceEvent) {
        self.focus = Focus::Files;
        self.cursor = Some(index);
        let directory = self.entry(index).kind == Kind::Directory;
        if event == SurfaceEvent::Range && !directory {
            let a = self.anchor.unwrap_or(index);
            self.selected = (a.min(index)..=a.max(index))
                .filter(|&i| self.entry(i).kind != Kind::Directory)
                .collect();
        } else {
            if event != SurfaceEvent::Toggle
                || directory
                || self
                    .selected
                    .first()
                    .is_some_and(|&i| self.entry(i).kind == Kind::Directory)
            {
                self.selected.clear();
            }
            self.anchor = Some(index);
            if !self.selected.insert(index) {
                self.selected.remove(&index);
            }
        }
        self.describe_selection();
    }

    fn describe_selection(&mut self) {
        self.draft = match self.selected.len() {
            0 => String::new(),
            1 => self.entry(*self.selected.first().unwrap()).name.clone(),
            _ => self
                .selected
                .iter()
                .take(32)
                .map(|&i| format!("\"{}\"", self.entry(i).name))
                .collect::<Vec<_>>()
                .join(" "),
        };
    }

    fn accept(&mut self) -> Outcome {
        if self.focus == Focus::Create {
            let name = Path::new(&self.draft);
            if name.file_name() != Some(name.as_os_str()) {
                self.error = "请输入一个有效的文件夹名称".into();
            } else {
                self.load(self.dir.join(name), None, true);
            }
        } else if self.focus == Focus::Location || self.selected.is_empty() {
            if !self.draft.is_empty() {
                self.load(self.dir.join(&self.draft), None, false);
            }
        } else {
            let paths: Vec<_> = self
                .selected
                .iter()
                .map(|&i| self.dir.join(&self.entry(i).name))
                .collect();
            if self.entry(*self.selected.first().unwrap()).kind != Kind::Directory {
                return Outcome::Open(paths);
            }
            self.load(paths[0].clone(), None, false);
        }
        Outcome::Redraw
    }

    fn activate(&mut self, control: Control, event: SurfaceEvent) -> Outcome {
        use Control::*;
        self.error.clear();
        match control {
            Close => return Outcome::Close,
            Open => return self.accept(),
            Folder => return Outcome::Open(vec![self.dir.clone()]),
            Back | Forward => {
                let index =
                    self.position
                        .saturating_add_signed(if control == Back { -1 } else { 1 });
                if index != self.position
                    && let Some(path) = self.history.get(index)
                {
                    self.load(path.clone(), Some(index), false);
                }
            }
            Up => {
                if let Some(path) = self.dir.parent() {
                    self.load(path.to_owned(), None, false);
                }
            }
            Home => {
                if let Some(home) = directories::UserDirs::new() {
                    self.load(home.home_dir().to_owned(), None, false);
                }
            }
            Computer => {
                if let Some(path) = self.dir.ancestors().last() {
                    self.load(path.to_owned(), None, false);
                }
            }
            Location | Name | Create => {
                if control == Location {
                    self.focus = Focus::Location;
                    self.draft = self.dir.to_string_lossy().into_owned();
                } else if control == Create {
                    self.focus = Focus::Create;
                    self.draft = "新建文件夹".into();
                } else {
                    if self.focus != Focus::Name {
                        self.describe_selection();
                    }
                    self.focus = Focus::Name;
                }
                self.replace = true;
            }
            Details | List => self.details = control == Details,
            FilterMenu => self.focus = Focus::Filters,
            Option(filter) => {
                self.filter = filter;
                self.rebuild();
                self.focus = Focus::Files;
            }
            Column(i) => {
                self.reverse = self.sort == i && !self.reverse;
                self.sort = i;
                self.rebuild();
            }
            Row(i) => {
                self.select(i, event);
                if event == SurfaceEvent::Double {
                    return self.accept();
                }
            }
        }
        Outcome::Redraw
    }

    fn key(&mut self, key: &str, layout: &Layout) -> Outcome {
        let key = key
            .to_ascii_lowercase()
            .replace("arrow", "")
            .replace("control+", "ctrl+");
        if self.focus == Focus::Filters {
            let i = Filter::OPTIONS
                .iter()
                .position(|f| *f == self.filter)
                .unwrap_or(0);
            match key.as_str() {
                "up" | "down" => {
                    self.filter = Filter::OPTIONS[(i + if key == "up" { 3 } else { 1 }) % 4];
                    self.rebuild();
                }
                "enter" | "return" | "escape" | "esc" => self.focus = Focus::Files,
                _ => {}
            }
            return Outcome::Redraw;
        }
        let control = match key.as_str() {
            "esc" | "escape" => Control::Close,
            "enter" | "return" => Control::Open,
            "ctrl+l" | "alt+d" => Control::Location,
            "alt+left" => Control::Back,
            "alt+right" => Control::Forward,
            "alt+up" => Control::Up,
            "ctrl+shift+n" => Control::Create,
            "tab" | "shift+tab" if self.focus == Focus::Name => Control::FilterMenu,
            "tab" | "shift+tab" => Control::Name,
            "ctrl+a" if self.editing() => {
                self.replace = true;
                return Outcome::Redraw;
            }
            "ctrl+a" => {
                self.selected = (0..self.len())
                    .filter(|&i| self.entry(i).kind != Kind::Directory)
                    .collect();
                self.describe_selection();
                return Outcome::Redraw;
            }
            "backspace" | "delete" if self.editing() => {
                if self.replace {
                    self.draft.clear();
                } else if let Some((i, _)) = self.draft.grapheme_indices(true).next_back() {
                    self.draft.truncate(i);
                }
                self.replace = false;
                self.selected.clear();
                self.error.clear();
                return Outcome::Redraw;
            }
            "backspace" => Control::Up,
            "up" | "down" | "home" | "end" | "pageup" | "pagedown" | "shift+up" | "shift+down"
                if self.len() > 0 =>
            {
                let capacity = layout.capacity();
                let i = self.cursor.unwrap_or(0);
                let next = match key.as_str() {
                    "home" => 0,
                    "end" => self.len() - 1,
                    "pageup" => i.saturating_sub(capacity),
                    "pagedown" => i + capacity,
                    "up" | "shift+up" => i.saturating_sub(1),
                    _ => self.cursor.map_or(0, |i| i + 1),
                }
                .min(self.len() - 1);
                self.select(
                    next,
                    if key.starts_with("shift") {
                        SurfaceEvent::Range
                    } else {
                        SurfaceEvent::Down
                    },
                );
                self.scroll = self.scroll.clamp((next + 1).saturating_sub(capacity), next);
                return Outcome::Redraw;
            }
            _ => return Outcome::Idle,
        };
        self.activate(control, SurfaceEvent::Down)
    }

    pub(super) fn input(&mut self, action: Action, size: (u32, u32), theme: &str) -> Outcome {
        let layout = Layout::new(self, size, theme);
        self.scroll = layout.scroll;
        if self.loading() {
            return match action {
                Action::Key(s)
                    if s.eq_ignore_ascii_case("escape") || s.eq_ignore_ascii_case("esc") =>
                {
                    Outcome::Close
                }
                Action::Pointer(x, y) if layout.hit(self, x, y) == Some(Control::Close) => {
                    Outcome::Close
                }
                _ => Outcome::Idle,
            };
        }
        match action {
            Action::Key(s) => self.key(&s, &layout),
            Action::Text(text) if self.editing() => {
                if std::mem::take(&mut self.replace) {
                    self.draft.clear();
                }
                self.selected.clear();
                self.error.clear();
                for c in text.chars().filter(|c| !c.is_control()) {
                    if self.draft.len() >= 4096 {
                        break;
                    }
                    self.draft.push(c);
                }
                Outcome::Redraw
            }
            Action::Scroll(step) => {
                let amount = if step > 0. { -3 } else { 3 };
                self.scroll = self
                    .scroll
                    .saturating_add_signed(amount)
                    .min(self.len().saturating_sub(layout.capacity()));
                Outcome::Redraw
            }
            Action::Surface(SurfaceEvent::Down, x, y) if self.focus != Focus::Filters => {
                let Rect(left, top, w, _) = layout.bounds;
                let (x, y) = (x * size.0 as f64 - left, y * size.1 as f64 - top);
                if let Some((track, thumb)) = layout.scrollbar(self.len())
                    && track.contains(x, y)
                {
                    if (thumb.1..thumb.1 + thumb.3).contains(&y) {
                        self.drag = Some(Drag::Scroll(y - thumb.1));
                    } else {
                        let step = layout.capacity() as isize;
                        self.scroll = self
                            .scroll
                            .saturating_add_signed(if y < thumb.1 { -step } else { step })
                            .min(self.len() - layout.capacity());
                    }
                    return Outcome::Redraw;
                }
                if (0. ..w).contains(&x)
                    && (0. ..layout.title.height as f64).contains(&y)
                    && !layout.title.dialog_close(w).contains(&x)
                {
                    self.drag = Some(Drag::Title(x, y));
                }
                Outcome::Idle
            }
            Action::Surface(SurfaceEvent::Up | SurfaceEvent::Leave, ..) => {
                self.drag = None;
                self.hover = None;
                Outcome::Redraw
            }
            Action::Surface(SurfaceEvent::Move, x, y) if x.is_finite() && y.is_finite() => {
                match self.drag {
                    Some(Drag::Title(dx, dy)) => {
                        self.origin = Some((
                            (x * size.0 as f64 - dx).round(),
                            (y * size.1 as f64 - dy).round(),
                        ));
                        return Outcome::Redraw;
                    }
                    Some(Drag::Scroll(grab)) => {
                        if let Some((track, thumb)) = layout.scrollbar(self.len()) {
                            let top = y * size.1 as f64 - layout.bounds.1 - grab - track.1;
                            let fraction = (top / (track.3 - thumb.3)).clamp(0., 1.);
                            self.scroll = (fraction * (self.len() - layout.capacity()) as f64)
                                .round() as usize;
                        }
                        return Outcome::Redraw;
                    }
                    None => {}
                }
                let hover = layout.hit(self, x, y);
                if self.hover == hover {
                    return Outcome::Idle;
                }
                self.hover = hover;
                Outcome::Redraw
            }
            Action::Pointer(x, y)
            | Action::Surface(
                SurfaceEvent::Double | SurfaceEvent::Toggle | SurfaceEvent::Range,
                x,
                y,
            ) => {
                let event = if let Action::Surface(e, ..) = action {
                    e
                } else {
                    SurfaceEvent::Down
                };
                if let Some(control) = layout.hit(self, x, y) {
                    return self.activate(control, event);
                }
                if self.focus == Focus::Filters {
                    self.focus = Focus::Files;
                }
                Outcome::Redraw
            }
            _ => Outcome::Idle,
        }
    }
}

#[cfg(test)]
mod tests;
