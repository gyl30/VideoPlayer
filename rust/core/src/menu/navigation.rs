use super::{Choice, Panel, Row};
use crate::{Player, view::Layout};
use std::collections::HashSet;

#[derive(Default)]
pub(crate) struct Menu {
    pub panel: Panel,
    pub rows_cache: Option<Vec<Row>>,
    pub scroll: usize,
    pub(crate) list_bar: crate::view::ListBarState,
    pub hovered: Option<usize>,
    pub(super) pointer: Option<(f64, f64)>,
    pub(crate) keyboard_focus: bool,
    pub(crate) history_width: f64,
    pub(crate) help: crate::view::HelpWindow,
    pub(crate) main: Option<Box<Menu>>,
    pub(crate) sidebar: Option<Box<Menu>>,
    pub(super) pending: Option<(usize, std::time::Instant)>,
    pub anchor: Option<usize>,
    pub focus: Option<usize>,
    pub(crate) list_keyboard_focus: bool,
    pub draft: String,
    pub select_name: bool,
    pub(crate) editor: Option<Box<super::editor::Editor>>,
    pub marked: HashSet<(usize, usize)>,
    stack: Vec<(Panel, usize, Option<usize>)>,
}
impl Menu {
    pub fn file_at(&self, row: usize) -> Option<(usize, usize)> {
        match self.rows_cache.as_ref()?.get(row)?.choice {
            Choice::Play { list, file } if self.panel == Panel::List => Some((list, file)),
            _ => None,
        }
    }
    pub fn focused_file(&self) -> Option<(usize, usize)> {
        self.file_at(self.focus?)
    }
    pub fn nested(&self) -> bool {
        self.main.is_some() || !self.stack.is_empty()
    }
    pub(crate) fn pinned(&self) -> usize {
        if self.panel == Panel::List {
            super::LIST_TOOLS.len()
        } else {
            0
        }
    }
    pub(crate) fn first_row(&self) -> usize {
        self.pinned() + self.scroll
    }
    pub(crate) fn fit(&mut self, capacity: usize) {
        if self.panel == Panel::List {
            if let Some(rows) = &self.rows_cache {
                let last = rows.len().saturating_sub(self.pinned() + capacity);
                self.scroll = self.scroll.min(last);
            }
            return;
        }
        let anchor = self
            .focus
            .map_or(self.scroll, |i| i.saturating_sub(self.pinned()));
        self.scroll = anchor / capacity * capacity;
    }
    fn reveal(&mut self, index: usize, capacity: usize) {
        self.focus = Some(index);
        self.reveal_focus(capacity);
    }
    pub(crate) fn reveal_focus(&mut self, capacity: usize) {
        if self.panel == Panel::List
            && let Some(index) = self.focus
        {
            let row = index.saturating_sub(self.pinned());
            self.scroll = self.scroll.clamp((row + 1).saturating_sub(capacity), row);
        }
        self.fit(capacity);
    }
    pub(crate) fn scroll_list(&mut self, amount: isize, capacity: usize) {
        self.scroll = self.scroll.saturating_add_signed(amount);
        self.fit(capacity);
        self.hovered = None;
    }
}
impl Player {
    pub(crate) fn show(&mut self, panel: Panel) {
        let target = if panel == self.menu.panel {
            Panel::Closed
        } else {
            panel
        };
        self.replace_panel(target);
        self.enter(target);
    }
    pub(crate) fn reset_tree_after_stop(&mut self) {
        self.clear_cursor();
        if self.menu.editor.is_none()
            && matches!(
                self.menu.panel,
                Panel::List
                    | Panel::Batch
                    | Panel::Item(_)
                    | Panel::FileContext(_)
                    | Panel::ListContext(_)
                    | Panel::TransferTo(..)
            )
        {
            let keyboard = self.menu.list_keyboard_focus;
            self.replace_panel(Panel::List);
            self.enter(Panel::List);
            self.menu.list_keyboard_focus = keyboard;
        }
    }

    fn enter(&mut self, panel: Panel) {
        // 保留弹窗下面的列表与滚动位置，避免每一帧都重新生成所有文件行。
        if matches!(panel, Panel::Name(_) | Panel::Organize) {
            if self.menu.sidebar.is_none() {
                let mut sidebar = Menu {
                    panel: Panel::List,
                    ..Menu::default()
                };
                if self.menu.panel == Panel::List {
                    sidebar.rows_cache = self.menu.rows_cache.take();
                    sidebar.scroll = self.menu.scroll;
                    sidebar.marked.clone_from(&self.menu.marked);
                }
                sidebar
                    .rows_cache
                    .get_or_insert_with(|| self.rows_for(Panel::List));
                self.menu.sidebar = Some(Box::new(sidebar));
            }
        } else {
            self.menu.sidebar = None;
        }
        self.menu.cancel_hover();
        self.menu.hovered = None;
        self.menu.pointer = None;
        self.menu.help = if panel == Panel::Help {
            crate::view::HelpWindow::new(&self.lib.theme)
        } else {
            Default::default()
        };
        self.menu.keyboard_focus = false;
        self.menu.list_bar = Default::default();
        self.menu.panel = panel;
        self.menu.rows_cache = None;
        self.menu.scroll = 0;
        self.menu.focus = None;
        match panel {
            Panel::Organize => {
                let list = self.browsed_index();
                self.menu
                    .editor
                    .get_or_insert_with(|| Box::new(super::editor::Editor::new(&self.lib, list)));
            }
            Panel::Batch => {
                let current = self.browsed_index();
                self.menu.marked.retain(|&(list, _)| list == current);
            }
            Panel::Name(None) if self.menu.editor.is_some() => {}
            _ => self.menu.editor = None,
        }
        if let Panel::Name(index) = panel {
            self.menu.select_name = index.is_some();
            self.menu.draft = index
                .map(|i| self.lib.lists[i].name.clone())
                .unwrap_or_default();
        }
        if panel != Panel::Closed {
            self.hint = None;
            let rows = self.rows();
            if panel == Panel::History {
                self.menu.history_width = Layout::history_width(&rows);
            }
            let index = rows
                .iter()
                .position(|r| {
                    r.enabled
                        && r.selected
                        && matches!(
                            panel,
                            Panel::Speed | Panel::Theme | Panel::Order | Panel::Chapters
                        )
                })
                .or_else(|| {
                    if panel != Panel::List {
                        return None;
                    }
                    let active = self.browsed_index();
                    let entry = &self.lib.lists[active];
                    let selected = self.browsed_file(active).unwrap_or(entry.selected);
                    rows.iter().position(|r| match r.choice {
                        Choice::Play { list, file } => list == active && file == selected,
                        Choice::Branch(list) => {
                            list == active && (entry.collapsed || entry.files.is_empty())
                        }
                        _ => false,
                    })
                })
                .or_else(|| rows.iter().position(|r| r.enabled));
            self.menu.rows_cache = Some(rows);
            if let Some(i) = index {
                let cap = Layout::new(self).capacity;
                if panel == Panel::List {
                    let initial = if self.session.is_some() {
                        i.saturating_sub(self.menu.pinned())
                    } else {
                        0
                    };
                    self.menu.scroll = self
                        .interaction
                        .hidden_list_scroll
                        .take()
                        .unwrap_or(initial);
                    self.menu.focus = Some(i);
                    self.menu.fit(cap);
                } else if panel != Panel::Speed {
                    self.menu.reveal(i, cap);
                }
            }
        }
        self.dirty = true;
    }
    pub(crate) fn files_appended(&mut self, list: usize, before: usize, added: usize) {
        self.menu.rows_cache = None;
        if self.lib.lists[list].collapsed
            || (self.menu.panel != Panel::List
                && !self.menu.stack.iter().any(|entry| entry.0 == Panel::List))
        {
            return;
        }
        let rows = self.rows_for(Panel::List);
        let Some(insert) = rows.iter().position(|row| {
            matches!(row.choice, Choice::Play {list: source, file} if source == list && file == before)
        }) else { return };
        let shift = |index: &mut Option<usize>| {
            if let Some(i) = index
                && *i >= insert
            {
                *i += added;
            }
        };
        for (panel, _, focus) in &mut self.menu.stack {
            if *panel == Panel::List {
                shift(focus);
            }
        }
        shift(&mut self.menu.anchor);
        if self.menu.panel == Panel::List {
            shift(&mut self.menu.focus);
            self.menu.hovered = None;
            self.menu.rows_cache = Some(rows);
            self.menu.fit(Layout::new(self).capacity);
        }
    }

    pub(crate) fn push_panel(&mut self, panel: Panel) {
        if self.menu.panel == Panel::Main && panel.is_submenu() {
            self.cache_rows();
            let mut main = std::mem::take(&mut self.menu);
            main.hovered = main.focus;
            main.cancel_hover();
            self.menu.main = Some(Box::new(main));
        } else {
            let m = &mut self.menu;
            if m.panel != Panel::Closed {
                m.stack.push((m.panel, m.scroll, m.focus));
            }
        }
        self.enter(panel);
    }
    pub(super) fn back_panel(&mut self) {
        if let Some(main) = self.menu.main.take() {
            self.menu = *main;
            self.menu.hovered = None;
            self.menu.rows_cache = Some(self.rows());
            self.menu.fit(Layout::new(self).capacity);
            self.dirty = true;
        } else if let Some((panel, scroll, focus)) = self.menu.stack.pop() {
            self.enter(panel);
            self.menu.scroll = scroll;
            self.menu.focus = focus;
            self.menu.fit(Layout::new(self).capacity);
        } else {
            self.show(Panel::Closed);
        }
    }
    fn select_focused_file(&mut self) {
        if self.menu.panel == Panel::List
            && let Some(row) = self.menu.focus
        {
            self.select_tree_row(row, player_ui::SurfaceEvent::Down);
        }
    }
    pub(crate) fn page(&mut self, down: bool) {
        self.menu.cancel_hover();
        self.cache_rows();
        let count = self.menu.rows_cache.as_ref().unwrap().len();
        let cap = Layout::new(self).capacity;
        if self.menu.panel == Panel::Help {
            self.wheel_help(down);
            return;
        }
        if self.menu.panel == Panel::List {
            self.menu.scroll_list(if down { 3 } else { -3 }, cap);
            self.dirty = true;
            return;
        }
        let last = count.saturating_sub(self.menu.pinned() + 1) / cap;
        let page = self.menu.scroll / cap;
        let next = if down {
            (page + 1).min(last)
        } else {
            page.saturating_sub(1)
        };
        if next == page {
            return;
        }
        self.menu.hovered = None;
        self.menu.scroll = next * cap;
        self.menu.focus = self
            .menu
            .rows_cache
            .as_ref()
            .unwrap()
            .iter()
            .enumerate()
            .skip(self.menu.first_row())
            .take(cap)
            .find(|(_, r)| r.enabled)
            .map(|(i, _)| i);
        self.select_focused_file();
        self.dirty = true;
    }
    pub(crate) fn cache_rows(&mut self) {
        if self.menu.rows_cache.is_none() {
            self.menu.rows_cache = Some(self.rows())
        }
    }
    pub(super) fn navigate(&mut self, key: &str) -> bool {
        if self.menu.panel == Panel::Help {
            if matches!(key, "escape" | "esc") {
                self.back_panel();
            } else {
                self.help_key(key);
            }
            return true;
        }
        self.menu.cancel_hover();
        if self.menu.panel == Panel::Closed {
            return false;
        }
        if self.menu.panel == Panel::List {
            match key {
                "home" | "end" | "tab" | "shift+tab" | "shift+up" | "shift+down" => {
                    self.menu.list_keyboard_focus = true;
                }
                "escape" | "esc" => {
                    self.set_fullscreen(false);
                    return true;
                }
                "space" | " " => return false,
                "left" | "right" | "up" | "down" | "pageup" | "pagedown"
                    if self.session.is_some() && !self.menu.list_keyboard_focus =>
                {
                    return false;
                }
                _ => {}
            }
        }
        self.cache_rows();
        let cap = Layout::new(self).capacity;
        self.menu.hovered = None;
        self.menu.keyboard_focus = true;
        if self.playlist_key(key) {
            return true;
        }
        let m = &mut self.menu;
        let rows = m.rows_cache.as_ref().unwrap();
        match key {
            "escape" | "esc" | "left" | "backspace" => self.back_panel(),
            "pageup" | "pagedown" if m.panel == Panel::List => {
                let first = m.pinned();
                let current = m.focus.unwrap_or(first).max(first);
                let next = if key == "pagedown" {
                    (current + cap).min(rows.len() - 1)
                } else {
                    current.saturating_sub(cap).max(first)
                };
                m.reveal(next, cap);
                self.select_focused_file();
            }
            "pageup" | "pagedown" => self.page(key == "pagedown"),
            "up" | "down" | "home" | "end" | "tab" | "shift+tab" => {
                let reverse = matches!(key, "up" | "end" | "shift+tab");
                let len = rows.len();
                let start = match (key, m.focus) {
                    ("home" | "end", _) | (_, None) => {
                        if reverse {
                            len.saturating_sub(1)
                        } else {
                            0
                        }
                    }
                    (_, Some(i)) => {
                        if reverse {
                            i + len.saturating_sub(1)
                        } else {
                            i + 1
                        }
                    }
                };
                let next = (0..len)
                    .map(|offset| {
                        if reverse {
                            (start + len - offset) % len
                        } else {
                            (start + offset) % len
                        }
                    })
                    .find(|&i| rows[i].enabled);
                if let Some(i) = next {
                    m.reveal(i, cap);
                    self.select_focused_file();
                }
            }
            "enter" | "return" | "space" | " " | "right" => {
                if let Some(choice) = m
                    .focus
                    .and_then(|i| rows.get(i))
                    .filter(|r| r.enabled)
                    .map(|r| r.choice.clone())
                {
                    if key != "right" || matches!(choice, Choice::Show(_)) {
                        self.pick(choice)
                    } else if let Some(index) = m.focus {
                        self.context_at(index, false)
                    }
                }
            }
            _ => return false,
        }
        self.dirty = true;
        true
    }
}
