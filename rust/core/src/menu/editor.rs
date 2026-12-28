use super::{Choice, Menu, Panel, Row};
use crate::{
    Player,
    library::{Library, List, ListId, Transfer},
};
use std::{collections::HashSet, path::PathBuf};

#[derive(Clone, Copy)]
pub enum Edit {
    Fold(usize),
    Mark(usize, usize),
    SelectAll,
    Remove,
    Transfer(Transfer, ListId),
    Save,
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

pub(super) struct Editor {
    preview: Library,
    selected: HashSet<PathBuf>,
    changes: Vec<Change>,
}

impl Menu {
    pub(crate) fn transfer_preview(&self) -> Option<(&List, &List)> {
        let editor = self.editor.as_deref()?;
        let rows = self.rows_cache.as_ref()?;
        let index = self.hovered.or(self.focus)?;
        let Choice::SendTo(id) = rows.get(index)?.choice else {
            return None;
        };
        let target = editor.preview.index_of(id)?;
        Some((editor.preview.list(), &editor.preview.lists[target]))
    }
}

impl Editor {
    pub(super) fn new(lib: &Library, current: usize) -> Self {
        let mut preview = Library::default();
        preview.lists.clear();
        preview.lists.extend(lib.lists.iter().map(|list| {
            let mut copy = List::new(list.name.clone());
            copy.id = list.id;
            copy.files.clone_from(&list.files);
            copy.collapsed = list.collapsed;
            copy
        }));
        preview.active = current;
        Self {
            preview,
            selected: HashSet::new(),
            changes: vec![],
        }
    }

    pub(super) fn source(&self) -> ListId {
        self.preview.list().id
    }

    pub(super) fn rows(&self) -> Vec<Row> {
        let mut rows = vec![];
        let mut add = |label: String, choice, enabled, selected| {
            rows.push(Row {
                label,
                choice,
                enabled,
                selected,
            });
        };
        let any = !self.selected.is_empty();
        add(
            format!("保存更改  ({})", self.changes.len()),
            Choice::Edit(Edit::Save),
            true,
            false,
        );
        add("取消".into(), Choice::Back, true, false);
        if self.preview.lists.len() > 1 {
            for (op, label) in [
                (Transfer::Copy, "复制所选到…"),
                (Transfer::Move, "移动所选到…"),
            ] {
                add(
                    label.into(),
                    Choice::Show(Panel::TransferTo(op, None)),
                    any,
                    false,
                );
            }
        }
        add(
            format!("移除所选的 {} 项", self.selected.len()),
            Choice::Edit(Edit::Remove),
            any,
            false,
        );
        add(
            "全选当前列表 / 取消全选".into(),
            Choice::Edit(Edit::SelectAll),
            !self.preview.list().files.is_empty(),
            false,
        );
        for (i, list) in self.preview.lists.iter().enumerate() {
            let arrow = if list.collapsed { "▸" } else { "▾" };
            add(
                format!("{arrow}  {}  ({})", list.name, list.files.len()),
                Choice::Edit(Edit::Fold(i)),
                true,
                i == self.preview.active,
            );
            if !list.collapsed {
                for (j, file) in list.files.iter().enumerate() {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    add(
                        format!("    {name}"),
                        Choice::Edit(Edit::Mark(i, j)),
                        true,
                        i == self.preview.active && self.selected.contains(file),
                    );
                }
            }
        }
        rows
    }

    fn select(&mut self, index: usize) {
        if self.preview.active != index {
            self.preview.active = index;
            self.selected.clear();
        }
    }

    fn stage(&mut self, destination: Option<(Transfer, ListId)>) {
        let change = Change {
            source: self.source(),
            paths: std::mem::take(&mut self.selected),
            destination,
        };
        if change.apply(&mut self.preview) > 0 {
            self.changes.push(change);
        }
    }

    fn commit(self, player: &mut Player) {
        for list in self.preview.lists {
            if let Some(i) = player.lib.index_of(list.id) {
                player.lib.lists[i].collapsed = list.collapsed;
            }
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
        match action {
            Edit::Fold(i) => {
                editor.select(i);
                let list = editor.preview.list_mut();
                list.collapsed = !list.collapsed;
            }
            Edit::Mark(i, j) => {
                editor.select(i);
                let path = &editor.preview.list().files[j];
                if !editor.selected.remove(path) {
                    editor.selected.insert(path.clone());
                }
            }
            Edit::SelectAll => {
                let list = editor.preview.list_mut();
                list.collapsed = false;
                if editor.selected.len() == list.files.len() {
                    editor.selected.clear();
                } else {
                    editor.selected = list.files.iter().cloned().collect();
                }
            }
            Edit::Remove => {
                editor.stage(None);
                self.menu.focus = Some(0);
                self.menu.scroll = 0;
            }
            Edit::Transfer(op, target) => {
                editor.stage(Some((op, target)));
                self.back_panel();
                self.menu.focus = Some(0);
                self.menu.scroll = 0;
            }
            Edit::Save => self.menu.editor.take().unwrap().commit(self),
        }
    }
}
