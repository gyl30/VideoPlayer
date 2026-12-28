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
            let previous_focus = p.menu.focus;
            let previous_panel = p.menu.panel;
            let operation = rng.random_range(0..6);
            match operation {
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
            let first = p.menu.first_row();
            if p.menu.panel == Panel::List {
                assert!(start <= 41usize.saturating_sub(cap), "{msg}");
                if operation <= 1 {
                    assert_eq!(p.menu.focus, previous_focus, "{msg}");
                } else if previous_panel == Panel::List && operation != 2 {
                    assert!(
                        focus < p.menu.pinned() || (first..first + cap).contains(&focus),
                        "{msg}"
                    );
                }
            } else {
                assert!((first..first + cap).contains(&focus), "{msg}");
                assert_eq!(start % cap, 0, "{msg}");
            }
        }
        if p.menu.nested() {
            p.dispatch(Action::Key("Escape".into()));
        }
        p.dispatch(Action::Key("Escape".into()));
        assert!(
            p.state().playlist_open,
            "VP_UI_SEED={seed} Esc 不应关闭列表"
        );
        p.dispatch(Action::Playlist);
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
    let mut other = library::List::new("其他".into());
    let outside = dir.path().join("其他.webm");
    other.positions.insert(outside.clone(), 35);
    p.lib.lists.push(other);
    for seed in crate::test_seeds() {
        let mut rng = StdRng::seed_from_u64(seed);
        let history = &files[..rng.random_range(1..=files.len())];
        p.lib.history.paths = history.to_vec();
        p.lib.list_mut().positions.insert(files[0].clone(), 18);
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
                let bounds = view::Layout::new(&p);
                assert!(bounds.help_fits(), "VP_UI_SEED={seed} 帮助页超界");
            }
        }
        p.dispatch(Action::History);
        assert_eq!(p.menu.panel, Panel::Help, "VP_UI_SEED={seed}");
        p.dispatch(Action::Key("Escape".into()));
        p.dispatch(Action::History);
        assert_eq!(p.menu.panel, Panel::History, "VP_UI_SEED={seed}");
        p.resize(rng.random_range(500..=1000), rng.random_range(238..=568));
        let clear = rng.random();
        let expected: &[_] = if clear { &[] } else { history };
        p.dispatch(Action::Key("End".into()));
        p.dispatch(Action::Key(if clear { "Enter" } else { "Escape" }.into()));
        let saved = Library::load(dir.path());
        assert_eq!(saved.history.paths, expected, "VP_UI_SEED={seed}");
        assert_eq!(
            saved.lists[0].positions.get(&files[0]),
            (!clear).then_some(&18),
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

fn playlist_row_center(height: u32, row: usize) -> f64 {
    let spacing = if height >= 540 { 32. } else { 27. };
    (44. + spacing * (row as f64 + 0.5)) / f64::from(height)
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
        p.dispatch(Action::Playlist);
        p.show(Panel::Batch);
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
                    let y = playlist_row_center(height, (i + 3) % cap);
                    p.dispatch(Action::Pointer(0.8, y));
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
        p.dispatch(Action::Playlist);
    }
}

#[test]
fn fullscreen_edge_is_stable_across_separate_toolbar_leave_and_pointer_events() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("edge", dir.path().into(), vec![]);
    p.resize(1000, 600);
    p.set_fullscreen(true);
    let at = |p: &mut Player, gap: f64| {
        let y = 1. - (f64::from(player_ui::layout::BAR_HEIGHT) + gap) / 600.;
        p.dispatch(Action::Surface(player_ui::SurfaceEvent::Move, 0.5, y));
    };
    at(&mut p, 2.);
    assert!(!p.state.controls);
    at(&mut p, -15.);
    assert!(p.state.controls);
    p.dispatch(Action::ControlsHover(false));
    at(&mut p, 2.);
    assert!(p.state.controls);
    at(&mut p, 5.);
    assert!(p.state.controls);
    at(&mut p, 9.);
    assert!(!p.state.controls);
    at(&mut p, 2.);
    assert!(!p.state.controls);
}

#[test]
fn fullscreen_stays_visible_while_interacting_and_restores_sidebar() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("fullscreen_focus", dir.path().into(), vec![]);
    p.dispatch(Action::Playlist);
    p.set_fullscreen(true);
    let idle = |p: &mut Player| {
        p.last_motion = Instant::now() - Duration::from_secs(4);
        p.sync();
        p.state.controls
    };
    assert!(!idle(&mut p));
    for (engaged, released) in [
        (Action::ControlsHover(true), Action::ControlsHover(false)),
        (Action::ControlsFocus(true), Action::ControlsFocus(false)),
        (Action::Key("Tab".into()), Action::Key("Escape".into())),
    ] {
        p.dispatch(engaged);
        assert!(idle(&mut p));
        p.dispatch(released);
        assert!(!idle(&mut p));
    }
    p.dispatch(Action::Playlist);
    assert!(!idle(&mut p));
    p.dispatch(Action::Motion);
    assert!(p.state.cursor_visible && !p.state.controls);
    p.dispatch(Action::Surface(player_ui::SurfaceEvent::Move, 0.5, 0.98));
    assert!(p.state.controls && p.state.playlist_open);
    p.dispatch(Action::Surface(player_ui::SurfaceEvent::Move, 0.5, 0.3));
    assert!(!p.state.controls);
    p.dispatch(Action::Key("Escape".into()));
    assert!(!p.state.fullscreen);
    assert!(p.state.playlist_open && idle(&mut p));
}

#[test]
fn sidebar_selects_without_playing_and_persists_drag_width() {
    use player_ui::SurfaceEvent::*;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("split_select", dir.path().into(), vec![]);
    p.lib.list_mut().files = (0..8)
        .map(|i| dir.path().join(format!("样片{i}.webm")))
        .collect();
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Surface(Down, 0.737, 0.4));
    p.dispatch(Action::Pointer(0.737, 0.4));
    p.dispatch(Action::Surface(Move, 0.63, 0.4));
    p.dispatch(Action::Surface(Up, 0.63, 0.4));
    assert_eq!(Library::load(dir.path()).playlist_width, 367);
    let file_y = |index: usize| (103. + index as f64 * 34.) / 540.;
    p.dispatch(Action::Pointer(0.8, file_y(1)));
    assert!(!p.state.playing);
    p.dispatch(Action::Surface(Range, 0.8, file_y(4)));
    assert_eq!(p.menu.marked.len(), 4);
    p.dispatch(Action::Surface(Toggle, 0.8, file_y(2)));
    assert_eq!(p.menu.marked.len(), 3);
    p.dispatch(Action::Surface(Context, 0.8, file_y(1)));
    assert_eq!(p.menu.panel, Panel::FileContext(1));
    assert_eq!(p.rows()[0].label, "从播放列表移除所选文件");
    p.dispatch(Action::Key("Escape".into()));
    p.dispatch(Action::Key("Ctrl+A".into()));
    assert_eq!(p.menu.marked.len(), 8);
    p.dispatch(Action::Key("Delete".into()));
    assert!(p.lib.list().files.is_empty());
}

#[test]
fn single_open_target_follows_window_geometry() {
    use crate::view::OpenTarget;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("open_targets", dir.path().into(), vec![]);
    for (w, h) in [(500, 224), (640, 312), (1024, 640)] {
        p.resize(w, h);
        let y = 0.5 + 88. / h as f64;
        assert_eq!(OpenTarget::hit((w, h), 0.5, y), Some(OpenTarget));
        assert_eq!(OpenTarget::hit((w, h), 0.5 + 62. / w as f64, y), None);
        p.dispatch(Action::Pointer(0.5, y));
        assert!(p.browser.is_some());
        p.dispatch(Action::Key("Escape".into()));
    }
}

#[test]
fn fullscreen_popup_and_footer_stay_above_the_toolbar() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("menu_insets", dir.path().into(), vec![]);
    p.resize(1000, 650);
    p.set_fullscreen(true);
    p.dispatch(Action::Speed);
    let l = view::Layout::new(&p);
    assert_eq!(l.hit(0.67, 534. / 650.), Some(5));
    assert_eq!(l.hit(0.67, 604. / 650.), None);
    p.dispatch(Action::Key("Escape".into()));
    p.dispatch(Action::Help);
    let l = view::Layout::new(&p);
    assert!(l.help_fits());
    assert!(l.close_help(0.798, 67. / 650.));
    assert!(!l.close_help(0.798, 604. / 650.));
}

#[test]
fn volume_visibility_follows_window_width_across_themes() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("volume_width", dir.path().into(), vec![]);
    for width in [680, 679, 680] {
        for theme in ["xp", "light", "macos", "dark"] {
            let frame = player_ui::title::WindowState::default().frame(theme, false);
            let inner = width - 2 * frame.width;
            p.resize_in_window(inner, 540, width);
            assert_eq!(p.state().compact, width < 680, "{theme} {width}");
            assert_eq!(p.size.0, inner);
        }
    }
}

#[test]
fn fuzz_splitter_drag_and_resize() {
    use player_ui::SurfaceEvent::*;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("split_drag", dir.path().into(), vec![]);
    p.dispatch(Action::Playlist);
    for seed in crate::test_seeds() {
        let mut rng = StdRng::seed_from_u64(seed);
        let width: u32 = rng.random_range(500..=3840);
        let saved = rng.random_range(220..=480);
        let offset = rng.random_range(-1..=7);
        let delta = rng.random_range(-320..=320);
        let end = if rng.random_bool(0.5) { Up } else { Leave };
        p.lib.playlist_width = saved;
        p.lib.save(dir.path()).unwrap();
        p.resize(width, 540);
        let max = width.saturating_sub(320 + 7).clamp(220, 480);
        let visible = saved.min(max);
        let start = (width - visible - 7) as i32 + offset;
        let x = |dx| f64::from(start + dx) / f64::from(width);
        for (event, dx) in [(Down, 0), (Move, delta), (end, delta), (Move, -delta)] {
            p.dispatch(Action::Surface(event, x(dx), 0.5));
        }
        let expected = if (0..7).contains(&offset) {
            (visible as i32 - delta).clamp(220, max as i32) as u32
        } else {
            saved
        };
        let stored = Library::load(dir.path());
        assert_eq!(
            (stored.list().id, stored.playlist_width),
            (p.lib.list().id, expected),
            "VP_UI_SEED={seed} {end:?}"
        );
        p.resize(1000, 540);
        assert_eq!(
            view::Layout::new(&p).viewport_width(&p),
            f64::from(1000 - 7 - expected),
            "VP_UI_SEED={seed} width={width} saved={saved} offset={offset} delta={delta} {end:?}"
        );
    }
}

#[test]
fn splitter_preserves_grab_point_and_restores_width_after_resize() {
    use player_ui::SurfaceEvent::*;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("split_width", dir.path().into(), vec![]);
    let edge = |p: &mut Player| {
        let frame = p.frame().unwrap();
        frame
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .position(|px| *px == [42, 48, 56, 255] || *px == [25, 28, 33, 255])
            .unwrap()
    };
    let drag = |p: &mut Player, start: f64, end: f64| {
        let width = p.size.0 as f64;
        for (event, x) in [(Down, start), (Move, end), (Up, end)] {
            p.dispatch(Action::Surface(event, x / width, 0.4));
        }
    };
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    assert_eq!(edge(&mut p), 733);
    drag(&mut p, 736., 601.);
    assert_eq!(edge(&mut p), 598);
    p.resize(680, 540);
    assert_eq!(edge(&mut p), 320);
    p.set_fullscreen(true);
    p.dispatch(Action::ControlsHover(true));
    p.dispatch(Action::Playlist);
    assert_eq!(edge(&mut p), 285);
    p.set_fullscreen(false);
    p.resize(1000, 540);
    assert_eq!(edge(&mut p), 598);
    for (start, end, expected) in [(599., 395., 513), (517., 890., 773), (774., 714., 713)] {
        drag(&mut p, start, end);
        assert_eq!(edge(&mut p), expected);
    }
    assert_eq!(Library::load(dir.path()).playlist_width, 280);
}

#[test]
fn splitter_and_first_playlist_column_have_distinct_hits() {
    use player_ui::SurfaceEvent::*;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("split_edges", dir.path().into(), vec![]);
    p.lib.list_mut().files.push(dir.path().join("edge.webm"));
    p.resize(696, 540);
    p.dispatch(Action::Playlist);
    let y = 103. / 540.;
    let first = 436. / 696.;
    p.dispatch(Action::Surface(Down, first, y));
    p.dispatch(Action::Pointer(first, y));
    p.dispatch(Action::Surface(Up, first, y));
    assert_eq!(p.menu.marked.len(), 1);
    p.resize(680, 540);
    p.dispatch(Action::Surface(Down, 413. / 680., y));
    p.dispatch(Action::Surface(Move, 393. / 680., y));
    p.dispatch(Action::Surface(Up, 393. / 680., y));
    assert_eq!(Library::load(dir.path()).playlist_width, 280);
}

#[test]
fn splitter_highlights_only_while_hovered() {
    use player_ui::SurfaceEvent::*;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("split_hover", dir.path().into(), vec![]);
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    for (event, x, fill) in [
        (Move, 0.733, [56, 63, 73, 255]),
        (Move, 0.74, [25, 28, 33, 255]),
        (Move, 0.739, [56, 63, 73, 255]),
        (Leave, 0., [25, 28, 33, 255]),
    ] {
        p.dispatch(Action::Surface(event, x, 0.5));
        let frame = p.frame().unwrap();
        let start = (1000 * 270 + 733) * 4;
        let strip = &frame.rgba[start..start + 7 * 4];
        assert_eq!(strip[..4], [42, 48, 56, 255]);
        assert_eq!(strip[4..], fill.repeat(6));
    }
}

#[test]
fn splitter_release_outside_limits_cannot_activate_rows() {
    use player_ui::SurfaceEvent::*;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("split_end", dir.path().into(), vec![]);
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    for (start, end) in [(0.737, 0.25), (0.517, 0.94)] {
        for event in [
            Action::Surface(Down, start, 0.11),
            Action::Surface(Move, end, 0.11),
            Action::Surface(Up, end, 0.11),
            Action::Pointer(end, 0.11),
        ] {
            p.dispatch(event);
        }
        assert_eq!(p.menu.panel, Panel::List);
    }
}

#[test]
fn delete_after_arrow_removes_the_focused_file_only() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("select_delete", dir.path().into(), vec![]);
    let files: Vec<_> = (0..3)
        .map(|i| dir.path().join(format!("{i}.webm")))
        .collect();
    p.lib.list_mut().files.clone_from(&files);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Pointer(0.8, 103. / 540.));
    for key in ["Down", "Delete"] {
        p.dispatch(Action::Key(key.into()));
    }
    assert_eq!(p.lib.list().files, [files[0].clone(), files[2].clone()]);
}

#[test]
fn fuzz_playlist_delete_selection() {
    use player_ui::SurfaceEvent::{Range, Toggle};
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("playlist_selection", dir.path().into(), vec![]);
    let files: Vec<_> = (0..10)
        .map(|i| dir.path().join(format!("片段{i}.webm")))
        .collect();
    for seed in crate::test_seeds() {
        let mut rng = StdRng::seed_from_u64(seed);
        let n = rng.random_range(2..=files.len());
        p.lib = Library::default();
        p.lib.list_mut().files = files[..n].to_vec();
        let id = p.lib.list().id;
        p.lib.save(dir.path()).unwrap();
        let height = if seed % 2 == 0 { 540 } else { 480 };
        p.resize(1000, height);
        p.dispatch(Action::Playlist);
        let y = |i: usize| (103. + i as f64 * 34.) / f64::from(height);
        let mut marked = vec![false; n];
        let mut anchor = rng.random_range(0..n);
        p.dispatch(Action::Pointer(0.85, y(anchor)));
        marked[anchor] = true;
        for _ in 0..rng.random_range(1..=12) {
            let i = rng.random_range(0..n);
            match rng.random_range(0..4) {
                0 => {
                    p.dispatch(Action::Pointer(0.85, y(i)));
                    marked.fill(false);
                    marked[i] = true;
                    anchor = i;
                }
                1 => {
                    p.dispatch(Action::Surface(Toggle, 0.85, y(i)));
                    marked[i] = !marked[i];
                    anchor = i;
                }
                2 => {
                    p.dispatch(Action::Surface(Range, 0.85, y(i)));
                    marked.fill(false);
                    marked[anchor.min(i)..=anchor.max(i)].fill(true);
                }
                _ => {
                    p.dispatch(Action::Key("Ctrl+A".into()));
                    marked.fill(true);
                }
            }
        }
        let kept: Vec<_> = files
            .iter()
            .zip(marked)
            .filter(|(_, selected)| !selected)
            .map(|(path, _)| path.clone())
            .collect();
        p.dispatch(Action::Key("Delete".into()));
        assert_eq!(p.lib.list().files, kept, "VP_UI_SEED={seed}");
        let saved = Library::load(dir.path());
        assert_eq!(saved.list().id, id, "VP_UI_SEED={seed}");
        assert_eq!(saved.list().files, kept, "VP_UI_SEED={seed}");
        p.dispatch(Action::Playlist);
    }
}

#[test]
fn keyboard_can_choose_a_playlist_and_copy_a_range_before_saving() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("editor-keys", dir.path().into(), vec![]);
    let files = ["a.webm", "b.webm", "c.webm"].map(|name| dir.path().join(name));
    p.lib.list_mut().files = files.to_vec();
    for name in ["第二", "第三"] {
        p.lib.lists.push(library::List::new(name.into()));
    }
    p.dispatch(Action::Playlist);
    p.resize(1000, 540);
    p.dispatch(Action::Pointer(0.971, 29. / 540.));
    for key in [
        "Tab",
        "Tab",
        "Tab",
        "Tab",
        "Enter",
        "End",
        "Enter",
        "Home",
        "Shift+Down",
        "Tab",
        "Tab",
        "Tab",
        "Tab",
        "Tab",
        "Enter",
    ] {
        p.dispatch(Action::Key(key.into()));
    }
    assert!(p.rows().iter().any(|r| r.label == "第三  (2)"));
    assert!(p.lib.lists[2].files.is_empty());
    p.dispatch(Action::Key("Enter".into()));
    let saved = Library::load(dir.path());
    assert_eq!(saved.lists[2].files, files[..2]);
    assert_eq!(saved.list().files, files);
}

#[test]
fn playlist_editor_discards_changes_or_commits_without_losing_new_files() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, incoming] = ["a.webm", "b.webm", "later.webm"].map(|name| dir.path().join(name));
    std::fs::write(&incoming, []).unwrap();
    let mut p = Player::create("editor", dir.path().into(), vec![]);
    p.lib.list_mut().files = vec![a.clone(), b.clone()];
    p.lib.lists.push(library::List::new("目标".into()));
    p.persist();
    p.dispatch(Action::Playlist);
    p.resize(1000, 540);
    for commit in [false, true] {
        let click =
            |p: &mut Player, x: f64, y: f64| p.dispatch(Action::Pointer(x / 1000., y / 540.));
        click(&mut p, 971., 29.);
        click(&mut p, 145., 177.);
        click(&mut p, 500., 294.);
        click(&mut p, 145., 145.);
        click(&mut p, 110., 506.);
        assert!(!p.rows().iter().any(|r| r.label.contains("webm")));
        assert!(p.rows().iter().any(|r| r.label == "目标  (1)"));
        p.frame().unwrap();
        assert_eq!(
            Library::load(dir.path()).list().files,
            [a.clone(), b.clone()]
        );
        if commit {
            p.dispatch(Action::DropFiles(vec![incoming.clone()]));
            click(&mut p, 901., 506.);
        } else {
            p.dispatch(Action::Key("Escape".into()));
            assert_eq!(p.lib.list().files, [a.clone(), b.clone()]);
            assert!(p.lib.lists[1].files.is_empty());
        }
    }
    let saved = Library::load(dir.path());
    assert_eq!(saved.list().files, [incoming]);
    assert_eq!(saved.lists[1].files, [b]);
}

#[test]
fn repeated_playlist_names_keep_distinct_identities() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("same_name", dir.path().into(), vec![]);
    let name = p.lib.list().name.clone();
    p.dispatch(Action::Playlist);
    p.resize(1000, 540);
    p.dispatch(Action::Pointer(0.971, 29. / 540.));
    p.dispatch(Action::Pointer(0.895, 68. / 540.));
    p.dispatch(Action::Text(name.clone()));
    p.key("Enter");
    assert_eq!(p.lib.lists.len(), 1);
    p.dispatch(Action::Key("Enter".into()));
    let saved = Library::load(dir.path());
    assert_eq!(saved.lists.len(), 2);
    assert_eq!(saved.lists[0].name, name);
    assert_eq!(saved.lists[1].name, name);
    assert_ne!(saved.lists[0].id, saved.lists[1].id);
}

#[test]
fn sidebar_folds_each_list_and_scopes_selection_to_its_source() {
    use player_ui::SurfaceEvent::{Context, Double, Toggle};
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("sidebar_tree", dir.path().into(), vec![]);
    let shared = dir.path().join("重复.webm");
    let other = dir.path().join("另一项.webm");
    p.lib.list_mut().files = vec![shared.clone()];
    let mut second = library::List::new("另一组".into());
    second.files = vec![shared.clone(), other.clone()];
    p.lib.lists.push(second);
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    let row = |i| (69. + f64::from(i) * 34.) / 540.;
    let labels = |p: &Player| p.rows().into_iter().map(|r| r.label).collect::<Vec<_>>();
    assert!(labels(&p).ends_with(&["另一组".into(), "重复.webm".into(), "另一项.webm".into()]));
    p.dispatch(Action::Surface(Double, 0.85, row(2)));
    assert_eq!(labels(&p).last().unwrap(), "另一组");
    let saved = Library::load(dir.path());
    assert!(!saved.lists[0].collapsed);
    assert!(saved.lists[1].collapsed);
    p.dispatch(Action::Key("Right".into()));
    assert_eq!(labels(&p).last().unwrap(), "另一项.webm");
    assert!(!Library::load(dir.path()).lists[1].collapsed);
    p.dispatch(Action::Key("Enter".into()));
    assert_eq!(labels(&p).last().unwrap(), "另一组");
    p.dispatch(Action::Pointer(0.76, row(2)));
    assert_eq!(labels(&p).last().unwrap(), "另一项.webm");
    p.dispatch(Action::Surface(Context, 0.85, row(2)));
    assert!(labels(&p).iter().any(|label| label == "重命名播放列表"));
    p.dispatch(Action::Key("Escape".into()));
    p.dispatch(Action::Pointer(0.85, row(1)));
    p.dispatch(Action::Surface(Toggle, 0.85, row(4)));
    assert_eq!(p.menu.marked.len(), 2);
    p.dispatch(Action::Key("Delete".into()));
    let saved = Library::load(dir.path());
    assert_eq!(saved.lists[0].files, std::slice::from_ref(&shared));
    assert_eq!(saved.lists[1].files, [shared]);
    assert!(!p.state().playing);
}

#[test]
fn playlist_rename_replaces_selected_name_and_ignores_outside_click() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("rename", dir.path().into(), vec![]);
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Surface(
        player_ui::SurfaceEvent::Context,
        0.85,
        69. / 540.,
    ));
    p.key("Enter");
    assert!(p.text_input());
    p.dispatch(Action::Pointer(0.05, 0.02));
    assert!(p.text_input());
    let name = "视频".repeat(36);
    p.dispatch(Action::Text(name.clone()));
    p.frame().unwrap();
    p.dispatch(Action::Pointer(0.63, 331. / 540.));
    assert_eq!(Library::load(dir.path()).list().name, name);
}

#[test]
fn sidebar_header_opens_name_and_management_dialogs() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("sidebar_header", dir.path().into(), vec![]);
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    let sidebar = |p: &mut Player| {
        let frame = p.frame().unwrap();
        let start = (71 * 1000 + 740) * 4;
        frame.rgba[start..start + 252 * 4].to_vec()
    };
    let before = sidebar(&mut p);
    p.dispatch(Action::Pointer(0.894, 29. / 540.));
    assert!(p.text_input());
    assert_eq!(before, sidebar(&mut p), "新建时保留列表背景");
    p.dispatch(Action::Text("新建".into()));
    p.dispatch(Action::Key("Enter".into()));
    assert!(p.rows().iter().any(|r| r.label == "新建"));
    p.dispatch(Action::Pointer(0.971, 29. / 540.));
    assert_eq!(p.menu.panel, Panel::Organize);
}

#[test]
fn cancelling_a_header_action_returns_to_the_browsed_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("sidebar_cancel", dir.path().into(), vec![]);
    p.lib.list_mut().files = (0..36)
        .map(|i| dir.path().join(format!("{i}.webm")))
        .collect();
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Key("End".into()));
    let first = p.menu.first_row();
    assert!(p.menu.scroll > 0);
    for x in [0.894, 0.971] {
        p.dispatch(Action::Pointer(x, 29. / 540.));
        assert!(p.menu.nested());
        p.dispatch(Action::Key("Escape".into()));
        assert_eq!(p.menu.first_row(), first);
        assert_eq!(p.menu.focused_file(), Some((0, 35)));
    }
}

#[test]
fn hovering_disabled_chapters_does_not_activate_previous_item() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("menu_disabled", dir.path().into(), vec![]);
    p.resize(1000, 510);
    p.dispatch(Action::Surface(
        player_ui::SurfaceEvent::Context,
        0.712,
        0.12,
    ));
    p.dispatch(Action::Surface(
        player_ui::SurfaceEvent::Move,
        0.90,
        141. / 510.,
    ));
    p.dispatch(Action::Key("Enter".into()));
    assert_eq!(p.menu.panel, Panel::Main);
}

#[test]
fn playback_menu_hover_keeps_the_parent_visible_and_selects_the_child() {
    use player_ui::SurfaceEvent::Move;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("menu_hover", dir.path().into(), vec![]);
    p.resize(1000, 510);
    p.dispatch(Action::Surface(
        player_ui::SurfaceEvent::Context,
        0.712,
        0.12,
    ));
    p.dispatch(Action::Surface(Move, 0.90, 109. / 510.));
    p.poll_submenu(Instant::now() + Duration::from_secs(1));
    let frame = p.frame().unwrap();
    for x in [524, 715] {
        let i = (130 * 1000 + x) * 4;
        assert_eq!(&frame.rgba[i..i + 3], &[25, 28, 33]);
    }
    p.dispatch(Action::Surface(Move, 0.6, 173. / 510.));
    p.dispatch(Action::Pointer(0.6, 173. / 510.));
    assert_eq!(p.lib.order, Order::All);
    assert!(!p.state().menu_open);
}

#[test]
fn submenu_switching_respects_pointer_leave_and_keyboard_navigation() {
    use player_ui::SurfaceEvent::{Leave, Move};
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("menu_switch", dir.path().into(), vec![]);
    let settle = |p: &mut Player| p.poll_submenu(Instant::now() + Duration::from_secs(1));
    p.resize(1000, 510);
    p.dispatch(Action::Surface(
        player_ui::SurfaceEvent::Context,
        0.712,
        0.12,
    ));
    p.dispatch(Action::Surface(Move, 0.90, 109. / 510.));
    p.dispatch(Action::Surface(Leave, 0., 0.));
    settle(&mut p);
    assert_eq!(p.menu.panel, Panel::Main);
    p.dispatch(Action::Surface(Move, 0.90, 141. / 510.));
    settle(&mut p);
    assert_eq!(p.menu.panel, Panel::Main);
    p.dispatch(Action::Surface(Move, 0.90, 109. / 510.));
    settle(&mut p);
    assert_eq!(p.menu.panel, Panel::Order);
    p.dispatch(Action::Surface(Move, 0.90, 410. / 510.));
    settle(&mut p);
    assert_eq!(p.menu.panel, Panel::Theme);
    p.dispatch(Action::Key("Left".into()));
    assert_eq!(p.state().accessible_text, "界面风格");
    p.dispatch(Action::Key("Right".into()));
    p.dispatch(Action::Pointer(0.90, 346. / 510.));
    assert!(p.lib.hardware);
    assert!(!p.state().menu_open);
}

#[test]
fn narrow_playback_menu_opens_only_on_explicit_selection() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("menu_narrow", dir.path().into(), vec![]);
    p.resize(450, 510);
    p.dispatch(Action::Surface(
        player_ui::SurfaceEvent::Context,
        0.712,
        0.12,
    ));
    p.dispatch(Action::Surface(
        player_ui::SurfaceEvent::Move,
        0.90,
        109. / 510.,
    ));
    p.poll_submenu(Instant::now() + Duration::from_secs(1));
    assert_eq!(p.menu.panel, Panel::Main);
    p.dispatch(Action::Pointer(0.90, 109. / 510.));
    assert_eq!(p.menu.panel, Panel::Order);
    p.dispatch(Action::Key("Escape".into()));
    assert_eq!(p.state().accessible_text, "播放顺序");
    p.dispatch(Action::Key("Escape".into()));
    assert!(!p.state().menu_open);
}

#[test]
fn playback_menu_explains_hardware_decode_and_can_preselect_media_info() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("menu_hint", dir.path().into(), vec![]);
    p.resize(1000, 510);
    p.dispatch(Action::Surface(
        player_ui::SurfaceEvent::Context,
        0.712,
        0.12,
    ));
    p.dispatch(Action::Surface(
        player_ui::SurfaceEvent::Move,
        0.90,
        346. / 510.,
    ));
    let frame = p.frame().unwrap();
    let hint = frame
        .rgba
        .as_chunks::<4000>()
        .0
        .iter()
        .skip(331)
        .take(30)
        .flat_map(|line| line[510 * 4..702 * 4].as_chunks::<4>().0.iter());
    assert!(hint.filter(|pixel| pixel[0] > 100).count() > 100);
    p.dispatch(Action::Pointer(0.90, 282. / 510.));
    assert!(!p.state().menu_open);
    p.dispatch(Action::Surface(
        player_ui::SurfaceEvent::Context,
        0.712,
        0.12,
    ));
    assert!(
        p.rows()
            .iter()
            .any(|r| r.label.starts_with("媒体信息") && r.selected)
    );
}

#[test]
fn help_can_scroll_and_close_without_triggering_playback_shortcuts() {
    use player_ui::SurfaceEvent::*;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("help", dir.path().into(), vec![]);
    p.resize(1000, 510);
    p.dispatch(Action::Menu);
    for key in ["End", "Enter"] {
        p.dispatch(Action::Key(key.into()));
    }
    assert!(p.state().help_open);
    let frame = p.frame().unwrap();
    p.dispatch(Action::Key("T".into()));
    assert!(!p.state.on_top);
    p.dispatch(Action::Surface(Down, 0.81, 0.27));
    p.dispatch(Action::Surface(Move, 0.81, 0.91));
    p.dispatch(Action::Surface(Up, 0.81, 0.91));
    assert!(p.frame().unwrap().rgba != frame.rgba);
    p.dispatch(Action::Key("PageUp".into()));
    p.dispatch(Action::Key("PageUp".into()));
    p.dispatch(Action::Surface(Leave, 0., 0.));
    assert!(p.frame().unwrap().rgba == frame.rgba);
    p.dispatch(Action::Scroll(-1.));
    assert!(p.frame().unwrap().rgba != frame.rgba);
    p.dispatch(Action::Scroll(1.));
    assert!(p.frame().unwrap().rgba == frame.rgba);
    p.dispatch(Action::Pointer(0.798, 38. / 510.));
    assert!(!p.state.menu_open);
}

#[test]
fn tree_blank_click_clears_selection_without_closing_the_panel() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("blank_click", dir.path().into(), vec![]);
    let file = dir.path().join("文件.webm");
    p.lib.list_mut().files.push(file.clone());
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Pointer(0.85, 103. / 540.));
    p.dispatch(Action::Pointer(0.85, 0.6));
    for event in [
        player_ui::SurfaceEvent::Double,
        player_ui::SurfaceEvent::Context,
    ] {
        p.dispatch(Action::Surface(event, 0.85, 0.6));
    }
    p.dispatch(Action::Key("Delete".into()));
    assert!(p.state().playlist_open);
    assert_eq!(p.lib.list().files, [file]);
    assert!(!p.state().playing);
}

#[test]
fn tree_context_actions_are_scoped_to_the_right_clicked_source() {
    use player_ui::SurfaceEvent::Context;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("tree_context", dir.path().into(), vec![]);
    let shared = dir.path().join("重复.webm");
    let other = dir.path().join("另一项.webm");
    p.lib.list_mut().files = vec![shared.clone(), other.clone()];
    let mut second = library::List::new("另一组".into());
    second.files = vec![shared.clone(), other.clone()];
    p.lib.lists.push(second);
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Surface(Context, 0.85, 171. / 540.));
    assert_eq!(p.rows()[0].label, "重命名播放列表");
    p.dispatch(Action::Key("Escape".into()));
    p.dispatch(Action::Pointer(0.85, 103. / 540.));
    p.dispatch(Action::Key("Ctrl+A".into()));
    assert_eq!(p.menu.marked.len(), 4);
    p.dispatch(Action::Surface(Context, 0.85, 205. / 540.));
    assert_eq!(p.rows()[0].label, "从播放列表移除");
    p.dispatch(Action::Pointer(0.85, 60. / 540.));
    let saved = Library::load(dir.path());
    assert_eq!(saved.lists[0].files, [shared, other.clone()]);
    assert_eq!(saved.lists[1].files, [other]);
}

#[test]
fn scrolling_the_tree_preserves_selection_and_keeps_the_last_file_reachable() {
    use player_ui::SurfaceEvent::*;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("list_scroll", dir.path().into(), vec![]);
    let files: Vec<_> = (1..=40)
        .map(|i| dir.path().join(format!("{i}.webm")))
        .collect();
    p.lib.list_mut().files = files.clone();
    p.resize(1000, 510);
    p.dispatch(Action::Playlist);
    let pointer = |event, x, y| Action::Surface(event, x, y / 510.);
    p.dispatch(Action::Pointer(0.85, 103. / 510.));
    p.dispatch(Action::Scroll(-1.));
    p.dispatch(pointer(Move, 0.85, 69.));
    assert_eq!(p.state().accessible_text, files[2].to_string_lossy());
    p.dispatch(pointer(Move, 0.982, 130.));
    p.dispatch(pointer(Down, 0.982, 130.));
    p.dispatch(Action::Pointer(0.982, 130. / 510.));
    p.dispatch(pointer(Move, 0.982, 500.));
    p.dispatch(pointer(Up, 0.982, 500.));
    assert!(p.state().playlist_open);
    p.dispatch(pointer(Move, 0.85, 477.));
    assert_eq!(p.state().accessible_text, files[39].to_string_lossy());
    p.dispatch(Action::Key("Delete".into()));
    assert_eq!(Library::load(dir.path()).list().files, &files[1..]);
}

#[test]
fn playlist_scrollbar_follows_pointer_and_keyboard_reveals_focused_row() {
    use player_ui::SurfaceEvent::*;
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("list_scrollbar", dir.path().into(), vec![]);
    p.lib.list_mut().files = (1..=40)
        .map(|i| dir.path().join(format!("{i}.webm")))
        .collect();
    p.resize(1000, 510);
    p.dispatch(Action::Playlist);
    let pixel = |p: &mut Player, y: usize| p.frame().unwrap().rgba[(y * 1000 + 982) * 4];
    let bg = pixel(&mut p, 130);
    p.dispatch(Action::Surface(Move, 0.85, 0.2));
    assert!(pixel(&mut p, 130) > bg);
    p.dispatch(Action::Key("End".into()));
    assert!(pixel(&mut p, 450) > bg);
    p.dispatch(Action::Surface(Move, 0.85, 477. / 510.));
    assert!(p.state().accessible_text.ends_with("/40.webm"));
    p.dispatch(Action::Key("PageUp".into()));
    assert!(p.state().accessible_text.ends_with("/27.webm"));
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Surface(Move, 0.85, 69. / 510.));
    assert!(p.state().accessible_text.ends_with("/27.webm"));
    p.dispatch(Action::Key("Home".into()));
    assert!(pixel(&mut p, 130) > bg);
    p.dispatch(Action::Surface(Leave, 0., 0.));
    assert!(pixel(&mut p, 130) > bg);
}

#[test]
fn closing_help_keeps_the_video_viewport_and_fullscreen_state() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("help_close", dir.path().into(), vec![]);
    p.resize(1000, 650);
    p.state.fullscreen = true;
    p.dispatch(Action::Help);
    assert!(view::Layout::new(&p).close_help(0.798, 67. / 650.));
    assert_eq!(view::Layout::new(&p).viewport_width(&p), 1000.);
    assert!(p.handle_close_request());
    assert!(!p.state.help_open && p.state.fullscreen);
    assert!(p.handle_close_request());
    assert!(!p.state.fullscreen);
    assert!(!p.handle_close_request());
}

#[test]
fn context_button_moves_with_the_visible_scrollbar_in_every_theme() {
    let dir = tempfile::tempdir().unwrap();
    for (theme, width) in [("dark", 10), ("light", 10), ("macos", 12), ("xp", 15)] {
        let mut p = Player::create("list_context", dir.path().into(), vec![]);
        p.lib.theme = theme.into();
        p.lib.list_mut().files = (1..=40)
            .map(|i| dir.path().join(format!("{i}.webm")))
            .collect();
        p.resize(1000, 510);
        p.dispatch(Action::Playlist);
        p.frame().unwrap();
        let x = f64::from(962 - width) / 1000.;
        let y = 103. / 510.;
        p.dispatch(Action::Surface(player_ui::SurfaceEvent::Move, x, y));
        p.dispatch(Action::Pointer(x, y));
        assert_eq!(p.rows()[0].label, "播放", "{theme}");
    }
}

#[test]
fn stationary_pointer_does_not_steal_menu_keyboard_focus() {
    use player_ui::SurfaceEvent::{Context, Move};
    let dir = tempfile::tempdir().unwrap();
    for moved in [false, true] {
        let mut p = Player::create("popup_keys", dir.path().into(), vec![]);
        p.resize(1000, 620);
        p.dispatch(Action::Surface(Context, 0.2, 0.05));
        p.dispatch(Action::Surface(Move, 0.24, 0.09));
        p.dispatch(Action::Key("End".into()));
        p.dispatch(Action::Surface(Move, if moved { 0.26 } else { 0.24 }, 0.09));
        p.dispatch(Action::Key("Enter".into()));
        assert_eq!(p.state().help_open, !moved);
    }
}
