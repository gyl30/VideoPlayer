use super::Library;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

// 文件选择器返回时，列表可能已改名、调序或删除。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ListId(u64);

impl Default for ListId {
    fn default() -> Self {
        Self(rand::random())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    Copy,
    Move,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    // 保持旧版 library.json 的路径数组格式。
    #[serde(rename = "history")]
    pub paths: Vec<PathBuf>,
    #[serde(rename = "history_lists")]
    sources: HashMap<PathBuf, ListId>,
}

impl History {
    pub fn record(&mut self, path: &Path, list: ListId) {
        self.paths.retain(|p| p != path);
        self.paths.insert(0, path.to_owned());
        self.sources.insert(path.to_owned(), list);
        while self.paths.len() > 100 {
            if let Some(path) = self.paths.pop() {
                self.sources.remove(&path);
            }
        }
    }

    pub fn restore(&mut self, previous: Self) {
        for path in previous.paths {
            if self.paths.len() >= 100 {
                break;
            }
            if !self.paths.contains(&path) {
                if let Some(id) = previous.sources.get(&path) {
                    self.sources.insert(path.clone(), *id);
                }
                self.paths.push(path);
            }
        }
    }
}

impl Library {
    pub fn index_of(&self, id: ListId) -> Option<usize> {
        self.lists.iter().position(|list| list.id == id)
    }

    fn locate(&self, path: &Path, preferred: Option<ListId>) -> Option<(usize, usize)> {
        let find = |i: usize| {
            self.lists[i]
                .files
                .iter()
                .position(|p| p == path)
                .map(|row| (i, row))
        };
        preferred
            .and_then(|id| self.index_of(id))
            .and_then(find)
            .or_else(|| (0..self.lists.len()).find_map(find))
    }

    pub fn recent_list(&self, path: &Path) -> Option<usize> {
        self.locate(path, self.history.sources.get(path).copied())
            .map(|(i, _)| i)
    }

    pub fn clear_history(&mut self, with_progress: bool) -> ClearedHistory {
        let history = std::mem::take(&mut self.history);
        let mut positions = Vec::new();
        if with_progress {
            for list in &mut self.lists {
                for path in &history.paths {
                    if let Some(t) = list.positions.remove(path) {
                        positions.push((list.id, path.clone(), t));
                    }
                }
            }
        }
        ClearedHistory { history, positions }
    }

    pub fn undo_clear(&mut self, cleared: ClearedHistory) {
        self.history.restore(cleared.history);
        for (id, path, position) in cleared.positions {
            if let Some(i) = self.index_of(id) {
                self.lists[i].positions.entry(path).or_insert(position);
            }
        }
    }

    // 只调整播放归属，保持现有解码会话和暂停状态。
    pub fn follow_playing(&mut self, path: &Path, target: Option<ListId>) -> Option<ListId> {
        let (index, row) = self.locate(path, target)?;
        let list = &mut self.lists[index];
        self.active = index;
        list.choose(row, self.order, false);
        if self.history.paths.iter().any(|p| p == path) {
            self.history.sources.insert(path.to_owned(), list.id);
        }
        Some(list.id)
    }

    pub fn transfer(
        &mut self,
        from: usize,
        target: ListId,
        marked: &HashSet<PathBuf>,
        op: Transfer,
    ) -> usize {
        let Some(to) = self.index_of(target).filter(|&i| i != from) else {
            return 0;
        };
        // 按源列表顺序收集，目标已有的文件执行移动时仍须从源列表移除。
        let files: Vec<_> = self.lists[from]
            .files
            .iter()
            .filter(|p| marked.contains(*p))
            .cloned()
            .collect();
        let count = files.len();
        let before = self.lists[to].files.len();
        if op == Transfer::Move {
            let source = self.lists[from].id;
            for path in &files {
                if let Some(position) = self.lists[from].positions.remove(path) {
                    self.lists[to]
                        .positions
                        .entry(path.clone())
                        .or_insert(position);
                }
                if let Some(id) = self.history.sources.get_mut(path)
                    && *id == source
                {
                    *id = target;
                }
            }
            self.lists[from].remove(marked);
        }
        self.lists[to].add(files);
        match op {
            Transfer::Move => count,
            Transfer::Copy => self.lists[to].files.len() - before,
        }
    }
}

#[derive(Default)]
pub struct ClearedHistory {
    pub history: History,
    pub positions: Vec<(ListId, PathBuf, u64)>,
}

#[cfg(test)]
mod tests {
    use super::super::List;
    use super::*;
    use rand::{Rng, SeedableRng, rngs::StdRng};

    #[test]
    fn legacy_lists_and_history_survive_upgrade_and_reordering() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("library.json"),
            r#"{
            "lists":[
                {"name":"甲","files":["a.webm"],"selected":0,"positions":{"a.webm":31}},
                {"name":"乙","files":["a.webm"],"selected":0,"positions":{"a.webm":42}}
            ],
            "history":["a.webm"],"active":1
        }"#,
        )
        .unwrap();
        let mut lib = Library::load(dir.path());
        let path = Path::new("a.webm");
        assert_ne!(lib.lists[0].id, lib.lists[1].id);
        assert_eq!(lib.history.paths, [path]);
        assert_eq!(lib.recent_list(path), Some(0));
        assert_eq!(lib.list().positions[path], 42);
        lib.history.record(path, lib.list().id);
        let id = lib.list().id;
        lib.lists.swap(0, 1);
        lib.lists[0].name = "重命名".into();
        lib.save(dir.path()).unwrap();
        let mut saved = Library::load(dir.path());
        assert_eq!(saved.lists[0].id, id);
        assert_eq!(saved.recent_list(path), Some(0));
        saved.lists[0].files.clear();
        assert_eq!(saved.recent_list(path), Some(1));
    }

    #[test]
    fn fuzz_playlist_transfers() {
        for seed in crate::test_seeds() {
            let mut rng = StdRng::seed_from_u64(seed);
            let mut lib = Library::default();
            let mut target = List::new("收藏".into());
            let files: Vec<_> = (0..rng.random_range(1..=35))
                .map(|i| PathBuf::from(i.to_string()))
                .collect();
            lib.list_mut().files = files.clone();
            lib.list_mut().selected = rng.random_range(0..files.len());
            let marked: HashSet<_> = files.iter().filter(|_| rng.random()).cloned().collect();
            target.files = files
                .iter()
                .rev()
                .filter(|_| rng.random())
                .cloned()
                .collect();
            let source_id = lib.list().id;
            for path in &files {
                lib.history.record(path, source_id);
                lib.list_mut().positions.insert(path.clone(), 17);
            }
            for path in &target.files {
                target.positions.insert(path.clone(), 33);
            }
            let existing = target.positions.clone();
            let id = target.id;
            let mut expected = target.files.clone();
            for path in &files {
                if marked.contains(path) && !expected.contains(path) {
                    expected.push(path.clone());
                }
            }
            lib.lists.push(target);
            // 直接移动和先复制再移动都要覆盖，后者的目标已经包含所有选中项。
            let copy_first = rng.random_bool(0.5);
            for op in [Transfer::Copy, Transfer::Move] {
                if op == Transfer::Copy && !copy_first {
                    continue;
                }
                let count = if op == Transfer::Copy {
                    expected.len() - lib.lists[1].files.len()
                } else {
                    marked.len()
                };
                assert_eq!(
                    lib.transfer(lib.active, id, &marked, op),
                    count,
                    "VP_UI_SEED={seed}"
                );
                assert_eq!(lib.lists[1].files, expected, "VP_UI_SEED={seed}");
                let source: Vec<_> = files
                    .iter()
                    .filter(|p| op == Transfer::Copy || !marked.contains(*p))
                    .cloned()
                    .collect();
                assert_eq!(lib.list().files, source, "VP_UI_SEED={seed}");
                assert_eq!(lib.list().positions.len(), source.len());
                for path in &marked {
                    let expected_id = if op == Transfer::Move { id } else { source_id };
                    assert_eq!(lib.history.sources[path], expected_id, "VP_UI_SEED={seed}");
                    let position = existing
                        .get(path)
                        .copied()
                        .or((op == Transfer::Move).then_some(17));
                    assert_eq!(
                        lib.lists[1].positions.get(path).copied(),
                        position,
                        "VP_UI_SEED={seed}"
                    );
                }
            }
        }
    }
}
