use crate::{
    Action, Player, library,
    player::{SPEEDS, clock},
    view,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Closed,
    Main,
    List,
    Speed,
    Name(Option<usize>),
    History,
    Audio,
    Sub,
    Picture,
    Order,
    Chapters,
    Theme,
    Help,
    Manage,
    Batch,
    Delete(usize),
    Item(usize),
}
use Panel::*;

pub enum Choice {
    Show(Panel),
    Do(Action),
    Key(&'static str),
    Rate(usize),
    Play(usize),
    Recent(usize),
    Clear,
    ToggleAudio,
    Hardware,
    Deinterlace,
    Aspect(usize),
    Mode(library::Order),
    Style(&'static str),
    Chapter(usize),
    Track(&'static str, i32, String),
    Delay(bool, i32),
    Subtitle,
    External(std::path::PathBuf),
    Switch(usize),
    Remove(usize),
    Mark(usize),
    MarkAll,
    RemoveMarked,
    Width(i32),
    DropList(usize),
    ConfirmName,
    Move(usize, bool),
    MoveList(usize, bool),
}
pub struct Row(pub String, pub Choice);

impl Player {
    pub(crate) fn show(&mut self, p: Panel) {
        self.rows_cache = None;
        self.panel = if self.panel == p { Closed } else { p };
        self.scroll = 0;
        self.marked.clear();
        if let Name(i) = self.panel {
            self.draft = i
                .map(|i| self.lib.lists[i].name.clone())
                .unwrap_or_default()
        }
        self.dirty = true;
    }

    pub(crate) fn key(&mut self, key: &str) {
        let key = key
            .to_ascii_lowercase()
            .replace("control+", "ctrl+")
            .replace("arrow", "");
        if self.text_input() {
            match key.as_str() {
                "backspace" => {
                    self.draft.pop();
                }
                "enter" | "return" => self.pick(Choice::ConfirmName),
                "escape" | "esc" => self.show(Manage),
                _ => {}
            }
            self.dirty = true;
            return;
        }
        use Action::*;
        let action = match key.as_str() {
            "escape" | "esc" if self.panel != Closed => return self.show(Closed),
            "escape" | "esc" if self.state.fullscreen => Fullscreen,
            "f" | "f11" => Fullscreen,
            "space" | " " => Toggle,
            "left" => Back,
            "right" => Forward,
            "up" => Scroll(1.),
            "down" => Scroll(-1.),
            "m" => Mute,
            "ctrl+o" => Open,
            "ctrl+h" => return self.show(History),
            "ctrl+l" => {
                let idx = library::Order::ALL
                    .iter()
                    .position(|o| *o == self.lib.order)
                    .unwrap_or(0);
                return self.pick(Choice::Mode(
                    library::Order::ALL[(idx + 1) % library::Order::ALL.len()],
                ));
            }
            "ctrl+i" => {
                self.info = !self.info;
                self.dirty = true;
                return;
            }
            "ctrl+t" => {
                self.opts.hide_subs = !self.opts.hide_subs;
                self.apply();
                return self.toast(if self.opts.hide_subs {
                    "字幕已隐藏"
                } else {
                    "字幕已开启"
                });
            }
            "ctrl+shift+s" | "shift+ctrl+s" => return self.screenshot(),
            "t" => {
                self.state.on_top = !self.state.on_top;
                return;
            }
            "[" | "bracketleft" | "openbracket" => return self.shift(false, -200),
            "]" | "bracketright" | "closebracket" => return self.shift(false, 200),
            "ctrl+[" | "ctrl+bracketleft" | "ctrl+openbracket" => return self.shift(true, -100),
            "ctrl+]" | "ctrl+bracketright" | "ctrl+closebracket" => return self.shift(true, 100),
            "," | "comma" => return self.step(false),
            "." | "period" => return self.step(true),
            "pageup" => return self.chapter(false),
            "pagedown" => return self.chapter(true),
            "l" => return self.mark(),
            "?" | "shift+/" | "shift+slash" | "questionmark" => return self.show(Help),
            _ => return,
        };
        self.dispatch(action)
    }
    pub(crate) fn click(&mut self, x: f64, y: f64) {
        if self.panel == Closed {
            if self.session.is_none() {
                self.choose(false, false)
            }
            return;
        }
        let layout = view::Layout::new(self);
        let Some(i) = layout.hit(x, y) else {
            self.show(Closed);
            return;
        };
        let rows = self.rows_cache.take().unwrap_or_else(|| self.rows());
        if i < layout.capacity {
            if let Some(row) = rows.into_iter().nth(i + self.scroll) {
                if x > 1. - 48. / self.size.0 as f64
                    && let Choice::Play(j) = row.1
                {
                    self.show(Item(j))
                } else {
                    self.pick(row.1)
                }
            }
        } else if i == layout.capacity {
            self.scroll = self.scroll.saturating_sub(layout.capacity)
        } else if i == layout.capacity + 2 && self.scroll + layout.capacity < rows.len() {
            self.scroll += layout.capacity
        }
        self.dirty = true;
    }
    fn screenshot(&mut self) {
        let Some(pic) = self
            .session
            .as_ref()
            .filter(|_| !self.opts.audio_only)
            .and_then(|s| s.picture.as_ref())
        else {
            return self.toast("当前没有可截图的画面");
        };
        let name = std::path::Path::new(&self.state.title)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        let mut dialog = rfd::FileDialog::new().set_file_name(format!(
            "{name}_{}.png",
            clock(self.times().0).replace(':', "-")
        ));
        if let Some(dir) = directories::UserDirs::new()
            .and_then(|dirs| dirs.picture_dir().map(std::path::Path::to_path_buf))
        {
            dialog = dialog.set_directory(dir)
        }
        let Some(mut path) = dialog.add_filter("PNG", &["png"]).save_file() else {
            return;
        };
        if library::extension(&path) != "png" {
            path.as_mut_os_string().push(".png");
            if path.exists()
                && rfd::MessageDialog::new()
                    .set_title("覆盖截图")
                    .set_description(format!("{} 已存在，是否覆盖？", path.display()))
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    != rfd::MessageDialogResult::Yes
            {
                return;
            }
        }
        match view::screenshot(pic, &path) {
            Ok(()) => self.toast(format!("已保存 {}", path.display())),
            Err(e) => self.toast(e.to_string()),
        }
    }
    pub(crate) fn rows(&self) -> Vec<Row> {
        use Choice::*;
        let mut r = Vec::new();
        let mut add = |name: &str, c| r.push(Row(name.into(), c));
        let mark = |v: bool| if v { "● " } else { "" };
        match self.panel {
            Closed => {}
            Main => {
                for (name, p) in [
                    ("播放列表", List),
                    ("最近播放   Ctrl+H", History),
                    ("播放顺序与 AB 循环", Order),
                    ("画面与逐帧", Picture),
                    ("音轨与同步", Audio),
                    ("字幕与同步", Sub),
                    ("章节", Chapters),
                    ("界面风格", Theme),
                    ("快捷键说明   ?", Help),
                ] {
                    add(name, Show(p))
                }
                add("打开文件夹", Do(Action::Folder));
                add("截图   Ctrl+Shift+S", Key("ctrl+shift+s"));
                add("媒体信息   Ctrl+I", Key("ctrl+i"));
                add(
                    &format!("{}仅音频", mark(self.opts.audio_only)),
                    ToggleAudio,
                );
                add(
                    &format!("{}允许硬件解码", mark(self.lib.hardware)),
                    Hardware,
                );
                add(
                    &format!("{}窗口置顶   T", mark(self.state.on_top)),
                    Key("t"),
                );
            }
            Speed => {
                for (i, s) in SPEEDS.iter().enumerate() {
                    add(&format!("{}{s}×", mark(self.lib.speed == i)), Rate(i))
                }
            }
            Panel::Order => {
                use crate::player::Loop;
                add(
                    match self.ab {
                        Loop::Off => "设置 AB 循环起点   L",
                        Loop::Start(_) => "设置 AB 循环终点   L",
                        Loop::Range(..) => "取消 AB 循环   L",
                    },
                    Key("l"),
                );
                for o in library::Order::ALL {
                    add(
                        &format!("{}{}", mark(o == self.lib.order), o.label()),
                        Mode(o),
                    )
                }
            }
            Theme => {
                for (id, name) in [
                    ("dark", "夜间模式"),
                    ("light", "普通模式"),
                    ("xp", "Windows XP"),
                    ("macos", "Mac OS X"),
                ] {
                    add(&format!("{}{name}", mark(self.lib.theme == id)), Style(id))
                }
            }
            Picture => {
                add("上一帧   ,", Key(","));
                add("下一帧   .", Key("."));
                add(
                    &format!("{}去隔行", mark(self.lib.deinterlace)),
                    Deinterlace,
                );
                for (i, n) in ["原始比例", "4:3", "16:9", "2.35:1", "裁剪填满", "拉伸填满"]
                    .iter()
                    .enumerate()
                {
                    add(&format!("{}{n}", mark(i == self.fit)), Aspect(i))
                }
            }
            Audio | Sub => {
                let audio = self.panel == Audio;
                let kind = if audio { "audio" } else { "text" };
                if !audio {
                    add("载入字幕文件…", Subtitle);
                    add(
                        if self.opts.hide_subs {
                            "显示字幕"
                        } else {
                            "隐藏字幕"
                        },
                        Key("ctrl+t"),
                    )
                }
                let step = if audio { 100 } else { 200 };
                add(&format!("提前 {step} 毫秒"), Delay(audio, -step));
                add(&format!("推后 {step} 毫秒"), Delay(audio, step));
                add("恢复同步", Delay(audio, 0));
                if let Some(s) = &self.session {
                    for (i, name, lang) in s.tracks(kind) {
                        add(
                            &format!("{}轨道 {name}", mark(s.selected(kind) == i)),
                            Track(kind, i, lang),
                        )
                    }
                    if !audio {
                        for path in library::subtitles(&s.path) {
                            add(
                                &format!(
                                    "{}外挂  {}",
                                    mark(s.sub.as_ref().is_some_and(|sub| sub.original == path)),
                                    path.file_name().unwrap_or_default().to_string_lossy()
                                ),
                                External(path),
                            )
                        }
                    }
                }
            }
            Chapters => {
                if let Some(s) = &self.session {
                    let current = s.chapter_at(s.position);
                    for (i, (t, n)) in s.chapters.iter().enumerate() {
                        add(
                            &format!("{}{}  {n}", mark(current == Some(i)), clock(*t)),
                            Chapter(i),
                        )
                    }
                }
            }
            History => {
                add("清空播放历史", Clear);
                for (i, path) in self
                    .lib
                    .history
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.is_file())
                    .take(20)
                {
                    add(
                        &path.file_name().unwrap_or_default().to_string_lossy(),
                        Recent(i),
                    )
                }
            }
            List => {
                add("管理播放列表", Show(Manage));
                add("批量移除文件…", Show(Batch));
                add("打开文件", Do(Action::Open));
                add("打开文件夹", Do(Action::Folder));
                for (i, path) in self.lib.list().files.iter().enumerate() {
                    add(
                        &format!(
                            "{}{}",
                            mark(self.lib.list().selected == i),
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ),
                        Play(i),
                    )
                }
            }
            Batch => {
                add(
                    &format!("移除所选的 {} 项", self.marked.len()),
                    RemoveMarked,
                );
                add("全选 / 取消全选", MarkAll);
                add("返回列表", Show(List));
                for (i, path) in self.lib.list().files.iter().enumerate() {
                    add(
                        &format!(
                            "{}{}",
                            mark(self.marked.contains(path)),
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ),
                        Mark(i),
                    );
                }
            }
            Item(i) => {
                add("播放", Play(i));
                add("上移", Move(i, false));
                add("下移", Move(i, true));
                add("从列表移除", Remove(i));
                add("返回列表", Show(List));
            }
            Manage => {
                let i = self.lib.active;
                add("新建播放列表", Show(Name(None)));
                add("重命名当前列表", Show(Name(Some(i))));
                add("当前列表上移", MoveList(i, false));
                add("当前列表下移", MoveList(i, true));
                add("加宽列表", Width(40));
                add("缩窄列表", Width(-40));
                if self.lib.lists.len() > 1 {
                    add("删除当前列表…", Show(Delete(i)))
                }
                for (j, list) in self.lib.lists.iter().enumerate() {
                    add(
                        &format!("{}{}  ({})", mark(i == j), list.name, list.files.len()),
                        Switch(j),
                    )
                }
            }
            Name(_) => {
                add(&format!("{}▏", self.draft), Show(self.panel));
                add("确认   Enter", ConfirmName);
                add("取消", Show(Manage))
            }
            Delete(i) => {
                add("确认删除列表，保留源文件", DropList(i));
                add("取消", Show(Manage))
            }
            Help => {
                for (n, k) in [
                    ("打开文件   Ctrl+O", "ctrl+o"),
                    ("播放 / 暂停   Space", "space"),
                    ("快退 / 快进 15 秒   ← / →", "right"),
                    ("音量   ↑ / ↓", "up"),
                    ("全屏   F / F11", "f"),
                    ("退出全屏   Esc", "esc"),
                    ("最近播放   Ctrl+H", "ctrl+h"),
                    ("截图   Ctrl+Shift+S", "ctrl+shift+s"),
                    ("切换顺序   Ctrl+L", "ctrl+l"),
                    ("媒体信息   Ctrl+I", "ctrl+i"),
                    ("字幕   Ctrl+T", "ctrl+t"),
                    ("字幕延迟   [ / ]", "]"),
                    ("声音延迟   Ctrl+[ / Ctrl+]", "ctrl+]"),
                    ("逐帧   , / .", "."),
                    ("AB 循环   L", "l"),
                    ("章节   PageUp / PageDown", "pagedown"),
                    ("窗口置顶   T", "t"),
                ] {
                    add(n, Key(k))
                }
            }
        }
        r
    }
    fn pick(&mut self, c: Choice) {
        use Choice::*;
        self.dirty = true;
        self.rows_cache = None;
        let from = self.panel;
        self.panel = Closed;
        match c {
            Show(p) => self.show(p),
            Do(a) => self.dispatch(a),
            Key(k) => self.key(k),
            Rate(i) => self.change_rate(i),
            Play(i) => {
                self.play(i, true);
                self.panel = List
            }
            Recent(i) => {
                let p = self.lib.history[i].clone();
                if let Some(j) = self.lib.lists.iter().position(|l| l.files.contains(&p)) {
                    self.stop();
                    self.lib.active = j
                }
                self.dispatch(Action::Files(vec![p]))
            }
            Clear => {
                self.lib.history.clear();
                for l in &mut self.lib.lists {
                    l.positions.clear()
                }
            }
            Hardware => {
                self.lib.hardware = !self.lib.hardware;
                self.toast("下次打开媒体时应用解码设置")
            }
            ToggleAudio => {
                self.opts.audio_only = !self.opts.audio_only;
                self.preview.clear()
            }
            Deinterlace => {
                self.lib.deinterlace = !self.lib.deinterlace;
                self.apply()
            }
            Aspect(i) => self.fit = i,
            Mode(o) => {
                self.lib.order = o;
                self.toast(o.label())
            }
            Style(id) => self.lib.theme = id.into(),
            Chapter(i) => self.go_to_chapter(i),
            Track(k, i, lang) => {
                if let Some(s) = &self.session {
                    if k == "audio" {
                        self.lib.audio_language = lang
                    } else {
                        self.opts.hide_subs = false;
                        self.lib.sub_language = lang;
                        self.apply()
                    }
                    s.select(k, i)
                }
            }
            Delay(a, n) => {
                self.shift(a, n);
                self.panel = from
            }
            Subtitle => self.choose(false, true),
            External(p) => self.dispatch(Action::Files(vec![p])),
            Switch(i) => {
                if self.lib.active != i {
                    self.stop();
                    self.lib.active = i
                }
                self.show(List)
            }
            DropList(i) => {
                self.stop();
                self.lib.lists.remove(i);
                self.lib.active = 0;
                self.show(Manage)
            }
            ConfirmName => {
                if let Name(index) = from {
                    let name = self.draft.trim().to_string();
                    if name.is_empty()
                        || self
                            .lib
                            .lists
                            .iter()
                            .enumerate()
                            .any(|(i, l)| Some(i) != index && l.name == name)
                    {
                        self.panel = from;
                        return self.toast("名称不能为空或与现有列表重复");
                    }
                    if let Some(i) = index {
                        self.lib.lists[i].name = name
                    } else {
                        self.stop();
                        self.lib.lists.push(library::List::new(name));
                        self.lib.active = self.lib.lists.len() - 1
                    }
                    self.show(List)
                }
            }
            MoveList(i, down) => {
                let j = if down {
                    (i + 1).min(self.lib.lists.len() - 1)
                } else {
                    i.saturating_sub(1)
                };
                self.lib.lists.swap(i, j);
                self.lib.active = j;
                self.show(Manage);
            }
            Move(i, down) => {
                let l = self.lib.list_mut();
                let j = if down {
                    (i + 1).min(l.files.len() - 1)
                } else {
                    i.saturating_sub(1)
                };
                l.files.swap(i, j);
                if l.selected == i {
                    l.selected = j
                } else if l.selected == j {
                    l.selected = i
                }
                self.show(List)
            }
            Width(delta) => {
                self.lib.playlist_width = self
                    .lib
                    .playlist_width
                    .saturating_add_signed(delta)
                    .clamp(220, 480);
                self.panel = Manage;
            }
            Mark(i) => {
                let path = &self.lib.list().files[i];
                if !self.marked.remove(path) {
                    self.marked.insert(path.clone());
                }
                self.panel = Batch;
            }
            MarkAll => {
                if self.marked.len() == self.lib.list().files.len() {
                    self.marked.clear();
                } else {
                    self.marked = self.lib.list().files.iter().cloned().collect();
                }
                self.panel = Batch;
            }
            Remove(i) => {
                self.remove_files([self.lib.list().files[i].clone()].into());
            }
            RemoveMarked => {
                let marked = std::mem::take(&mut self.marked);
                self.remove_files(marked);
            }
        }
    }
    fn remove_files(&mut self, paths: std::collections::HashSet<std::path::PathBuf>) {
        if self
            .session
            .as_ref()
            .is_some_and(|s| paths.contains(&s.path))
        {
            self.stop()
        }
        self.lib.list_mut().remove(&paths);
        self.show(List);
        self.save();
    }
}
