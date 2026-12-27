use super::Player;
use crate::library::{self, ListId};
use std::{path::PathBuf, sync::mpsc};

#[derive(Clone, Copy)]
pub(crate) enum Picker {
    Subtitle,
    AppendFiles(ListId),
    AppendFolder(ListId),
}

pub(super) struct Selection {
    target: Option<ListId>,
    paths: Vec<PathBuf>,
}

impl Picker {
    fn pick(self) -> Option<Vec<PathBuf>> {
        let dialog = rfd::FileDialog::new();
        match self {
            Self::AppendFolder(_) => dialog.pick_folder().map(|p| vec![p]),
            Self::Subtitle => dialog
                .add_filter("字幕", library::SUBS)
                .pick_file()
                .map(|p| vec![p]),
            Self::AppendFiles(_) => dialog
                .add_filter("媒体文件", &[library::VIDEO, library::AUDIO].concat())
                .add_filter("视频文件", library::VIDEO)
                .add_filter("音频文件", library::AUDIO)
                .add_filter("所有文件", &["*"])
                .pick_files(),
        }
    }

    pub(super) fn collect(self, paths: Vec<PathBuf>) -> Selection {
        match self {
            Self::AppendFiles(id) | Self::AppendFolder(id) => Selection {
                target: Some(id),
                paths: library::collect(paths),
            },
            Self::Subtitle => Selection {
                target: None,
                paths,
            },
        }
    }
}

impl Player {
    pub(crate) fn choose(&mut self, picker: Picker) {
        if self.dialog.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.dialog = Some(rx);
        std::thread::spawn(move || {
            if let Some(paths) = picker.pick() {
                let _ = tx.send(picker.collect(paths));
            }
        });
    }

    pub(super) fn poll_picker(&mut self) {
        let Some(rx) = &self.dialog else { return };
        let selection = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            result => result,
        };
        self.dialog = None;
        let Ok(Selection { target, paths }) = selection else {
            return;
        };
        let Some(id) = target else {
            return self.open_files(paths);
        };
        self.append_files(id, paths);
    }

    pub(super) fn drop_files(&mut self, paths: Vec<PathBuf>) {
        let subtitle = paths
            .iter()
            .find(|p| library::SUBS.contains(&library::extension(p).as_str()))
            .cloned();
        let files = library::collect(
            paths
                .into_iter()
                .filter(|p| p.is_dir() || library::media(p))
                .collect(),
        );
        if !files.is_empty() {
            self.append_files(self.lib.list().id, files);
        } else if self.has_video()
            && let Some(path) = subtitle
        {
            self.open_files(vec![path]);
        }
    }

    fn append_files(&mut self, id: ListId, paths: Vec<PathBuf>) {
        let Some(i) = self.lib.index_of(id) else {
            return self.toast("目标播放列表已删除，未添加文件");
        };
        let list = &mut self.lib.lists[i];
        let before = list.files.len();
        if list.add(paths).is_none() {
            return self.toast("未找到支持的媒体文件");
        }
        let added = list.files.len() - before;
        if added == 0 {
            return self.toast("所选文件已在播放列表中");
        }
        let message = format!("已添加 {added} 项到「{}」", list.name);
        self.menu.rows_cache = None;
        self.save();
        self.toast(message);
    }
}
