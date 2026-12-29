pub(crate) mod editor;
mod navigation;
mod popup;
use crate::{
    Action, Player, library,
    library::{ListId, SPEEDS, Transfer},
    player::{Picker, clock},
    view,
};
pub(crate) use navigation::Menu;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    #[default]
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
    Organize,
    ListActions(usize),
    ListContext(usize),
    FileContext(usize),
    TransferTo(Transfer, Option<usize>),
    Batch,
    Delete(usize),
    Item(usize),
}
use Panel::*;
pub(crate) struct ListTool {
    pub label: &'static str,
    pub panel: Panel,
    pub icon: player_ui::PlaylistIcon,
    pub inset: u32,
    pub width: u32,
}

pub(crate) const LIST_TOOLS: [ListTool; 2] = [
    ListTool {
        label: "管理播放列表",
        panel: Organize,
        icon: player_ui::PlaylistIcon::Manage,
        inset: 84,
        width: 72,
    },
    ListTool {
        label: "新建播放列表",
        panel: Name(None),
        icon: player_ui::PlaylistIcon::Add,
        inset: 122,
        width: 32,
    },
];
impl Panel {
    pub(crate) fn is_playlist(self) -> bool {
        matches!(
            self,
            List | Batch
                | Manage
                | Organize
                | Item(_)
                | ListActions(_)
                | ListContext(_)
                | FileContext(_)
                | TransferTo(..)
                | Delete(_)
                | Name(_)
        )
    }
}

#[derive(Clone)]
pub enum Choice {
    Show(Panel),
    Edit(editor::Edit),
    Do(Action),
    Back,
    Note,
    Rate(f64),
    Branch(usize),
    Play { list: usize, file: usize },
    Recent(usize),
    Clear,
    ToggleAudio,
    Hardware,
    Deinterlace,
    Aspect(usize),
    Mode(library::Order),
    Style(&'static str),
    Chapter(usize),
    Track(&'static str, i32, crate::engine::TrackLabel),
    HideSubtitles,
    Delay(bool, i32),
    Pick(Picker),
    SendTo(ListId),
    External(std::path::PathBuf),
    Switch(usize),
    Remove(usize),
    Mark { list: usize, file: usize },
    MarkAll,
    RemoveMarked,
    Width(i32),
    DropList(usize),
    ConfirmName,
    Move(usize, bool),
    MoveList(usize, bool),
}
impl Choice {
    pub(crate) fn path<'a>(&self, lib: &'a library::Library) -> Option<&'a std::path::PathBuf> {
        match *self {
            Choice::Play { list, file } | Choice::Mark { list, file } => {
                lib.lists.get(list)?.files.get(file)
            }
            Choice::Recent(i) => lib.history.paths.get(i),
            _ => None,
        }
    }

    pub(crate) fn tooltip<'a>(
        &self,
        lib: &'a library::Library,
    ) -> Option<std::borrow::Cow<'a, str>> {
        Some(match self {
            Self::ToggleAudio => "隐藏视频画面，仅播放音频".into(),
            Self::Hardware => "开启后新打开的文件优先使用硬件解码，失败时回退软解".into(),
            Self::Deinterlace => "消除电视录像和旧 DVD 在运动处的横纹".into(),
            _ => self.path(lib)?.to_string_lossy(),
        })
    }

    pub fn context(&self, panel: Panel) -> Option<Panel> {
        match (panel, self) {
            (List, Self::Play { file, .. }) => Some(Item(*file)),
            (List, Self::Branch(list)) => Some(ListContext(*list)),
            (Manage, Self::Switch(i)) => Some(ListActions(*i)),
            _ => None,
        }
    }
}

pub struct Row {
    pub label: String,
    pub choice: Choice,
    pub selected: bool,
    pub enabled: bool,
}
impl Player {
    pub(crate) fn key(&mut self, key: &str) {
        let key = key
            .to_ascii_lowercase()
            .replace("control+", "ctrl+")
            .replace("arrow", "");
        if matches!(self.menu.panel, Name(_)) {
            match key.as_str() {
                "ctrl+a" => self.menu.select_name = true,
                "end" | "right" => self.menu.select_name = false,
                "backspace" | "delete" => {
                    if std::mem::take(&mut self.menu.select_name) {
                        self.menu.draft.clear();
                    } else if key == "backspace" {
                        use unicode_segmentation::UnicodeSegmentation;
                        if let Some((start, _)) = self.menu.draft.grapheme_indices(true).next_back()
                        {
                            self.menu.draft.truncate(start);
                        }
                    }
                    self.menu.rows_cache = None;
                }
                "enter" | "return" => self.pick(Choice::ConfirmName),
                "escape" | "esc" => self.back_panel(),
                _ => {}
            }
            self.dirty = true;
            return;
        }
        if self.navigate(&key) {
            return;
        }
        if self.menu.panel == Closed && matches!(key.as_str(), "tab" | "shift+tab") {
            let buttons: Vec<_> = player_ui::controls()
                .filter(|c| c.enabled(&self.state))
                .collect();
            let i = self
                .state
                .focus
                .and_then(|cur| buttons.iter().position(|c| *c == cur));
            let len = buttons.len();
            let next = if key == "tab" {
                i.map_or(0, |i| (i + 1) % len)
            } else {
                (i.unwrap_or(0) + len - 1) % len
            };
            self.state.focus = Some(buttons[next]);
            self.toast(buttons[next].tooltip(&self.state));
            return;
        }
        if self.menu.panel == Closed
            && let Some(button) = self.state.focus
            && matches!(
                key.as_str(),
                "space" | " " | "enter" | "return" | "escape" | "esc"
            )
        {
            if matches!(key.as_str(), "escape" | "esc") {
                self.state.focus = None;
            } else if button.enabled(&self.state) {
                self.dispatch(button.into())
            }
            return;
        }
        match player_ui::shortcuts::lookup(&key) {
            Some(Action::Scroll(step)) => self.step_volume(step),
            Some(action) => self.dispatch(action),
            None => {}
        }
    }
    pub(crate) fn click(&mut self, x: f64, y: f64) {
        if self.info
            && self.has_video()
            && matches!(self.menu.panel, Closed | List)
            && view::Layout::new(self).close_info(self, x, y)
        {
            self.info = false;
            self.dirty = true;
            return;
        }
        if self.menu.panel == Closed {
            if self.session.is_none()
                && let Some(target) = view::OpenTarget::hit(self.size, x, y)
            {
                self.dispatch(target.action())
            }
            return;
        }
        if matches!(self.menu.panel, Name(_)) {
            if let Some(choice) = view::Layout::name_hit(self, x, y) {
                self.pick(choice);
            }
            return;
        }
        if self.menu.panel == Help {
            if view::Layout::new(self).close_help(x, y) {
                self.back_panel();
            }
            return;
        }
        self.menu.cancel_hover();
        if self.parent_row(x, y).is_some() {
            self.back_panel();
        }
        let layout = view::Layout::new(self);
        if std::mem::take(&mut self.interaction.split_click) || layout.split_grab(x).is_some() {
            return;
        }
        if layout.in_viewport(self, x) {
            self.menu.list_keyboard_focus = false;
            let width = layout.viewport_width(self);
            if self.session.is_none()
                && let Some(target) = view::OpenTarget::hit(
                    (width as u32, self.size.1),
                    x * self.size.0 as f64 / width,
                    y,
                )
            {
                self.dispatch(target.action());
            }
            return;
        }
        if self.menu.panel == List
            && let Some(index) = layout.playlist_header(x, y)
        {
            return self.push_panel(LIST_TOOLS[index].panel);
        }
        if self.menu.nested() && layout.back_hit(x, y) {
            return self.back_panel();
        }
        if self.menu.panel == List && layout.on_list_bar(self, x, y) {
            return;
        }
        let Some(i) = layout.hit(x, y) else {
            self.show(Closed);
            return;
        };
        if i < layout.capacity {
            if self.menu.rows_cache.is_none() {
                self.menu.rows_cache = Some(self.rows());
            }
            let index = i + self.menu.first_row();
            if let Some(row) = self
                .menu
                .rows_cache
                .as_ref()
                .unwrap()
                .get(index)
                .filter(|r| r.enabled)
            {
                self.menu.focus = Some(index);
                if layout.row_context_hit(self, x) && row.choice.context(self.menu.panel).is_some()
                {
                    self.context_at(index, false)
                } else if self.menu.panel == List
                    && (matches!(row.choice, Choice::Play { .. })
                        || matches!(row.choice, Choice::Branch(_)) && !layout.branch_hit(x))
                {
                    self.menu.list_keyboard_focus = false;
                    self.select_tree_row(index, player_ui::SurfaceEvent::Down);
                } else {
                    self.pick(row.choice.clone())
                }
            } else if self.menu.panel == List {
                self.menu.marked.clear();
                self.menu.anchor = None;
            }
        } else if self.menu.panel == List {
            self.menu.marked.clear();
            self.menu.anchor = None;
        } else if i == layout.capacity {
            self.page(false)
        } else if i == layout.capacity + 2 {
            self.page(true)
        }
        self.dirty = true;
    }
    pub(crate) fn rows(&self) -> Vec<Row> {
        self.rows_for(self.menu.panel)
    }
    fn rows_for(&self, panel: Panel) -> Vec<Row> {
        use Choice::*;
        let source = self.browsed_index();
        let browsed = &self.lib.lists[source];
        let mut r = Vec::new();
        let mut add = |name: &str, choice: Choice| {
            let selected = match &choice {
                ToggleAudio => self.opts.audio_only,
                Hardware => self.lib.hardware,
                Do(Action::OnTop) => self.state.on_top,
                Do(Action::Info) => self.info,
                Rate(rate) => (rate - self.lib.rate()).abs() < 0.0001,
                Mode(o) => *o == self.lib.order,
                Style(id) => *id == self.lib.theme,
                Deinterlace => self.lib.deinterlace,
                Aspect(i) => *i == self.fit,
                HideSubtitles => self.lib.hide_subs,
                Track(k, i, _) => {
                    (*k == "audio" || !self.lib.hide_subs)
                        && self.session.as_ref().is_some_and(|s| s.selected(k) == *i)
                }
                External(path) => {
                    !self.lib.hide_subs
                        && self.session.as_ref().is_some_and(|s| {
                            s.sub.as_ref().is_some_and(|sub| sub.original == *path)
                                && s.external_index() == Some(s.selected("text"))
                        })
                }
                Chapter(i) => self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.chapter_at(s.position) == Some(*i)),
                Play { list, file } => {
                    let entry = &self.lib.lists[*list];
                    panel == List
                        && self.playing_list == Some(entry.id)
                        && self
                            .session
                            .as_ref()
                            .is_some_and(|s| entry.files.get(*file) == Some(&s.path))
                }
                Mark { list, file } => self.menu.marked.contains(&(*list, *file)),
                Switch(i) => source == *i,
                _ => false,
            };
            let enabled = match &choice {
                Note => false,
                ConfirmName => !self.menu.draft.trim().is_empty(),
                Show(Chapters) => self
                    .session
                    .as_ref()
                    .is_some_and(|s| !s.chapters.is_empty()),
                Show(Sub) => self.source_has_video(),
                Do(Action::Fullscreen) => self.state.fullscreen || self.has_video(),
                Do(Action::Screenshot | Action::Step(_)) => self.has_video(),
                Show(Audio) => self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.can_shift_audio() || s.audio_count() > 1),
                Delay(true, 0) => self.opts.audio_delay != 0,
                Delay(false, 0) => self.opts.sub_delay != 0,
                Do(Action::LoopMark) => self.session.is_some(),
                RemoveMarked | Show(TransferTo(_, None)) => !self.menu.marked.is_empty(),
                Move(i, down) => {
                    if *down {
                        *i + 1 < browsed.files.len()
                    } else {
                        *i > 0
                    }
                }
                MoveList(i, down) => {
                    if *down {
                        *i + 1 < self.lib.lists.len()
                    } else {
                        *i > 0
                    }
                }
                _ => true,
            };
            r.push(Row {
                label: name.to_owned(),
                choice,
                selected,
                enabled,
            });
        };
        match panel {
            Closed => {}
            Main => {
                let fullscreen = if self.state.fullscreen {
                    "退出全屏   F11"
                } else {
                    "全屏   F11"
                };
                add(fullscreen, Do(Action::Fullscreen));
                add("截图   Ctrl+Shift+S", Do(Action::Screenshot));
                add("播放顺序", Show(Order));
                add("章节", Show(Chapters));
                add("音轨", Show(Audio));
                add("字幕", Show(Sub));
                add("画面", Show(Picture));
                add("媒体信息   Ctrl+I", Do(Action::Info));
                add("仅音频", ToggleAudio);
                add("硬件解码", Hardware);
                add("窗口置顶   T", Do(Action::OnTop));
                add("界面风格", Show(Theme));
                add("最近播放   Ctrl+H", Show(History));
                add("快捷键说明   ?", Do(Action::Help));
            }
            Speed => {
                for rate in SPEEDS {
                    add(&format!("{rate}x"), Rate(rate))
                }
            }
            Panel::Order => {
                use crate::player::Loop;
                for o in library::Order::ALL {
                    add(o.label(), Mode(o))
                }
                add(
                    match self.ab {
                        Loop::Off => "设置 AB 循环起点   L",
                        Loop::Start(_) => "设置 AB 循环终点   L",
                        Loop::Range(..) => "取消 AB 循环   L",
                    },
                    Do(Action::LoopMark),
                );
            }
            Theme => {
                for (id, name) in [
                    ("dark", "夜间模式"),
                    ("light", "普通模式"),
                    ("xp", "Windows XP"),
                    ("macos", "Mac OS X"),
                ] {
                    add(name, Style(id))
                }
            }
            Picture => {
                for (i, n) in ["原始比例", "4:3", "16:9", "2.35:1", "裁剪填满", "拉伸填满"]
                    .iter()
                    .enumerate()
                {
                    add(n, Aspect(i))
                }
                add("上一帧   ,", Do(Action::Step(false)));
                add("下一帧   .", Do(Action::Step(true)));
                add("去隔行", Deinterlace);
            }
            Audio => {
                if let Some(s) = &self.session {
                    for track in s.tracks("audio") {
                        add(&track.description, Track("audio", track.index, track.label));
                    }
                    if s.can_shift_audio() {
                        add("声音提前 0.1 秒   Ctrl+[", Delay(true, -100));
                        add("声音推后 0.1 秒   Ctrl+]", Delay(true, 100));
                        add("恢复声音时间", Delay(true, 0));
                    }
                }
            }
            Sub => {
                let session = self.session.as_ref().filter(|s| s.has_text());
                if let Some(s) = session {
                    add("不显示   Ctrl+T", HideSubtitles);
                    for path in &self.subtitle_files {
                        let label = crate::engine::TrackLabel::external(&s.path, path);
                        add(&format!("字幕文件 {}", label.name), External(path.clone()));
                    }
                    for track in s.tracks("text") {
                        add(&track.description, Track("text", track.index, track.label));
                    }
                }
                add("载入字幕文件…", Pick(Picker::Subtitle));
                if session.is_some() {
                    add("字幕提前 0.2 秒   [", Delay(false, -200));
                    add("字幕推后 0.2 秒   ]", Delay(false, 200));
                    add("恢复字幕时间", Delay(false, 0));
                }
            }
            Chapters => {
                if let Some(s) = &self.session {
                    for (i, (t, n)) in s.chapters.iter().enumerate() {
                        add(&format!("{}  {n}", clock(*t)), Chapter(i))
                    }
                }
            }
            History => {
                let mut any = false;
                for (i, path) in self
                    .lib
                    .history
                    .paths
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.is_file())
                    .take(20)
                {
                    any = true;
                    let mut title = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    if let Some(seconds) = self
                        .lib
                        .recent_list(path)
                        .and_then(|i| self.lib.lists[i].positions.get(path))
                        .filter(|&&t| t > 0)
                    {
                        title.push_str(&format!("  ·  {}", clock(*seconds as f64)));
                    }
                    add(&title, Recent(i));
                }
                if any {
                    add("清空播放历史", Clear)
                } else {
                    add("暂无播放历史", Note)
                }
            }
            List => {
                for tool in LIST_TOOLS {
                    add(tool.label, Show(tool.panel));
                }
                for (list, entry) in self.lib.lists.iter().enumerate() {
                    add(&entry.name, Branch(list));
                    if !entry.collapsed {
                        for (file, path) in entry.files.iter().enumerate() {
                            add(
                                &path.file_name().unwrap_or_default().to_string_lossy(),
                                Play { list, file },
                            );
                        }
                    }
                }
            }
            Batch => {
                add(
                    &format!("移除所选的 {} 项", self.menu.marked.len()),
                    RemoveMarked,
                );
                add("全选 / 取消全选", MarkAll);
                if self.lib.lists.len() > 1 {
                    add("复制所选到…", Show(TransferTo(Transfer::Copy, None)));
                    add("移动所选到…", Show(TransferTo(Transfer::Move, None)));
                }
                add("返回列表", Back);
                for (i, path) in browsed.files.iter().enumerate() {
                    add(
                        &path.file_name().unwrap_or_default().to_string_lossy(),
                        Mark {
                            list: source,
                            file: i,
                        },
                    );
                }
            }
            FileContext(i) => {
                if self.menu.marked.len() > 1
                    && self.menu.marked.iter().all(|&(list, _)| list == source)
                {
                    add("从播放列表移除所选文件", RemoveMarked);
                } else {
                    add("从播放列表移除", Remove(i));
                }
                add("返回列表", Back);
            }
            ListContext(i) => {
                let id = self.lib.lists[i].id;
                add("重命名播放列表", Show(Name(Some(i))));
                add("添加媒体到该播放列表", Pick(Picker::Append(id)));
                add("返回列表", Back);
            }
            Item(i) => {
                add(
                    "播放",
                    Play {
                        list: source,
                        file: i,
                    },
                );
                add("上移", Move(i, false));
                add("下移", Move(i, true));
                if self.lib.lists.len() > 1 {
                    add("复制到…", Show(TransferTo(Transfer::Copy, Some(i))));
                    add("移动到…", Show(TransferTo(Transfer::Move, Some(i))));
                }
                add("从列表移除", Remove(i));
                add("返回列表", Back);
            }
            ListActions(i) => {
                let id = self.lib.lists[i].id;
                add("添加媒体到该播放列表", Pick(Picker::Append(id)));
                add("重命名播放列表", Show(Name(Some(i))));
                add("返回列表管理", Back);
            }
            TransferTo(_, _) => {
                let source = browsed.id;
                for list in &self.lib.lists {
                    if list.id != source {
                        add(&list.name, SendTo(list.id));
                    }
                }
                add("取消", Back);
            }
            Organize => return self.editor_rows(),
            Manage => {
                let i = source;
                add("新建播放列表", Show(Name(None)));
                add("重命名当前列表", Show(Name(Some(i))));
                add("当前列表上移", MoveList(i, false));
                add("当前列表下移", MoveList(i, true));
                add("加宽列表", Width(40));
                add("缩窄列表", Width(-40));
                add("整理列表文件…", Show(Organize));
                add("批量管理文件", Show(Batch));
                if self.lib.lists.len() > 1 {
                    add("删除当前列表…", Show(Delete(i)))
                }
                for (j, list) in self.lib.lists.iter().enumerate() {
                    add(&format!("{}  ({})", list.name, list.files.len()), Switch(j))
                }
            }
            Name(index) => {
                add(if index.is_some() { "保存" } else { "创建" }, ConfirmName);
                add("取消", Back)
            }
            Delete(i) => {
                add("取消", Back);
                add("确认删除列表，保留源文件", DropList(i))
            }
            Help => {
                for line in player_ui::shortcuts::filtered_help(self.menu.help.query()) {
                    add(&line, Note)
                }
            }
        }
        r
    }
    pub(crate) fn pick(&mut self, c: Choice) {
        use Choice::*;
        self.dirty = true;
        match c {
            Show(Closed) => return self.show(Closed),
            Show(panel) => return self.push_panel(panel),
            Back => return self.back_panel(),
            Branch(list) => return self.fold_list(list, !self.lib.lists[list].collapsed),
            Note => return,
            _ => {}
        }
        self.menu.rows_cache = None;
        let browsed = self.browsed_index();
        let from = self.menu.panel;
        self.menu.panel = Closed;
        match c {
            Show(_) | Back | Note | Branch(_) => unreachable!(),
            Do(a) => self.dispatch(a),
            Edit(action) => self.edit(action),

            Rate(rate) => self.change_rate(rate),
            Play { list, file } => {
                self.lib.active = list;
                self.choose_file(file);
                if matches!(from, Item(_)) {
                    self.back_panel();
                } else {
                    self.menu.panel = List;
                }
            }
            Recent(i) => {
                let p = self.lib.history.paths[i].clone();
                if !p.is_file() {
                    return self.toast("文件已不存在");
                }
                if let Some(j) = self.lib.recent_list(&p) {
                    self.lib.active = j
                }
                self.dispatch(Action::Files(vec![p]))
            }
            Clear => {
                self.lib.clear_history();
                self.persist();
            }
            Hardware => {
                self.lib.hardware = !self.lib.hardware;
                self.toast("下次打开媒体时应用解码设置")
            }
            ToggleAudio => {
                let enabled = !self.opts.audio_only;
                if let Some(s) = &mut self.session
                    && let Err(e) = s.set_audio_only(enabled, self.lib.rate())
                {
                    return self.toast(e.to_string());
                }
                self.opts.audio_only = enabled;
                self.preview.clear()
            }
            Deinterlace => {
                self.lib.deinterlace = !self.lib.deinterlace;
                self.apply()
            }
            Aspect(i) => self.fit = i,
            Mode(o) => {
                self.lib.set_order(o);
                self.toast(o.label())
            }
            Style(id) => {
                self.lib.choose_theme(id);
                self.persist();
            }
            Chapter(i) => self.go_to_chapter(i),
            HideSubtitles => {
                if !self.lib.hide_subs {
                    self.dispatch(Action::Subtitles);
                }
            }
            Track(k, i, label) => {
                if let Some(s) = &mut self.session {
                    s.request_track(k, i);
                    if k == "audio" {
                        self.lib.audio_language = label.language;
                        self.lib.audio_name = label.name;
                    } else {
                        self.lib.hide_subs = false;
                        self.lib.sub_language = label.language;
                        self.lib.sub_name = label.name;
                        self.apply()
                    }
                    self.persist();
                }
            }
            Delay(a, n) => self.shift(a, n),
            Pick(picker) => self.choose(picker),
            SendTo(target) => {
                let TransferTo(op, index) = from else { return };
                let paths = match index {
                    Some(i) => [self.lib.lists[browsed].files[i].clone()].into(),
                    None => self.marked_paths(browsed),
                };
                let count = self.lib.transfer(browsed, target, &paths, op);
                if op == Transfer::Move
                    && self.playing_list == Some(self.lib.lists[browsed].id)
                    && let Some(s) = &self.session
                    && paths.contains(&s.path)
                {
                    self.playing_list = self.lib.follow_playing(&s.path, Some(target));
                    self.clear_cursor();
                }
                self.show(List);
                self.save();
                self.toast(match op {
                    Transfer::Copy => format!("已复制 {count} 项"),
                    Transfer::Move => format!("已移动 {count} 项"),
                });
            }
            External(p) => self.dispatch(Action::Files(vec![p])),
            Switch(i) => {
                self.clear_cursor();
                if self.lib.active != i {
                    self.lib.active = i;
                    self.persist();
                }
                self.show(List)
            }
            DropList(i) => {
                let active = self.lib.list().id;
                self.clear_cursor();
                let removed = self.lib.lists.remove(i);
                self.lib.active = self
                    .lib
                    .index_of(active)
                    .unwrap_or_else(|| i.min(self.lib.lists.len() - 1));
                if self.playing_list == Some(removed.id)
                    && let Some(s) = &self.session
                {
                    self.playing_list = self.lib.follow_playing(&s.path, None);
                }
                self.save();
                self.show(Manage)
            }
            ConfirmName => {
                if let Name(index) = from {
                    let name = self.menu.draft.trim().to_string();
                    if name.is_empty() {
                        self.menu.panel = from;
                        return self.toast("名称不能为空");
                    }
                    if let Some(editor) = &mut self.menu.editor {
                        editor.create_target(name);
                        return self.back_panel();
                    }
                    if let Some(i) = index {
                        self.lib.lists[i].name = name
                    } else {
                        self.clear_cursor();
                        self.lib.lists.push(library::List::new(name));
                        self.lib.active = self.lib.lists.len() - 1
                    }
                    self.persist();
                    self.show(List)
                }
            }
            MoveList(i, down) => {
                let j = if down {
                    (i + 1).min(self.lib.lists.len() - 1)
                } else {
                    i.saturating_sub(1)
                };
                let active = self.lib.list().id;
                self.lib.lists.swap(i, j);
                self.lib.active = self.lib.index_of(active).unwrap();
                self.persist();
                self.show(Manage);
            }
            Move(i, down) => {
                let l = &mut self.lib.lists[browsed];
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
                self.persist();
                self.show(List)
            }
            Width(delta) => {
                self.lib.playlist_width = self
                    .lib
                    .playlist_width
                    .saturating_add_signed(delta)
                    .clamp(220, 480);
                self.menu.panel = Manage;
            }
            Mark { list, file } => {
                if !self.menu.marked.remove(&(list, file)) {
                    self.menu.marked.insert((list, file));
                }
                self.menu.panel = Batch;
            }
            MarkAll => {
                if self.menu.marked.len() == self.lib.lists[browsed].files.len() {
                    self.menu.marked.clear();
                } else {
                    self.menu.marked = (0..self.lib.lists[browsed].files.len())
                        .map(|file| (browsed, file))
                        .collect();
                }
                self.menu.panel = Batch;
            }
            Remove(i) => {
                self.remove_files([self.lib.lists[browsed].files[i].clone()].into());
            }
            RemoveMarked => {
                self.remove_files(self.marked_paths(browsed));
            }
        }
        if self.menu.panel == Closed {
            self.menu = Menu::default();
        }
    }
    fn marked_paths(&self, list: usize) -> std::collections::HashSet<std::path::PathBuf> {
        self.menu
            .marked
            .iter()
            .filter(|&&(i, _)| i == list)
            .filter_map(|&(_, row)| self.lib.lists[list].files.get(row).cloned())
            .collect()
    }

    fn remove_files(&mut self, paths: std::collections::HashSet<std::path::PathBuf>) {
        let browsed = self.browsed_index();
        self.lib.lists[browsed].remove(&paths);
        if self.playing_list == Some(self.lib.lists[browsed].id)
            && let Some(s) = &self.session
            && paths.contains(&s.path)
        {
            self.playing_list = self.lib.follow_playing(&s.path, None);
            self.clear_cursor();
        }
        self.show(List);
        self.save();
    }
}
