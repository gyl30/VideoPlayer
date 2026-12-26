//! 用合法的窗口、按键和菜单操作检查交互结果。设置 VP_UI_SEED 可单独重放一个种子。
use super::*;
use rand::{Rng, SeedableRng, rngs::StdRng, seq::IndexedRandom};

fn seeds() -> impl Iterator<Item = u64> {
    let seed: Option<u64> = std::env::var("VP_UI_SEED")
        .ok()
        .map(|s| s.parse().expect("VP_UI_SEED 应为整数"));
    let count: u64 = std::env::var("VP_UI_CASES")
        .map_or(if seed.is_some() { 1 } else { 32 }, |s| {
            s.parse().expect("VP_UI_CASES 应为整数")
        });
    assert!(count > 0);
    (0..count).map(move |n| seed.unwrap_or(0).wrapping_add(n))
}

#[test]
fn fuzz_menu_navigation() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("menu_walk", dir.path().into(), vec![]);
    p.lib.list_mut().add(
        (0..40)
            .map(|n| dir.path().join(format!("{n}.webm")))
            .collect(),
    );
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
    for seed in seeds() {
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
    for seed in seeds() {
        let mut rng = StdRng::seed_from_u64(seed);
        let history = &files[..rng.random_range(1..=files.len())];
        p.lib.history = history.to_vec();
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
                    Library::load(dir.path()).history.is_empty(),
                    "VP_UI_SEED={seed}"
                );
            }
        }
        let saved = Library::load(dir.path());
        assert_eq!(saved.history, expected, "VP_UI_SEED={seed}");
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
