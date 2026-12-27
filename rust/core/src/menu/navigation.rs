use super::{Choice, Panel, Row};
use crate::{Player, view::Layout};
use std::{collections::HashSet, path::PathBuf};

#[derive(Default)]
pub(crate) struct Menu {
    pub panel: Panel,
    pub rows_cache: Option<Vec<Row>>,
    pub scroll: usize,
    pub hovered: Option<usize>,
    pub anchor: Option<usize>,
    pub focus: Option<usize>,
    pub(crate) list_keyboard_focus: bool,
    pub draft: String,
    pub(super) editor: Option<Box<super::editor::Editor>>,
    pub cleared_history: crate::library::ClearedHistory,
    pub marked: HashSet<PathBuf>,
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
        !self.stack.is_empty()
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
        let anchor = self
            .focus
            .map_or(self.scroll, |i| i.saturating_sub(self.pinned()));
        self.scroll = anchor / capacity * capacity;
    }
    fn reveal(&mut self, index: usize, capacity: usize) {
        self.focus = Some(index);
        self.fit(capacity);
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
    fn enter(&mut self, panel: Panel) {
        self.menu.hovered = None;
        self.menu.panel = panel;
        self.menu.rows_cache = None;
        self.menu.scroll = 0;
        self.menu.focus = None;
        match panel {
            Panel::Organize => {
                self.menu
                    .editor
                    .get_or_insert_with(|| Box::new(super::editor::Editor::new(&self.lib)));
            }
            Panel::TransferTo(..) => {}
            _ => self.menu.editor = None,
        }
        if let Panel::Name(index) = panel {
            self.menu.draft = index
                .map(|i| self.lib.lists[i].name.clone())
                .unwrap_or_default();
        }
        if panel != Panel::Closed {
            self.hint = None;
            let rows = self.rows();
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
                    let active = self.lib.active;
                    let entry = self.lib.list();
                    rows.iter().position(|r| match r.choice {
                        Choice::Play { list, file } => list == active && file == entry.selected,
                        Choice::Branch(list) => {
                            list == active && (entry.collapsed || entry.files.is_empty())
                        }
                        _ => false,
                    })
                })
                .or_else(|| rows.iter().position(|r| r.enabled));
            self.menu.rows_cache = Some(rows);
            if let Some(i) = index {
                self.menu.reveal(i, Layout::new(self).capacity);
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
        if self.menu.panel == Panel::List {
            shift(&mut self.menu.focus);
            self.menu.hovered = None;
            self.menu.rows_cache = Some(rows);
            self.menu.fit(Layout::new(self).capacity);
        }
    }

    pub(crate) fn push_panel(&mut self, panel: Panel) {
        let m = &mut self.menu;
        if m.panel != Panel::Closed {
            m.stack.push((m.panel, m.scroll, m.focus));
        }
        self.enter(panel);
    }
    pub(super) fn back_panel(&mut self) {
        if let Some((panel, scroll, focus)) = self.menu.stack.pop() {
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
        self.cache_rows();
        let count = self.menu.rows_cache.as_ref().unwrap().len();
        let cap = Layout::new(self).capacity;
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
        if self.menu.panel == Panel::Closed {
            return false;
        }
        if self.menu.panel == Panel::List {
            match key {
                "home" | "end" | "tab" | "shift+tab" | "shift+up" | "shift+down" => {
                    self.menu.list_keyboard_focus = true;
                }
                "space" | " " if self.session.is_some() => return false,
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
        if self.playlist_key(key) {
            return true;
        }
        let m = &mut self.menu;
        let rows = m.rows_cache.as_ref().unwrap();
        match key {
            "escape" | "esc" | "left" | "backspace" => self.back_panel(),
            "pageup" | "pagedown" => self.page(key == "pagedown"),
            "up" | "down" | "home" | "end" | "tab" | "shift+tab" => {
                let reverse = matches!(key, "up" | "end" | "shift+tab");
                if m.panel == Panel::Help {
                    match key {
                        "home" => m.scroll = 0,
                        "end" => m.scroll = rows.len().saturating_sub(1) / cap * cap,
                        _ => self.page(!reverse),
                    }
                    self.dirty = true;
                    return true;
                }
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
                        self.context_at(index)
                    }
                }
            }
            _ => return false,
        }
        self.dirty = true;
        true
    }
}
