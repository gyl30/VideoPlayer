use super::*;
use gst::prelude::*;
fn wait_for(p: &mut Player, check: impl Fn(&Player) -> bool) {
    let start = Instant::now();
    loop {
        p.tick();
        if check(p) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(6),
            "未达到播放状态 {:?} {:?}",
            p.state(),
            p.hint
        );
        std::thread::sleep(Duration::from_millis(15))
    }
}
fn fixture(path: &std::path::Path, description: &str) {
    gst::init().unwrap();
    let encoder = gst::parse::launch(description)
        .unwrap()
        .downcast::<gst::Pipeline>()
        .unwrap();
    encoder
        .by_name("file")
        .unwrap()
        .set_property("location", path.to_str().unwrap());
    if let Some(mux) = encoder.by_name("chapters") {
        let mut toc = gst::Toc::new(gst::TocScope::Global);
        for (i, title) in ["开场", "下半场"].iter().enumerate() {
            let mut entry = gst::TocEntry::new(gst::TocEntryType::Chapter, &format!("chapter{i}"));
            let start = i as i64 * 4_000_000_000;
            let mut tags = gst::TagList::new();
            tags.get_mut()
                .unwrap()
                .add::<gst::tags::Title>(title, gst::TagMergeMode::Replace);
            let chapter = entry.get_mut().unwrap();
            chapter.set_start_stop_times(start, start + 4_000_000_000);
            chapter.set_tags(tags);
            toc.get_mut().unwrap().append_entry(entry);
        }
        mux.dynamic_cast::<gst::TocSetter>()
            .unwrap()
            .set_toc(Some(&toc));
    }
    if let Some(gate) = encoder.by_name("vfr") {
        // 每四帧保留头两帧，10 fps 输入产生交替的 100 和 300 毫秒间隔。
        gate.static_pad("src")
            .unwrap()
            .add_probe(gst::PadProbeType::BUFFER, |_, info| {
                let ms = info.buffer().unwrap().pts().unwrap().mseconds();
                if ms / 100 % 4 < 2 {
                    gst::PadProbeReturn::Ok
                } else {
                    gst::PadProbeReturn::Drop
                }
            });
    }
    encoder.set_state(gst::State::Playing).unwrap();
    let result = encoder
        .bus()
        .unwrap()
        .timed_pop_filtered(
            gst::ClockTime::from_seconds(15),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        )
        .unwrap();
    encoder.set_state(gst::State::Null).unwrap();
    assert_eq!(result.type_(), gst::MessageType::Eos, "{result:?}")
}
#[test]
fn playback_seeks_switches_and_stops() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("有 空格.webm");
    let b = tmp.path().join("second.webm");
    fixture(&a, RED);
    std::fs::copy(&a, &b).unwrap();
    let mut p = Player::create("test", tmp.path().to_owned(), vec![a.clone(), b]);
    p.resize(160, 90);
    wait_for(&mut p, |p| {
        p.state().progress > 0.01 && p.session.as_ref().unwrap().picture.is_some()
    });
    let f = p.frame().unwrap();
    assert_eq!((f.width, f.height), (160, 90));
    assert!(
        f.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .all(|rgb| rgb[0] > 210 && rgb[1] < 40 && rgb[2] < 40)
    );
    p.resize(160, 160);
    let boxed = p.frame().unwrap();
    let pixel = |row: usize| boxed.rgba[4 * (160 * row + 80)];
    assert!((135..=155).contains(&pixel(0)) && pixel(80) > 210);
    p.resize(160, 90);
    p.dispatch(Action::Fullscreen);
    assert!(p.state().fullscreen);
    p.dispatch(Action::Key("Escape".into()));
    assert!(!p.state().fullscreen);
    p.dispatch(Action::Key("Space".into()));
    assert!(p.state().paused);
    p.dispatch(Action::Seek(0.5));
    wait_for(&mut p, |p| (p.state().progress - 0.5).abs() < 0.02);
    p.dispatch(Action::Key("Ctrl+I".into()));
    assert_ne!(p.frame().unwrap().rgba, f.rgba);
    p.dispatch(Action::Key("ctrl+i".into()));
    p.dispatch(Action::Key("Ctrl+L".into()));
    p.dispatch(Action::Seek(0.98));
    p.dispatch(Action::Toggle);
    wait_for(&mut p, |p| {
        p.state.title == "second.webm" && p.state.progress > 0.
    });
    p.dispatch(Action::Previous);
    wait_for(&mut p, |p| {
        p.state.title == "有 空格.webm" && p.state.progress > 0.
    });
    p.dispatch(Action::Stop);
    assert!(!p.state().playing);
    assert_eq!(Library::load(tmp.path()).history.first(), Some(&a));
}
#[test]
fn controls_and_lists_persist() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = Player::create("test_lists", tmp.path().to_owned(), vec![]);
    p.dispatch(Action::Volume(160));
    assert_eq!(p.state().volume, 150);
    p.dispatch(Action::Mute);
    assert_eq!(p.state().volume, 0);
    p.dispatch(Action::Mute);
    assert_eq!(p.state().volume, 150);
    p.dispatch(Action::Playlist);
    for _ in 0..2 {
        p.dispatch(Action::Pointer(0.8, 0.11))
    }
    assert!(p.text_input());
    p.dispatch(Action::Text("电影".into()));
    p.dispatch(Action::Key("Enter".into()));
    assert!(!p.text_input());
    p.dispatch(Action::Fullscreen);
    assert!(!p.state().fullscreen);
    p.dispatch(Action::Key("Escape".into()));
    p.dispatch(Action::Key("Escape".into()));
    assert!(!p.state().fullscreen);
    drop(p);
    let restored = Library::load(tmp.path());
    assert_eq!(restored.list().name, "电影");
    assert_eq!(restored.volume, 150)
}

const RED: &str = "videotestsrc num-buffers=120 pattern=red ! video/x-raw,width=160,height=90,framerate=15/1 ! vp8enc deadline=1 ! webmmux ! filesink name=file";

#[test]
fn resumes_the_selected_file_and_preserves_pause_on_step() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("resume.webm");
    fixture(&a, &RED.replace("buffers=120", "buffers=900"));
    let open = || Player::create("test_resume", tmp.path().to_owned(), vec![a.clone()]);
    let mut p = open();
    wait_for(&mut p, |p| p.has_video() && p.times().1 > 59.);
    p.dispatch(Action::Seek(0.35));
    wait_for(&mut p, |p| (20.9..21.5).contains(&p.times().0));
    p.dispatch(Action::Toggle);
    assert!(p.state().paused);
    drop(p);
    let mut p = open();
    wait_for(&mut p, |p| {
        p.has_video() && (20.0..22.).contains(&p.times().0)
    });
    p.dispatch(Action::Toggle);
    p.dispatch(Action::Seek(0.25));
    wait_for(&mut p, |p| (p.times().0 - 15.).abs() < 0.02);
    p.dispatch(Action::Key(".".into()));
    wait_for(&mut p, |p| (15.04..15.14).contains(&p.times().0));
    assert!(p.state().paused);
    p.dispatch(Action::Key(",".into()));
    wait_for(&mut p, |p| (p.times().0 - 15.).abs() < 0.04);
    p.dispatch(Action::Hover(0.1));
    p.dispatch(Action::Hover(0.5));
    wait_for(&mut p, |p| {
        p.preview.image.as_ref().is_some_and(|(t, _)| *t == 30)
    });
    p.dispatch(Action::Leave);
    assert!(p.preview.image.is_none());
}
#[test]
fn audio_has_no_fullscreen_and_can_change_tracks() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("audio.mkv");
    fixture(
        &a,
        "matroskamux name=m ! filesink name=file audiotestsrc num-buffers=300 wave=silence ! opusenc ! queue ! m. audiotestsrc num-buffers=300 wave=silence ! opusenc ! queue ! m.",
    );
    let mut p = Player::create("test_audio", tmp.path().to_owned(), vec![a]);
    wait_for(&mut p, |p| p.state.progress > 0.);
    p.dispatch(Action::Fullscreen);
    assert!(!p.state.fullscreen);
    let s = p.session.as_ref().unwrap();
    assert_eq!(s.tracks("audio").len(), 2);
    s.select("audio", 1);
    wait_for(&mut p, |p| {
        p.session.as_ref().unwrap().selected("audio") == 1
    });
    p.dispatch(Action::Key("Ctrl+]".into()));
    assert_eq!(p.opts.audio_delay, 100);
    p.dispatch(Action::Faster);
    assert_eq!(p.state().rate, "1.25×")
}
#[test]
fn external_subtitles_are_composited() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("subtitle.webm");
    fixture(&a, RED);
    std::fs::write(
        a.with_extension("zh.srt"),
        "1\n00:00:00,000 --> 00:00:07,500\nTEST\n\n",
    )
    .unwrap();
    let mut p = Player::create("test_sub", tmp.path().to_owned(), vec![a]);
    wait_for(&mut p, |p| p.state.progress > 0.02 && p.has_video());
    let pic = p.session.as_ref().unwrap().picture.as_ref().unwrap();
    assert!(
        pic.bgra
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[0] > 100 && px[1] > 100)
    );
    p.dispatch(Action::Key("Ctrl+T".into()));
    wait_for(&mut p, |p| {
        p.session
            .as_ref()
            .unwrap()
            .picture
            .as_ref()
            .is_some_and(|pic| pic.bgra.as_chunks::<4>().0.iter().all(|px| px[1] < 40))
    });
}

#[test]
fn batch_removal_keeps_playing_and_never_deletes_media() {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["a", "b", "c"].map(|name| dir.path().join(format!("{name}.webm")));
    fixture(&paths[0], RED);
    for path in &paths[1..] {
        std::fs::copy(&paths[0], path).unwrap();
    }
    let mut p = Player::create("test_batch", dir.path().to_owned(), paths.to_vec());
    p.dispatch(Action::Next);
    wait_for(&mut p, |p| p.has_video() && p.state.title == "b.webm");
    p.dispatch(Action::Toggle);
    p.dispatch(Action::Playlist);
    let row = |i: u32| Action::Pointer(0.8, (60. + 32. * f64::from(i)) / 540.);
    p.dispatch(row(1));
    assert_eq!(p.menu.panel, Panel::Batch);
    p.dispatch(row(3));
    p.dispatch(row(5));
    p.dispatch(row(0));
    assert_eq!(p.lib.list().files, paths[1..2]);
    assert_eq!(p.lib.list().selected, 0);
    assert!(p.has_video() && p.state.paused);
    p.dispatch(row(1));
    p.dispatch(row(1));
    p.dispatch(row(0));
    assert!(p.session.is_none() && p.lib.list().files.is_empty());
    assert!(paths.iter().all(|p| p.exists()));
}

#[test]
fn steps_across_variable_frame_intervals() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vfr.webm");
    fixture(
        &path,
        &RED.replace("15/1", "10/1 ! identity name=vfr")
            .replace("pattern=red", "pattern=blink"),
    );
    let mut p = Player::create("test_vfr", dir.path().to_owned(), vec![path]);
    wait_for(&mut p, |p| p.has_video() && p.times().1 > 9.);
    p.dispatch(Action::Toggle);
    p.seek(4.8);
    let at = |p: &Player, t: f64| (p.times().0 - t).abs() < 0.01;
    wait_for(&mut p, |p| at(p, 4.8));
    let bright = |p: &Player| p.session.as_ref().unwrap().picture.as_ref().unwrap().bgra[0] > 128;
    let mut expected = bright(&p);
    for (key, time) in [
        (".", 4.9),
        (".", 5.2),
        (",", 4.9),
        (",", 4.8),
        (",", 4.5),
        (".", 4.8),
    ] {
        p.dispatch(Action::Key(key.into()));
        expected = !expected;
        wait_for(&mut p, |p| at(p, time) && bright(p) == expected);
        assert!(p.state.paused);
    }
}

#[test]
fn chapters_and_ab_loop_follow_playback() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("chapters.mkv");
    fixture(&path, &RED.replace("webmmux", "matroskamux name=chapters"));
    let mut p = Player::create("test_chapters", dir.path().to_owned(), vec![path]);
    wait_for(&mut p, |p| {
        p.has_video() && p.session.as_ref().unwrap().chapters.len() == 2
    });
    p.dispatch(Action::Toggle);
    p.dispatch(Action::Key("PageDown".into()));
    wait_for(&mut p, |p| (p.times().0 - 4.).abs() < 0.02);
    assert_eq!(p.hint.as_ref().unwrap().0, "下半场");
    p.seek(7.5);
    p.dispatch(Action::Key("PageUp".into()));
    assert_eq!(p.times().0, 4.);
    p.dispatch(Action::Key("PageUp".into()));
    assert_eq!(p.times().0, 0.);
    p.seek(2.);
    p.mark();
    p.seek(2.1);
    p.mark();
    assert!(matches!(p.ab, Loop::Start(_)));
    p.seek(3.);
    p.mark();
    p.tick();
    assert!(p.times().0 > 2.9);
    p.dispatch(Action::Toggle);
    wait_for(&mut p, |p| (2.0..2.5).contains(&p.times().0));
    p.mark();
    assert!(matches!(p.ab, Loop::Off));
    p.seek(2.95);
    wait_for(&mut p, |p| p.times().0 > 3.05);
}

#[test]
fn history_confirmation_preserves_all_resume_positions() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("history_check", dir.path().into(), vec![]);
    let file = dir.path().join("● test.webm");
    std::fs::write(&file, []).unwrap();
    p.lib.history.push(file.clone());
    p.lib.list_mut().positions.insert(file.clone(), 18);
    let mut other = library::List::new("其他".into());
    other.positions.insert(dir.path().join("other.mkv"), 35);
    p.lib.lists.push(other);
    p.key("Ctrl+H");
    assert!(!p.rows()[0].selected);
    for key in ["End", "Enter", "Enter"] {
        p.key(key);
    }
    assert_eq!(p.menu.panel, Panel::History);
    assert_eq!(p.lib.history.len(), 1);
    for key in ["Enter", "Down", "Enter"] {
        p.key(key);
    }
    let lib = Library::load(dir.path());
    assert!(lib.history.is_empty());
    assert_eq!(lib.lists[0].positions[&file], 18);
    assert_eq!(lib.lists[1].positions.values().next(), Some(&35));
    assert_eq!(p.menu.panel, Panel::Cleared);
    p.key("Down");
    p.key("Enter");
    assert_eq!(Library::load(dir.path()).history, vec![file]);
    for key in ["End", "Enter", "Down", "Enter", "Escape"] {
        p.key(key);
    }
    assert!(p.menu.cleared_history.is_empty());
    assert!(Library::load(dir.path()).history.is_empty());
}

#[test]
fn menu_has_read_only_help_and_restores_parent_focus() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("menu_check", dir.path().into(), vec![]);
    p.key("F10");
    p.key("Down");
    p.key("Right");
    assert_eq!(p.menu.panel, Panel::History);
    p.key("Escape");
    assert_eq!((p.menu.panel, p.menu.focus), (Panel::Main, Some(1)));
    p.key("Escape");
    p.key("?");
    assert!(p.rows().iter().all(|r| !r.enabled));
    p.click(0.85, 0.12);
    p.key("Enter");
    p.key("Space");
    assert_eq!(p.menu.panel, Panel::Help);
    assert!(p.dialog.is_none());
    p.key("PageDown");
    assert!(p.menu.scroll > 0);
    p.key("Escape");
    p.dispatch(Action::OpenMenu);
    assert_eq!(p.menu.panel, Panel::OpenMedia);
    assert_eq!(p.rows().len(), 2);
}

#[test]
fn resize_and_wheel_keep_keyboard_focus_visible() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("menu_resize", dir.path().into(), vec![]);
    p.key("F10");
    p.key("End");
    p.resize(500, 258);
    let cap = view::Layout::new(&p).capacity;
    assert!(p.menu.scroll > 0);
    assert!((p.menu.scroll..p.menu.scroll + cap).contains(&p.menu.focus.unwrap()));
    p.dispatch(Action::Scroll(1.));
    assert!((p.menu.scroll..p.menu.scroll + cap).contains(&p.menu.focus.unwrap()));
    p.key("Escape");
    p.key("Tab");
    assert_eq!(p.state.focus, Some(crate::Control::Speed));
    p.key("Enter");
    assert_eq!(p.menu.panel, Panel::Speed);
}

#[test]
fn navigation_buttons_match_manual_actions() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = Player::create("navigation", tmp.path().into(), vec![]);
    for n in 0..=12 {
        for order in Order::ALL {
            p.lib.order = order;
            let list = p.lib.list_mut();
            *list = library::List::default();
            list.files = (0..n).map(|i| PathBuf::from(i.to_string())).collect();
            for _ in 0..=n {
                p.sync();
                let list = p.lib.list_mut();
                let previous = list.adjacent(order, false, false);
                let next = list.adjacent(order, true, false);
                assert_eq!(
                    (p.state.can_previous, p.state.can_next),
                    (previous.is_some(), next.is_some()),
                    "{order:?} n={n} selected={}",
                    list.selected
                );
                if let Some(i) = next {
                    assert!(i < n && i != list.selected);
                    list.selected = i;
                }
            }
        }
    }
}

#[test]
fn shuffle_history_follows_manual_playback_and_resets_on_mode_change() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, c, d] = ["a", "b", "c", "d"].map(|name| dir.path().join(format!("{name}.webm")));
    fixture(&a, RED);
    for other in [&b, &c, &d] {
        std::fs::copy(&a, other).unwrap();
    }
    let mut p = Player::create("shuffle_walk", dir.path().into(), vec![a, b, c]);
    p.lib.set_order(Order::Shuffle);
    p.dispatch(Action::Next);
    let heard = p.state().title.clone();
    assert!(matches!(heard.as_str(), "b.webm" | "c.webm"));
    p.dispatch(Action::Files(vec![d]));
    assert_eq!(p.state().title, "d.webm");
    p.dispatch(Action::Previous);
    assert_eq!(p.state().title, heard);

    // 退出随机播放后点选最后一项，再切回随机播放时从当前文件开始新一轮。
    p.dispatch(Action::CycleOrder);
    for key in ["Ctrl+P", "End", "Enter", "Escape"] {
        p.dispatch(Action::Key(key.into()));
    }
    assert_eq!(p.state().title, "d.webm");
    for _ in 1..Order::ALL.len() {
        p.dispatch(Action::CycleOrder);
    }
    assert_eq!(p.lib.order, Order::Shuffle);
    assert!(!p.state().can_previous);
}

#[test]
fn shuffle_does_not_count_a_restored_selection_as_played() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.webm");
    let b = dir.path().join("b.webm");
    fixture(&a, RED);
    std::fs::copy(&a, &b).unwrap();
    let mut lib = Library::default();
    lib.set_order(Order::Shuffle);
    lib.list_mut().files = vec![a, b.clone()];
    lib.save(dir.path()).unwrap();

    let mut p = Player::create("shuffle_restore", dir.path().into(), vec![b]);
    assert_eq!(p.state().title, "b.webm");
    assert!(!p.state().can_previous);
    p.dispatch(Action::Previous);
    assert_eq!(p.state().title, "b.webm");
}
