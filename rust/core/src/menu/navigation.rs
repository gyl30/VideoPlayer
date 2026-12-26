use super::{Choice, Panel, Row};
use crate::{Player, view::Layout};
use std::{collections::HashSet, path::PathBuf};

#[derive(Default)]
pub(crate) struct Menu {
    pub panel: Panel,
    pub rows_cache: Option<Vec<Row>>,
    pub scroll: usize,
    pub focus: Option<usize>,
    pub draft: String,
    pub cleared_history: Vec<PathBuf>,
    pub marked: HashSet<PathBuf>,
    stack: Vec<(Panel, usize, Option<usize>)>,
}
impl Menu {
    pub fn nested(&self) -> bool {
        !self.stack.is_empty()
    }
    pub(crate) fn fit(&mut self, capacity: usize) {
        if let Some(index) = self.focus {
            self.reveal(index, capacity);
        }
    }
    fn reveal(&mut self, index: usize, capacity: usize) {
        self.focus = Some(index);
        if index < self.scroll || index >= self.scroll + capacity {
            self.scroll = index / capacity * capacity;
        }
    }
}
impl Player {
    pub(crate) fn show(&mut self, panel: Panel) {
        let target = if panel == self.menu.panel {
            Panel::Closed
        } else {
            panel
        };
        self.menu = Menu::default();
        self.enter(target);
    }
    fn enter(&mut self, panel: Panel) {
        self.menu.panel = panel;
        self.menu.rows_cache = None;
        self.menu.scroll = 0;
        self.menu.focus = None;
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
                            Panel::Speed
                                | Panel::Theme
                                | Panel::Order
                                | Panel::Chapters
                                | Panel::List
                        )
                })
                .or_else(|| rows.iter().position(|r| r.enabled));
            if let Some(i) = index {
                self.menu.reveal(i, Layout::new(self).capacity);
            }
            self.menu.rows_cache = Some(rows);
        }
        self.dirty = true;
    }
    pub(super) fn push_panel(&mut self, panel: Panel) {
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
            if let Some(index) = focus {
                self.menu.reveal(index, Layout::new(self).capacity);
            }
        } else {
            self.show(Panel::Closed);
        }
    }
    pub(crate) fn page(&mut self, down: bool) {
        self.cache_rows();
        let count = self.menu.rows_cache.as_ref().unwrap().len();
        let cap = Layout::new(self).capacity;
        let last = count.saturating_sub(1) / cap;
        let page = self.menu.scroll / cap;
        let next = if down {
            (page + 1).min(last)
        } else {
            page.saturating_sub(1)
        };
        if next == page {
            return;
        }
        self.menu.scroll = next * cap;
        self.menu.focus = self
            .menu
            .rows_cache
            .as_ref()
            .unwrap()
            .iter()
            .enumerate()
            .skip(next * cap)
            .take(cap)
            .find(|(_, r)| r.enabled)
            .map(|(i, _)| i);
        self.dirty = true;
    }
    fn cache_rows(&mut self) {
        if self.menu.rows_cache.is_none() {
            self.menu.rows_cache = Some(self.rows())
        }
    }
    pub(super) fn navigate(&mut self, key: &str) -> bool {
        if self.menu.panel == Panel::Closed {
            return false;
        }
        let cap = Layout::new(self).capacity;
        self.cache_rows();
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
                }
            }
            "enter" | "return" | "space" | " " | "right" => {
                if let Some(choice) = m
                    .focus
                    .and_then(|i| rows.get(i))
                    .filter(|r| r.enabled)
                    .map(|r| r.choice.clone())
                {
                    match (&choice, key) {
                        (Choice::Play(i), "right") if m.panel == Panel::List => {
                            self.push_panel(Panel::Item(*i))
                        }
                        (Choice::Show(_), _) => self.pick(choice),
                        (_, "right") => {}
                        _ => self.pick(choice),
                    }
                }
            }
            _ => return false,
        }
        self.dirty = true;
        true
    }
}
