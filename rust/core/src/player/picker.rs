pub(crate) mod browser;
use super::Player;
use crate::{
    library::{self, ListId},
    view,
};
pub(crate) use browser::MediaBrowser;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};

#[derive(Clone, Copy)]
pub(crate) enum Picker {
    Subtitle,
    Media(ListId),
    Append(ListId),
}

pub(super) enum Selection {
    Open {
        picker: Picker,
        paths: Vec<PathBuf>,
        folder: bool,
    },
    Saved(PathBuf),
}

impl Picker {
    pub(super) fn collect(self, paths: Vec<PathBuf>) -> Selection {
        let folder = paths.first().is_some_and(|p| p.is_dir());
        let paths = if matches!(self, Self::Subtitle) {
            paths
        } else {
            library::collect(paths)
        };
        Selection::Open {
            picker: self,
            paths,
            folder,
        }
    }
}

fn screenshot_path(media: &Path) -> Option<PathBuf> {
    let name = media
        .file_stem()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("frame");
    let timestamp = cairo::glib::DateTime::now_local()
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
        let directory = self
            .session
            .as_ref()
            .and_then(|s| s.path.parent())
            .map(Path::to_owned);
        if matches!(picker, Picker::Subtitle) {
            self.dialog_task(move || {
                let mut dialog = rfd::FileDialog::new()
                    .set_title("载入字幕文件")
                    .add_filter("字幕", library::SUBS);
                if let Some(dir) = directory {
                    dialog = dialog.set_directory(dir);
                }
                dialog.pick_file().map(|path| picker.collect(vec![path]))
            });
        } else {
            self.browser = Some(MediaBrowser::new(picker, directory));
            self.preview.clear();
            self.interaction.open_hover = None;
            self.dirty = true;
        }
    }

    pub(super) fn browser_action(&mut self, action: crate::Action) {
        let Some(browser) = &mut self.browser else {
            return;
        };
        let outcome = browser.input(action, self.size, &self.state.theme);
        self.finish_browser(outcome);
    }

    fn finish_browser(&mut self, outcome: browser::Outcome) {
        match outcome {
            browser::Outcome::Close => self.browser = None,
            browser::Outcome::Open(paths) => {
                let Some(browser) = self.browser.take() else {
                    return;
                };
                let picker = browser.picker;
                self.dialog_task(move || Some(picker.collect(paths)));
            }
            browser::Outcome::Redraw => {}
            browser::Outcome::Idle => return,
        }
        self.dirty = true;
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

        if self.dialog.is_some()
            || self.browser.is_some()
            || !matches!(self.menu.panel, Panel::Closed | Panel::List)
        {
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
        if let Some(browser) = &mut self.browser {
            let outcome = browser.poll();
            self.finish_browser(outcome);
        }
        let Some(rx) = &self.dialog else { return };
        let selection = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            result => result,
        };
        self.dialog = None;
        let (picker, paths, folder) = match selection {
            Ok(Selection::Open {
                picker,
                paths,
                folder,
            }) => (picker, paths, folder),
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
        let target = match picker {
            Picker::Subtitle => return self.open_files(paths),
            Picker::Media(id) | Picker::Append(id) => id,
        };
        if paths.is_empty() {
            return self.toast(if folder {
                "当前文件夹及其子文件夹中没有可用的媒体文件"
            } else {
                "选择的文件已不存在"
            });
        }
        let Some((list, first)) = self.append_files(target, paths) else {
            return;
        };
        // 从播放列表添加时保留当前播放状态，主入口选文件时播放首项。
        if matches!(picker, Picker::Media(_)) {
            if !folder {
                self.lib.active = list;
                self.choose_file(first);
            } else if self.menu.panel != crate::menu::Panel::List {
                self.show(crate::menu::Panel::List);
            }
        }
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

    fn append_files(&mut self, id: ListId, paths: Vec<PathBuf>) -> Option<(usize, usize)> {
        let Some(i) = self.lib.index_of(id) else {
            self.toast("目标播放列表已删除，未添加文件");
            return None;
        };
        let list = &mut self.lib.lists[i];
        let before = list.files.len();
        let first = list.add(paths)?;
        let added = list.files.len() - before;
        if added != 0 {
            self.files_appended(i, before, added);
            self.persist();
        }
        Some((i, first))
    }
}
