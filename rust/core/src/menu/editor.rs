use super::{Choice, Panel, Row};
use crate::{
    Action, Player,
    library::{Library, List, ListId, Transfer},
    view::Manager,
};
use player_ui::SurfaceEvent;
use std::{collections::HashSet, path::PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edit {
    Source,
    Target,
    Option(usize),
    Mark(usize),
    SelectAll,
    New,
    Remove,
    Send(Transfer),
    Save,
    Cancel,
    Close,
    Settings,
}

struct Change {
    source: ListId,
    paths: HashSet<PathBuf>,
    destination: Option<(Transfer, ListId)>,
}

impl Change {
    fn apply(&self, lib: &mut Library) -> usize {
        let Some(index) = lib.index_of(self.source) else {
            return 0;
        };
        if let Some((op, target)) = self.destination {
            lib.transfer(index, target, &self.paths, op)
        } else {
            let list = &mut lib.lists[index];
            let before = list.files.len();
            list.remove(&self.paths);
            before - list.files.len()
        }
    }
}

pub(crate) struct Editor {
    pub preview: Library,
    pub target: Option<usize>,
    pub selected: HashSet<PathBuf>,
    pub dropdown: Option<Edit>,
    pub scroll: [usize; 3],
    pub hover: Option<Edit>,
    pub focus: Option<Edit>,
    over_target: bool,
    pub cursor: Option<usize>,
    anchor: Option<usize>,
    original_count: usize,
    changes: Vec<Change>,
}

impl Editor {
    pub(super) fn new(lib: &Library, current: usize) -> Self {
        let mut preview = Library::default();
        preview.lists = lib
            .lists
            .iter()
            .map(|list| {
                let mut copy = List::new(list.name.clone());
                copy.id = list.id;
                copy.files.clone_from(&list.files);
                copy
            })
            .collect();
        preview.active = current;
        Self {
            preview,
            original_count: lib.lists.len(),
            target: (0..lib.lists.len()).find(|i| *i != current),
            selected: HashSet::new(),
            changes: vec![],
            scroll: [0; 3],
            cursor: None,
            anchor: None,
            hover: None,
            focus: None,
            over_target: false,
            dropdown: None,
        }
    }

    pub fn changed(&self) -> bool {
        !self.changes.is_empty() || self.preview.lists.len() != self.original_count
    }

    pub fn target_list(&self) -> Option<&List> {
        self.target.map(|i| &self.preview.lists[i])
    }

    pub(super) fn create_target(&mut self, name: String) {
        self.target = Some(self.preview.lists.len());
        self.preview.lists.push(List::new(name));
        self.scroll[1] = 0;
    }

    fn select(&mut self, index: usize, event: SurfaceEvent) {
        let files = &self.preview.list().files;
        if index >= files.len() {
            return;
        }
        self.cursor = Some(index);
        if event != SurfaceEvent::Toggle {
            self.selected.clear();
        }
        if event == SurfaceEvent::Range {
            let start = *self.anchor.get_or_insert(index);
            self.selected
                .extend(files[start.min(index)..=start.max(index)].iter().cloned());
        } else {
            self.anchor = Some(index);
            if !self.selected.remove(&files[index]) {
                self.selected.insert(files[index].clone());
            }
        }
    }

    fn navigate(&mut self, layout: &Manager, key: &str) {
        let dropdown = self.dropdown.is_some();
        let current = if dropdown {
            match self.focus {
                Some(Edit::Option(i)) => Some(i),
                _ => None,
            }
        } else {
            self.cursor
        };
        let count = if dropdown {
            self.preview.lists.len()
        } else {
            self.preview.list().files.len()
        };
        let Some(last) = count.checked_sub(1) else {
            return;
        };
        let index = match key {
            "home" => 0,
            "end" => last,
            "pageup" => current.unwrap_or(0).saturating_sub(layout.capacity),
            "pagedown" => (current.unwrap_or(0) + layout.capacity).min(last),
            _ if current.is_none() => 0,
            _ if key.ends_with("up") => current.unwrap().saturating_sub(1),
            _ => (current.unwrap() + 1).min(last),
        };
        let side = if dropdown {
            self.focus = Some(Edit::Option(index));
            2
        } else {
            self.focus = None;
            self.select(
                index,
                if key.starts_with("shift") {
                    SurfaceEvent::Range
                } else {
                    SurfaceEvent::Down
                },
            );
            0
        };
        self.scroll[side] =
            self.scroll[side].clamp((index + 1).saturating_sub(layout.capacity), index);
    }

    fn focus_next(&mut self, layout: &Manager, backwards: bool) {
        let buttons: Vec<_> = layout
            .items
            .iter()
            .filter_map(|(_, row)| match row.choice {
                Choice::Edit(Edit::Option(_) | Edit::Mark(_) | Edit::Close) => None,
                Choice::Edit(edit) if row.enabled => Some(edit),
                _ => None,
            })
            .collect();
        if buttons.is_empty() {
            return;
        }
        let position = buttons.iter().position(|&edit| Some(edit) == self.focus);
        let index = if backwards {
            position
                .unwrap_or(0)
                .checked_sub(1)
                .unwrap_or(buttons.len() - 1)
        } else {
            position.map_or(0, |i| (i + 1) % buttons.len())
        };
        self.focus = Some(buttons[index]);
    }

    fn stage(&mut self, destination: Option<(Transfer, ListId)>) {
        let change = Change {
            source: self.preview.list().id,
            paths: std::mem::take(&mut self.selected),
            destination,
        };
        if change.apply(&mut self.preview) > 0 {
            self.changes.push(change);
        }
        self.cursor = None;
        self.anchor = None;
    }

    fn commit(self, player: &mut Player) {
        // 仅重放本次编辑，保留对话框打开期间追加的文件和播放进度。
        for list in self.preview.lists.into_iter().skip(self.original_count) {
            let mut created = List::new(list.name);
            created.id = list.id;
            player.lib.lists.push(created);
        }
        for change in self.changes {
            change.apply(&mut player.lib);
        }
        if let Some(session) = &player.session {
            player.playing_list = player
                .lib
                .follow_playing(&session.path, player.playing_list);
        }
        player.clear_cursor();
        player.save();
        player.show(Panel::List);
    }
}

impl Player {
    pub(super) fn edit(&mut self, action: Edit) {
        let Some(editor) = &mut self.menu.editor else {
            return;
        };
        self.menu.panel = Panel::Organize;
        self.menu.rows_cache = None;
        self.dirty = true;
        let was_open = editor.dropdown.take();
        editor.focus = None;
        match action {
            Edit::Source | Edit::Target => {
                if was_open != Some(action) {
                    let selected = if action == Edit::Source {
                        editor.preview.active
                    } else {
                        editor.target.unwrap_or(0)
                    };
                    editor.scroll[2] = selected;
                    editor.dropdown = Some(action);
                    editor.focus = Some(Edit::Option(selected));
                }
            }
            Edit::Option(i) if i < editor.preview.lists.len() => {
                if was_open == Some(Edit::Source) {
                    editor.preview.active = i;
                    editor.selected.clear();
                    editor.cursor = None;
                    editor.anchor = None;
                    editor.scroll[0] = 0;
                } else {
                    editor.target = Some(i);
                    editor.scroll[1] = 0;
                }
            }
            Edit::Mark(i) => editor.select(i, SurfaceEvent::Down),
            Edit::SelectAll => {
                let list = editor.preview.list();
                if editor.selected.len() == list.files.len() {
                    editor.selected.clear();
                } else {
                    editor.selected = list.files.iter().cloned().collect();
                }
            }
            Edit::New => self.push_panel(Panel::Name(None)),
            Edit::Remove => editor.stage(None),
            Edit::Send(op) => {
                if let Some(target) = editor
                    .target_list()
                    .filter(|t| t.id != editor.preview.list().id)
                {
                    editor.stage(Some((op, target.id)));
                }
            }
            Edit::Cancel | Edit::Close => self.back_panel(),
            Edit::Save => self.menu.editor.take().unwrap().commit(self),
            Edit::Settings if !editor.changed() => self.show(Panel::Manage),
            _ => {}
        }
    }

    pub(crate) fn manager_action(&mut self, action: Action) {
        let Some(editor) = self.menu.editor.as_deref_mut() else {
            return;
        };
        let layout = Manager::new(self.size, &self.lib.theme, editor);
        let hit = |x: f64, y: f64| layout.hit(x, y);
        let command = match action {
            Action::Surface(SurfaceEvent::Move, x, y) => {
                editor.over_target = x > 0.5;
                let hover = hit(x, y);
                self.dirty |= editor.hover != hover;
                editor.hover = hover;
                return;
            }
            Action::Surface(mode @ (SurfaceEvent::Range | SurfaceEvent::Toggle), x, y) => {
                if let Some(Edit::Mark(i)) = hit(x, y) {
                    editor.select(i, mode);
                }
                None
            }
            Action::Pointer(x, y) => {
                let next = hit(x, y);
                editor.focus = None;
                if next.is_none() {
                    editor.dropdown = None;
                }
                next
            }
            Action::Scroll(n) if n.is_finite() && n != 0. => {
                let side = if editor.dropdown.is_some() {
                    2
                } else {
                    usize::from(editor.over_target)
                };
                editor.scroll[side] = editor.scroll[side]
                    .min(layout.max_scroll[side])
                    .saturating_add_signed(if n > 0. { -3 } else { 3 })
                    .min(layout.max_scroll[side]);
                None
            }
            Action::Key(key) => match key
                .to_ascii_lowercase()
                .replace("arrow", "")
                .replace("control+", "ctrl+")
                .as_str()
            {
                "esc" | "escape" if editor.dropdown.is_some() => {
                    editor.focus = editor.dropdown.take();
                    None
                }
                "esc" | "escape" => Some(Edit::Cancel),
                "tab" | "shift+tab" => {
                    if let Some(button) = editor.dropdown.take() {
                        editor.focus = Some(button);
                    }
                    editor.focus_next(&layout, key.eq_ignore_ascii_case("shift+tab"));
                    None
                }
                "enter" | "return" => editor.focus.or(Some(Edit::Save)),
                "space" => editor.focus,
                direction @ ("up" | "down" | "shift+up" | "shift+down" | "home" | "end"
                | "pageup" | "pagedown") => {
                    editor.navigate(&layout, direction);
                    None
                }
                "ctrl+a" if editor.dropdown.is_none() => Some(Edit::SelectAll),
                "delete" if editor.dropdown.is_none() => Some(Edit::Remove),
                _ => return,
            },
            Action::ActivateRow(i, label) => {
                let row = layout
                    .items
                    .get(i)
                    .filter(|(_, r)| r.enabled && r.label == label);
                row.and_then(|(_, r)| match r.choice {
                    Choice::Edit(e) => Some(e),
                    _ => None,
                })
            }
            _ => return,
        };
        self.dirty = true;
        self.menu.rows_cache = None;
        if let Some(edit) = command {
            self.edit(edit);
        }
    }

    pub(super) fn editor_rows(&self) -> Vec<Row> {
        let editor = self.menu.editor.as_deref().unwrap();
        Manager::new(self.size, &self.lib.theme, editor)
            .items
            .into_iter()
            .map(|(_, r)| r)
            .collect()
    }
}
