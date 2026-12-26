//! 用合法的窗口、按键和菜单操作检查交互结果。设置 VP_UI_SEED 可单独重放一个种子。
use super::*;
use rand::{Rng, SeedableRng, rngs::StdRng, seq::IndexedRandom};

#[test]
fn fuzz_menu_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("menu_walk", dir.path().into(), vec![]);
    p.lib.list_mut().files = (0..40)
        .map(|n| dir.path().join(format!("{n}.webm")))
        .collect();
    let keys = [
        "Up",
        "Down",
        "Tab",
        "Shift+Tab",
        "Home",
        "End",
        "PageUp",
        "PageDown",
    ];
    for seed in crate::test_seeds() {
        let mut rng = StdRng::seed_from_u64(seed);
        p.resize(640, 318);
        p.dispatch(Action::Playlist);
        for step in 0..128 {
            match rng.random_range(0..6) {
                0 => p.resize(rng.random_range(500..=1000), rng.random_range(238..=568)),
                1 => p.dispatch(Action::Scroll(if rng.random() { 1. } else { -1. })),
                2 if p.menu.nested() => p.dispatch(Action::Key("Escape".into())),
                2 => p.dispatch(Action::Key("Right".into())),
                _ => p.dispatch(Action::Key(keys.choose(&mut rng).unwrap().to_string())),
            }
            let cap = view::Layout::new(&p).capacity;
            let start = p.menu.scroll;
            let focus = p.menu.focus.expect("菜单应有选中行");
            let msg = format!(
                "VP_UI_SEED={seed} 第 {} 步 {:?}，每页 {cap} 行，起点 {start}，焦点 {focus}",
                step + 1,
                p.menu.panel
            );
            assert!((start..start + cap).contains(&focus), "{msg}");
            // 页码和第一行必须对应，否则换页会跳过或重复显示条目。
            assert_eq!(start % cap, 0, "{msg}");
        }
        if p.menu.nested() {
            p.dispatch(Action::Key("Escape".into()));
        }
        p.dispatch(Action::Key("Escape".into()));
        assert!(!p.state().menu_open, "VP_UI_SEED={seed} 无法退出菜单");
    }
}

#[test]
fn fuzz_history_and_help() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("history_walk", dir.path().into(), vec![]);
    let files: Vec<_> = (0..20)
        .map(|n| {
            let path = dir.path().join(format!("演示 {n}.webm"));
            std::fs::write(&path, []).unwrap();
            path
        })
        .collect();
    p.lib.list_mut().positions.insert(files[0].clone(), 18);
    let mut other = library::List::new("其他".into());
    let outside = dir.path().join("其他.webm");
    other.positions.insert(outside.clone(), 35);
    p.lib.lists.push(other);
    for seed in crate::test_seeds() {
        let mut rng = StdRng::seed_from_u64(seed);
        let history = &files[..rng.random_range(1..=files.len())];
        p.lib.history.paths = history.to_vec();
        p.save();
        p.resize(640, 318);
        p.dispatch(Action::Help);
        let volume = p.state().volume;
        for _ in 0..32 {
            let key = [
                "Home", "End", "PageUp", "PageDown", "Up", "Down", "Space", "Enter",
            ]
            .choose(&mut rng)
            .unwrap();
            p.dispatch(Action::Key((*key).into()));
            assert_eq!(p.menu.panel, Panel::Help, "VP_UI_SEED={seed}");
            assert_eq!(p.state().volume, volume, "VP_UI_SEED={seed}");
            if rng.random_ratio(1, 4) {
                p.resize(640, rng.random_range(238..=568));
                let cap = view::Layout::new(&p).capacity;
                assert_eq!(p.menu.scroll % cap, 0, "VP_UI_SEED={seed} 帮助页错位");
            }
        }
        p.dispatch(Action::History);
        p.resize(rng.random_range(500..=1000), rng.random_range(238..=568));
        let (keys, expected): (&[&str], &[_]) = match rng.random_range(0..4) {
            0 => (&["Enter"], history),
            1 => (&["Escape"], history),
            2 => (&["Down", "Enter", "Enter"], &[]),
            _ => (&["Down", "Enter", "Down", "Enter"], history),
        };
        for key in ["End", "Enter"].iter().chain(keys) {
            p.dispatch(Action::Key((*key).into()));
            if p.menu.panel == Panel::Cleared {
                assert!(
                    Library::load(dir.path()).history.paths.is_empty(),
                    "VP_UI_SEED={seed}"
                );
            }
        }
        let saved = Library::load(dir.path());
        assert_eq!(saved.history.paths, expected, "VP_UI_SEED={seed}");
        assert_eq!(
            saved.lists[0].positions.get(&files[0]),
            Some(&18),
            "VP_UI_SEED={seed}"
        );
        assert_eq!(
            saved.lists[1].positions.get(&outside),
            Some(&35),
            "VP_UI_SEED={seed}"
        );
        p.dispatch(Action::Key("Escape".into()));
    }
}

#[test]
fn resized_page_matches_fresh_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("page_resize", dir.path().into(), vec![]);
    p.resize(500, 258);
    p.dispatch(Action::Menu);
    p.dispatch(Action::Key("PageDown".into()));
    p.resize(640, 318);
    let resized = p.frame().unwrap();

    // 回到同一选项后，页眉、可见条目、焦点和页码都应保持不变。
    for key in ["Up", "Down"] {
        p.dispatch(Action::Key(key.into()));
    }
    assert!(
        resized.rgba == p.frame().unwrap().rgba,
        "放大后第一页缺少开头的条目"
    );
}

#[test]
fn fuzz_batch_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("batch_walk", dir.path().into(), vec![]);
    let key = |k: &str| Action::Key(k.into());
    for seed in crate::test_seeds() {
        let mut rng = StdRng::seed_from_u64(seed);
        let n = rng.random_range(1..=40);
        let files: Vec<_> = (0..n)
            .map(|i| dir.path().join(format!("{i}.webm")))
            .collect();
        let mut marked = vec![false; n];
        p.lib = Library::default();
        p.lib.list_mut().files = files.clone();
        let selected = rng.random_range(0..n);
        p.lib.list_mut().selected = selected;
        for action in [Action::Playlist, key("Home"), key("Down"), key("Enter")] {
            p.dispatch(action);
        }
        for _ in 0..16 {
            let height = rng.random_range(238..=640);
            p.resize(640, height);
            let i = rng.random_range(0..n);
            match rng.random_range(0..5) {
                0 => {
                    p.dispatch(key("Home"));
                    if marked.contains(&true) {
                        p.dispatch(key("Down"));
                    }
                    p.dispatch(key("Space"));
                    let select_all = marked.contains(&false);
                    marked.fill(select_all);
                }
                1 => {
                    p.dispatch(key("End"));
                    for _ in i + 1..n {
                        p.dispatch(key("Up"));
                    }
                    p.dispatch(key("Enter"));
                    marked[i] = !marked[i];
                }
                _ => {
                    // 从页首翻到目标页，点击文件行中点。前三行是批量操作。
                    p.dispatch(key("Home"));
                    let cap = view::Layout::new(&p).capacity;
                    for _ in 0..(i + 3) / cap {
                        p.dispatch(Action::Scroll(-1.));
                    }
                    let row = if height >= 540 { 32. } else { 27. };
                    let y = 44. + row * (((i + 3) % cap) as f64 + 0.5);
                    p.dispatch(Action::Pointer(0.8, y / f64::from(height)));
                    marked[i] = !marked[i];
                }
            }
            assert_eq!(p.menu.panel, Panel::Batch, "VP_UI_SEED={seed}");
        }
        if !marked.contains(&true) {
            p.dispatch(key("End"));
            p.dispatch(key("Enter"));
            marked[n - 1] = true;
        }
        p.dispatch(key("Home"));
        p.dispatch(key("Enter"));
        let saved = Library::load(dir.path());
        let kept: Vec<_> = files
            .iter()
            .enumerate()
            .filter(|(i, _)| !marked[*i])
            .collect();
        let expected = kept
            .iter()
            .find(|(i, _)| *i >= selected)
            .or_else(|| kept.last());
        let list = saved.list();
        assert_eq!(p.menu.panel, Panel::List, "VP_UI_SEED={seed}");
        assert!(
            list.files.iter().eq(kept.iter().map(|(_, path)| *path)),
            "VP_UI_SEED={seed}"
        );
        assert_eq!(
            list.files.get(list.selected),
            expected.map(|(_, path)| *path),
            "VP_UI_SEED={seed}"
        );
        p.dispatch(key("Escape"));
    }
}
