use super::Player;
use crate::{
    library::{self, ListId},
    view,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

#[derive(Clone, Copy)]
pub(crate) enum Picker {
    Subtitle,
    AppendFiles(ListId),
    AppendFolder(ListId),
}

pub(super) enum Selection {
    Open {
        target: Option<ListId>,
        paths: Vec<PathBuf>,
    },
    Saved(PathBuf),
}

impl Picker {
    fn pick(self, directory: Option<PathBuf>) -> Option<Vec<PathBuf>> {
        let mut dialog = rfd::FileDialog::new();
        if let Some(dir) = directory {
            dialog = dialog.set_directory(dir);
        }
        match self {
            Self::AppendFolder(_) => dialog
                .set_title("打开媒体文件夹")
                .pick_folder()
                .map(|p| vec![p]),
            Self::Subtitle => dialog
                .set_title("载入字幕文件")
                .add_filter("字幕", library::SUBS)
                .pick_file()
                .map(|p| vec![p]),
            Self::AppendFiles(_) => dialog
                .set_title("打开媒体文件")
                .add_filter("媒体文件", &[library::VIDEO, library::AUDIO].concat())
                .add_filter("视频文件", library::VIDEO)
                .add_filter("音频文件", library::AUDIO)
                .add_filter("所有文件", &["*"])
                .pick_files(),
        }
    }

    pub(super) fn collect(self, paths: Vec<PathBuf>) -> Selection {
        match self {
            Self::AppendFiles(id) | Self::AppendFolder(id) => Selection::Open {
                target: Some(id),
                paths: library::collect(paths),
            },
            Self::Subtitle => Selection::Open {
                target: None,
                paths,
            },
        }
    }
}

fn screenshot_path(media: &Path) -> Option<PathBuf> {
    let name = media
        .file_stem()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("frame");
    let timestamp = gst::glib::DateTime::now_local()
        .and_then(|time| time.format("%Y%m%d_%H%M%S"))
        .unwrap_or_default();
    let mut dialog = rfd::FileDialog::new()
        .set_title("保存截图")
        .set_file_name(format!("{name}_{timestamp}.png"))
        .add_filter("PNG 图片", &["png"]);
    if let Some(dir) = directories::UserDirs::new()
        .and_then(|dirs| dirs.picture_dir().map(Path::to_path_buf))
        .filter(|dir| dir.is_dir())
        .or_else(|| media.parent().map(Path::to_path_buf))
    {
        dialog = dialog.set_directory(dir);
    }
    loop {
        let mut path = dialog.clone().save_file()?;
        if library::extension(&path) == "png" {
            return Some(path);
        }
        path.as_mut_os_string().push(".png");
        if !path.exists()
            || rfd::MessageDialog::new()
                .set_title("覆盖截图")
                .set_description(format!("{} 已存在，是否覆盖？", path.display()))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes
        {
            return Some(path);
        }
    }
}

impl Player {
    pub(crate) fn screenshot(&mut self) {
        let Some(capture) = self
            .session
            .as_ref()
            .filter(|_| !self.opts.audio_only)
            .and_then(|s| s.capture())
        else {
            return self.toast("当前没有可截图的视频画面");
        };
        let fit = self.fit;
        self.dialog_task(move || {
            let path = screenshot_path(&capture.media)?;
            let sideways = capture.sideways;
            let result = capture
                .picture()
                .and_then(|picture| view::screenshot(&picture, &path, fit, sideways));
            if let Err(error) = result {
                rfd::MessageDialog::new()
                    .set_title("保存截图失败")
                    .set_description(error.to_string())
                    .set_level(rfd::MessageLevel::Error)
                    .show();
                return None;
            }
            Some(Selection::Saved(path))
        });
    }
    pub(crate) fn choose(&mut self, picker: Picker) {
        let directory = match picker {
            Picker::Subtitle => self
                .session
                .as_ref()
                .and_then(|s| s.path.parent())
                .map(Path::to_owned),
            _ => None,
        };
        self.dialog_task(move || picker.pick(directory).map(|paths| picker.collect(paths)));
    }
    fn dialog_task(&mut self, task: impl FnOnce() -> Option<Selection> + Send + 'static) {
        if self.dialog.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.dialog = Some(rx);
        std::thread::spawn(move || {
            if let Some(result) = task() {
                let _ = tx.send(result);
            }
        });
    }

    pub(crate) fn receive_launch(&mut self, paths: Vec<PathBuf>) {
        if self.enqueue_launch(paths) {
            self.open_pending_launches();
        }
    }

    fn enqueue_launch(&mut self, paths: Vec<PathBuf>) -> bool {
        self.window_request
            .get_or_insert(crate::WindowRequest::Raise);
        if paths.is_empty() {
            return true;
        }
        let bytes = paths.iter().fold(0usize, |total, path| {
            total
                .saturating_add(size_of::<PathBuf>())
                .saturating_add(path.as_os_str().len())
        });
        if self.pending_launch_bytes.saturating_add(bytes) > 32 * 1024 * 1024 {
            self.toast("待打开的文件请求过多");
            return false;
        }
        self.pending_launch_bytes += bytes;
        self.pending_launches.push(paths);
        true
    }

    pub(super) fn poll_launches(&mut self) {
        self.open_pending_launches();
        #[cfg(any(unix, windows))]
        for _ in 0..8 {
            let Some((paths, reply)) = self.desktop.next_launch() else {
                break;
            };
            reply.finish(self.enqueue_launch(paths));
            self.open_pending_launches();
        }
    }

    fn open_pending_launches(&mut self) {
        use crate::menu::Panel;

        if self.dialog.is_some() || !matches!(self.menu.panel, Panel::Closed | Panel::List) {
            return;
        }
        self.pending_launch_bytes = 0;
        for paths in std::mem::take(&mut self.pending_launches) {
            let sidebar = self.menu.panel == Panel::List;
            self.open_media(paths);
            if sidebar && self.menu.panel == Panel::Closed {
                self.show(Panel::List);
            }
        }
    }

    pub(super) fn poll_picker(&mut self) {
        let Some(rx) = &self.dialog else { return };
        let selection = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            result => result,
        };
        self.dialog = None;
        let (target, paths) = match selection {
            Ok(Selection::Open { target, paths }) => (target, paths),
            Ok(Selection::Saved(path)) => {
                self.toast(format!("截图已保存到\n{}", path.display()));
                #[cfg(target_os = "linux")]
                if let Some(window) = self.x11_parent() {
                    self.hint_pointer = player_x11::query_pointer_xid(window).ok();
                }
                return;
            }
            Err(_) => return,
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
        } else if self.source_has_video()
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
            return;
        }
        let added = list.files.len() - before;
        if added == 0 {
            return;
        }
        self.files_appended(i, before, added);
        self.persist();
    }
}
