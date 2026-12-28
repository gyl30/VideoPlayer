use super::*;
use crate::{Player, menu::Panel};
use std::time::{Duration, Instant};

fn settle(player: &mut Player) {
    let start = Instant::now();
    while player.browser.as_ref().is_some_and(MediaBrowser::loading) || player.dialog.is_some() {
        assert!(start.elapsed() < Duration::from_secs(4), "选择媒体超时");
        std::thread::sleep(Duration::from_millis(2));
        player.poll_picker();
    }
}

fn open(player: &mut Player, path: &Path) {
    player.dispatch(Action::OpenMenu);
    settle(player);
    player.dispatch(Action::Key("Ctrl+L".into()));
    player.dispatch(Action::Text(path.to_string_lossy().into_owned()));
    player.dispatch(Action::Key("Return".into()));
    settle(player);
}

#[test]
fn browser_current_folder_adds_descendants_without_starting_playback() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("picker_folder", dir.path().join("config"), vec![]);
    p.resize(800, 540);
    let media = dir.path().join("新建播放集");
    fs::create_dir_all(media.join("片段")).unwrap();
    for file in ["曲目.WAV", "readme.txt", "片段/clip.mp4"] {
        fs::write(media.join(file), []).unwrap();
    }
    open(&mut p, &media);
    p.dispatch(Action::Pointer(0.3, 0.293));
    p.dispatch(Action::Pointer(0.1, 0.93));
    settle(&mut p);
    assert!(p.browser.is_none());
    assert_eq!(p.menu.panel, Panel::List);
    assert!(p.session.is_none());
    assert_eq!(p.lib.list().files.len(), 2);
    assert!(p.lib.list().files.contains(&media.join("曲目.WAV")));
    assert!(p.lib.list().files.contains(&media.join("片段/clip.mp4")));
}

#[test]
fn browser_filters_and_selects_files_for_the_chosen_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("picker_files", dir.path().join("config"), vec![]);
    let media = dir.path().join("媒体");
    fs::create_dir(&media).unwrap();
    for file in ["a.wav", "b.MP4", "c.txt", "d.mkv", "e.flac", "f.mp4"] {
        fs::write(media.join(file), []).unwrap();
    }
    p.resize(800, 540);
    p.browser = Some(MediaBrowser::new(
        Picker::Append(p.lib.list().id),
        Some(media.clone()),
    ));
    settle(&mut p);
    // 展开文件类型，选择视频，选中第一及第三行。
    p.dispatch(Action::Pointer(0.4, 0.84));
    p.dispatch(Action::Pointer(0.4, 0.665));
    p.dispatch(Action::Pointer(0.35, 0.293));
    p.dispatch(Action::Surface(SurfaceEvent::Toggle, 0.35, 0.426));
    p.dispatch(Action::Key("Enter".into()));
    settle(&mut p);
    assert!(p.browser.is_none());
    assert_eq!(
        p.lib.list().files,
        [media.join("b.MP4"), media.join("f.mp4")]
    );
    assert!(p.session.is_none());
}

#[test]
fn browser_keeps_failed_navigation_open_and_confines_new_folder_names() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("picker_error", dir.path().join("config"), vec![]);
    let media = dir.path().join("媒体");
    fs::create_dir(&media).unwrap();
    open(&mut p, &media);
    p.dispatch(Action::Key("Ctrl+Shift+N".into()));
    p.dispatch(Action::Text("../escape".into()));
    p.dispatch(Action::Key("Return".into()));
    settle(&mut p);
    assert!(!dir.path().join("escape").exists());
    p.dispatch(Action::Key("Ctrl+A".into()));
    p.dispatch(Action::Text("音乐".into()));
    p.dispatch(Action::Key("Return".into()));
    settle(&mut p);
    assert!(media.join("音乐").is_dir());
    p.dispatch(Action::Key("Alt+Left".into()));
    settle(&mut p);
    p.dispatch(Action::Text("不存在的路径".into()));
    p.dispatch(Action::Key("Return".into()));
    settle(&mut p);
    let browser = p.browser.as_ref().unwrap();
    assert_eq!(browser.dir, media);
    assert!(!browser.error.is_empty());
    p.dispatch(Action::Key("Esc".into()));
    assert!(p.browser.is_none());
    assert!(p.lib.list().files.is_empty());
}
