use player_core::Action;
use std::path::PathBuf;

// winit 对同一批拖入的路径逐个发事件。交给播放器前合并，才能区分纯字幕和混合拖放。
#[derive(Default)]
pub struct FileDrop(Vec<PathBuf>);

impl FileDrop {
    pub fn push(&mut self, path: PathBuf) {
        self.0.push(path);
    }

    pub fn take(&mut self) -> Option<Action> {
        (!self.0.is_empty()).then(|| Action::DropFiles(std::mem::take(&mut self.0)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_paths_reach_the_player_together_and_only_once() {
        let mut files = FileDrop::default();
        files.push("片段.srt".into());
        files.push("片段.webm".into());
        let Some(Action::DropFiles(paths)) = files.take() else {
            panic!("拖放应作为一组发送");
        };
        assert_eq!(
            paths,
            [PathBuf::from("片段.srt"), PathBuf::from("片段.webm")]
        );
        assert!(files.take().is_none());
    }
}
