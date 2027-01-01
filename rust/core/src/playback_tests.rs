use super::*;

#[track_caller]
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
const RED: &str = "color=red:s=160x90:r=15:d=8";
pub(crate) fn fixture(path: &std::path::Path, source: &str) {
    let mut command = std::process::Command::new("ffmpeg");
    command.args([
        "-v",
        "error",
        "-y",
        "-filter_threads",
        "1",
        "-f",
        "lavfi",
        "-i",
    ]);
    let blink = |rate: u32, duration: u32| {
        format!(
            "color=black:s=160x90:r={rate}:d={duration},drawbox=c=white:t=fill:enable='mod(n,2)'"
        )
    };
    let meta = path.with_extension("ffmetadata");
    match source {
        "audio" => {
            command.args([
                "anullsrc=r=48000:cl=mono:d=8",
                "-map",
                "0:a",
                "-map",
                "0:a",
                "-metadata:s:a:0",
                "language=chi",
                "-metadata:s:a:1",
                "language=eng",
                "-c:a",
                "libopus",
            ]);
        }
        "blink10" | "blink60" => {
            let rate = if source == "blink10" { 10 } else { 60 };
            command.arg(blink(rate, 2)).args([
                "-c:v",
                "libx264",
                "-threads",
                "1",
                "-preset",
                "ultrafast",
                "-x264-params",
                "scenecut=0:bframes=3:b-adapt=0",
                "-g",
                if rate == 10 { "10" } else { "120" },
            ]);
        }
        _ => {
            match source {
                "preview" => {
                    command.arg(blink(15, 8));
                }
                "tracks" => {
                    let captions = path.with_file_name("source.srt");
                    std::fs::write(&captions, "1\n00:00:00,000 --> 00:00:07,000\nCAPTION\n")
                        .unwrap();
                    command
                        .arg(RED)
                        .args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=8"])
                        .arg("-i")
                        .arg(captions)
                        .args(["-map", "0:v", "-map", "1:a", "-map", "1:a", "-map", "2:s"])
                        .args(["-c:a:0", "pcm_s16le", "-c:a:1", "flac", "-c:s", "ass"]);
                }
                "variable" => {
                    command.arg(format!("{},select='lt(mod(n,4),2)'", blink(10, 12)));
                }
                "av" | "repeat" => {
                    command
                        .arg(if source == "av" {
                            blink(10, 12)
                        } else {
                            RED.into()
                        })
                        .args([
                            "-f",
                            "lavfi",
                            "-i",
                            "anullsrc=r=48000:cl=mono:d=12",
                            "-shortest",
                            "-c:a",
                            if source == "av" {
                                "pcm_s16le"
                            } else {
                                "libopus"
                            },
                        ]);
                }
                "chapters" | "long_chapters" => {
                    std::fs::write(&meta,";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1\nSTART=0\nEND=4\ntitle= 开场   介绍 \n[CHAPTER]\nTIMEBASE=1/1\nSTART=4\nEND=8\n[CHAPTER]\nTIMEBASE=1/1\nSTART=8\nEND=12\ntitle=超出时长\n").unwrap();
                    command
                        .arg(if source == "chapters" {
                            RED
                        } else {
                            "color=red:s=160x90:r=15:d=40"
                        })
                        .args(["-f", "ffmetadata", "-i"])
                        .arg(&meta)
                        .args(["-map_chapters", "1"]);
                }
                _ => {
                    command.arg(source);
                }
            }
            command.args([
                "-c:v",
                "libvpx",
                "-threads",
                "1",
                "-deadline",
                "realtime",
                "-g",
                "15",
            ]);
        }
    }
    if path.extension().is_none_or(|ext| ext != "mp4") {
        command.args(["-f", "matroska"]);
    }
    assert!(command.arg(path).status().unwrap().success());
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
    let start = p.times().0;
    for fraction in [0.05, 0.84, 0.4, 0.75] {
        p.dispatch(Action::Scrub(fraction));
        assert!((p.state.progress - fraction).abs() < 0.001);
        assert_eq!(p.times().0, start);
        assert_eq!(p.preview.fraction, Some(fraction));
    }
    p.dispatch(Action::CancelSeek);
    assert!(p.preview.fraction.is_none());
    assert_eq!(p.times().0, start);
    p.dispatch(Action::Scrub(0.5));
    p.dispatch(Action::CommitSeek);
    assert!(p.preview.fraction.is_none());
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
    assert_eq!(Library::load(tmp.path()).history.paths.first(), Some(&a));
}
#[test]
fn paused_h264_scrub_preserves_the_frame_before_a_keyframe() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("blink.mkv");
    fixture(&path, "blink10");
    let mut p = Player::create("test", tmp.path().to_owned(), vec![path]);
    wait_for(&mut p, |p| p.has_video() && p.times().1 > 0.);
    p.dispatch(Action::Toggle);
    for (target, white) in [(0.998, true), (1., false), (0.75, true)] {
        p.dispatch(Action::Scrub(target / p.times().1));
        p.dispatch(Action::CommitSeek);
        wait_for(&mut p, |p| {
            p.session.as_ref().unwrap().shown_start.is_some()
        });
        let session = p.session.as_ref().unwrap();
        let shown = session.shown_start.unwrap();
        assert_eq!((shown * 10.).floor(), (target * 10.).floor());
        let frame = session.picture.as_ref().unwrap();
        assert_eq!(frame.bgra[0] > 128, white);
        assert!(p.state().paused);
    }
}

#[test]
fn reverse_step_does_not_skip_a_frame_at_rounded_matroska_boundaries() {
    check_steps("step.mkv", false);
}

#[test]
fn forward_step_preserves_submicrosecond_boundaries() {
    check_steps("step.mp4", true);
}

fn check_steps(file: &str, forward: bool) {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join(file);
    fixture(&path, "blink60");
    let mut p = Player::create("step", tmp.path().to_owned(), vec![path]);
    wait_for(&mut p, |p| p.has_video() && p.times().1 > 1.9);
    p.dispatch(Action::Pause);
    p.seek(1.);
    for i in 0..=6 {
        let n = if forward { 60 + i } else { 60 - i };
        if i > 0 {
            p.dispatch(Action::Step(forward));
        }
        wait_for(&mut p, |p| {
            p.session
                .as_ref()
                .unwrap()
                .shown_start
                .is_some_and(|t| (t * 60.).round() == n as f64)
        });
        let picture = p.session.as_ref().unwrap().picture.as_ref().unwrap();
        assert_eq!(picture.bgra[0] > 128, n % 2 == 1, "第 {n} 帧颜色不符");
        assert!(p.state().paused);
    }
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
    p.resize(1000, 540);
    p.dispatch(Action::Pointer(0.971, 29. / 540.));
    assert_eq!(p.menu.panel, Panel::Organize);
    p.dispatch(Action::Pointer(0.5, 340. / 540.));
    assert_eq!(p.menu.panel, Panel::Manage);
    p.dispatch(Action::Pointer(0.8, 0.11));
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
    assert_eq!(restored.volume, 100)
}

#[test]
fn muted_volume_steps_from_silence_and_persists_while_idle() {
    let tmp = tempfile::tempdir().unwrap();
    let mut p = Player::create("volume", tmp.path().to_owned(), vec![]);
    p.dispatch(Action::Volume(0));
    assert!(p.state().muted);
    p.dispatch(Action::Mute);
    assert_eq!(p.state().volume, 80);
    p.dispatch(Action::Volume(125));
    assert_eq!(p.state().slider_volume(), 100);
    assert_eq!(p.state().volume_boost(), 0.5);
    p.dispatch(Action::Mute);
    p.dispatch(Action::VolumeStep(1.));
    assert_eq!(p.state().volume, 5);
    assert!(!p.state().muted);
    for step in [0., f64::NAN, f64::INFINITY] {
        p.dispatch(Action::VolumeStep(step));
        assert_eq!(p.state().volume, 5);
    }
    p.dispatch(Action::VolumeStep(-1.));
    wait_for(&mut p, |_| Library::load(tmp.path()).volume == 0);
    p.dispatch(Action::Mute);
    assert_eq!(p.state().volume, 125);
}

#[test]
fn first_picture_arrives_without_periodic_polling() {
    let tmp = tempfile::tempdir().unwrap();
    let video = tmp.path().join("first.webm");
    fixture(&video, RED);
    let (tx, rx) = mpsc::channel();
    let mut player = Player::with_options(
        "first",
        tmp.path().into(),
        vec![video],
        Options {
            wake: Some(std::sync::Arc::new(move || {
                let _ = tx.send(());
            })),
            ..Default::default()
        },
    );
    let deadline = Instant::now() + Duration::from_secs(6);
    while !player.state().video {
        rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .unwrap();
        player.tick();
    }
    assert!(player.state().can_seek);
    let frame = player.frame().unwrap();
    let center = (frame.height / 2 * frame.width + frame.width / 2) as usize * 4;
    assert!(frame.rgba[center] > 210 && frame.rgba[center + 2] < 40);
}

#[test]
fn resume_counts_time_before_the_next_refresh() {
    let tmp = tempfile::tempdir().unwrap();
    let video = tmp.path().join("resume.webm");
    fixture(&video, RED);
    let mut p = Player::create("resume", tmp.path().into(), vec![video]);
    wait_for(&mut p, |p| p.state().video);
    p.dispatch(Action::Pause);
    let at = p.times().0;
    p.dispatch(Action::Play);
    std::thread::sleep(Duration::from_millis(10));
    p.tick();
    assert!(p.times().0 >= at + 0.009);
}

#[test]
fn refresh_tracks_video_rate_and_paused_scrubbing() {
    let tmp = tempfile::tempdir().unwrap();
    let video = tmp.path().join("60fps.webm");
    fixture(&video, "color=red:s=160x90:r=60:d=2");
    let mut p = Player::create("cadence", tmp.path().to_owned(), vec![video]);
    wait_for(&mut p, |p| p.state().video && p.state().can_seek);
    let playing = p.refresh_interval();
    assert!(playing <= Duration::from_secs_f64(1. / 60.));
    p.dispatch(Action::Slower);
    assert!(p.refresh_interval() > playing);
    p.dispatch(Action::Pause);
    let paused = p.refresh_interval();
    assert!(paused > playing);
    p.dispatch(Action::Scrub(0.5));
    assert!(p.refresh_interval() < paused);
    p.dispatch(Action::CancelSeek);
    assert!(p.refresh_interval() > playing);
    p.dispatch(Action::Scrub(0.5));
    p.dispatch(Action::CommitSeek);
    assert!(p.refresh_interval() < paused);
    wait_for(&mut p, |p| {
        p.session
            .as_ref()
            .unwrap()
            .shown_start
            .is_some_and(|t| (t - 1.).abs() < 0.02)
    });
    assert!(p.state().paused);
    assert!(p.refresh_interval() > playing);
}

#[test]
fn paused_preview_preserves_the_current_video_and_redraws_overlays() {
    let tmp = tempfile::tempdir().unwrap();
    let video = tmp.path().join("paused.webm");
    fixture(&video, RED);
    let mut p = Player::create("paused", tmp.path().to_owned(), vec![video]);
    wait_for(&mut p, |p| p.session.as_ref().unwrap().picture.is_some());
    p.dispatch(Action::Pause);
    p.resize(640, 360);
    p.preview.fraction = Some(0.2);
    let first = crate::view::draw(&mut p).unwrap();
    p.preview.fraction = Some(0.8);
    let second = crate::view::draw(&mut p).unwrap();
    assert!(first.rgba != second.rgba);
    p.preview.fraction = Some(0.2);
    assert!(first.rgba == crate::view::draw(&mut p).unwrap().rgba);

    p.resize(640, 480);
    let bars = crate::view::draw(&mut p).unwrap();
    assert!((135..=155).contains(&bars.rgba[0]));
    p.fit = 5;
    assert!(crate::view::draw(&mut p).unwrap().rgba[0] > 210);
    p.session.as_mut().unwrap().picture = Some(std::sync::Arc::new(crate::engine::Picture {
        width: 1,
        height: 1,
        bgra: crate::engine::Pixels::Owned(vec![255, 0, 0, 255]),
    }));
    assert_eq!(
        &crate::view::draw(&mut p).unwrap().rgba[..4],
        &[0, 0, 255, 255]
    );
    p.dispatch(Action::Leave);
    assert!(p.preview.backdrop.is_none());
}

#[cfg(target_os = "linux")]
#[test]
fn stationary_hover_keeps_the_thumbnail_but_releases_the_preview_file() {
    let tmp = tempfile::tempdir().unwrap();
    let video = tmp.path().canonicalize().unwrap().join("hover.webm");
    fixture(&video, RED);
    let handles = || {
        std::fs::read_dir("/proc/self/fd")
            .unwrap()
            .flatten()
            .filter_map(|entry| entry.path().read_link().ok())
            .filter(|path| *path == video)
            .count()
    };
    let mut p = Player::create("hover", tmp.path().into(), vec![video.clone()]);
    wait_for(&mut p, |p| p.has_video() && p.times().1 >= 7.9);
    p.dispatch(Action::Pause);
    let baseline = handles();
    assert!(baseline > 0);
    p.dispatch(Action::Hover(0.25));
    wait_for(&mut p, |p| p.preview.image().is_some());
    wait_for(&mut p, |_| handles() == baseline);
    assert_eq!(p.preview.image().unwrap().0, 2);
    p.dispatch(Action::Hover(0.75));
    wait_for(&mut p, |p| p.preview.image().is_some_and(|(t, _)| *t == 6));
    assert!(p.state().paused);
}

#[test]
fn ffmpeg_preview_seeks_repeatedly_and_cancels_without_fallback() {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("测试 预览.webm");
    fixture(&file, "preview");
    let stop = Arc::new(AtomicBool::new(false));
    let mut reader = player_ffmpeg::ThumbnailReader::open(&file, (208, 117), stop.clone()).unwrap();
    assert!(reader.read(u64::MAX).is_err());
    let first = reader.read(0).unwrap();
    for second in [7, 2, 5, 1, 0, 6] {
        let image = reader.read(second).unwrap();
        assert_eq!((image.width, image.height), (208, 117));
        assert_eq!(
            image.bgra[0] > 128,
            (first.bgra[0] > 128) ^ (second % 2 != 0)
        );
    }
    stop.store(true, Ordering::Relaxed);
    assert!(reader.read(1).is_err());
    drop(reader);
    std::fs::write(&file, b"incomplete").unwrap();
    assert!(player_ffmpeg::ThumbnailReader::open(&file, (208, 117), Arc::default()).is_err());
}

#[test]
fn preview_follows_the_latest_hover_and_reuses_recent_frames() {
    let tmp = tempfile::tempdir().unwrap();
    let video = tmp.path().join("preview.webm");
    fixture(&video, &RED.replace("160x90", "640x360"));
    let other = tmp.path().join("other.webm");
    fixture(&other, "color=blue:s=360x640:r=15:d=8");
    let mut p = Player::create("preview", tmp.path().to_owned(), vec![video, other]);
    wait_for(&mut p, |p| p.has_video() && p.times().1 >= 7.9);
    p.dispatch(Action::Hover(0.25));
    wait_for(&mut p, |p| p.preview.image().is_some());

    p.dispatch(Action::Hover(0.75));
    assert!(p.preview.image().is_none(), "不应在新时间下显示上次的图");
    for i in 0..1000 {
        p.dispatch(Action::Hover(i as f64 / 1000.));
    }
    p.dispatch(Action::Hover(0.5));
    wait_for(&mut p, |p| p.preview.image().is_some_and(|(t, _)| *t == 4));

    p.dispatch(Action::Leave);
    assert!(p.preview.image().is_none());
    p.dispatch(Action::Hover(0.25));
    let (t, pic) = p.preview.image().expect("再次悬停应立即显示已解码的预览");
    assert_eq!(*t, 2);
    assert_eq!((pic.width, pic.height), (208, 117));
    assert!(pic.bgra[2] > 210 && pic.bgra[0] < 40);

    p.dispatch(Action::Next);
    wait_for(&mut p, |p| p.has_video() && p.times().1 >= 7.9);
    p.dispatch(Action::Hover(0.25));
    assert!(p.preview.image().is_none());
    wait_for(&mut p, |p| p.preview.image().is_some());
    let (_, pic) = p.preview.image().unwrap();
    assert_eq!((pic.width, pic.height), (66, 117));
    assert!(pic.bgra[0] > 210 && pic.bgra[2] < 40);
    let main = p.session.as_ref().unwrap().picture.as_ref().unwrap();
    assert_eq!((main.width, main.height), (360, 640));
}

#[test]
fn resumes_the_selected_file_and_preserves_pause_on_step() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("resume.webm");
    fixture(&a, &RED.replace("d=8", "d=60"));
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
    wait_for(&mut p, |p| {
        p.session
            .as_ref()
            .unwrap()
            .shown_start
            .is_some_and(|t| (t - 15.).abs() < 0.02)
    });
    p.dispatch(Action::Key(".".into()));
    wait_for(&mut p, |p| {
        p.session
            .as_ref()
            .unwrap()
            .shown_start
            .is_some_and(|t| (15.04..15.14).contains(&t))
    });
    assert!(p.state().paused);
    p.dispatch(Action::Key(",".into()));
    wait_for(&mut p, |p| (p.times().0 - 15.).abs() < 0.04);
    p.dispatch(Action::Hover(0.1));
    p.dispatch(Action::Hover(0.5));
    wait_for(&mut p, |p| p.preview.image().is_some_and(|(t, _)| *t == 30));
    p.dispatch(Action::Leave);
    assert!(p.preview.image().is_none());
}
#[test]
fn audio_has_no_fullscreen_and_can_change_tracks() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("audio.mkv");
    fixture(&a, "audio");
    let mut p = Player::create("test_audio", tmp.path().to_owned(), vec![a]);
    wait_for(&mut p, |p| p.state.progress > 0.);
    p.dispatch(Action::Fullscreen);
    assert!(!p.state.fullscreen);
    let s = p.session.as_mut().unwrap();
    assert_eq!(s.tracks("audio").len(), 2);
    assert_eq!(s.details.rate, Some(48000));
    assert_eq!(s.details.channels, Some(1));
    s.request_track("audio", 1);
    p.dispatch(Action::Toggle);
    p.dispatch(Action::Seek(0.5));
    wait_for(&mut p, |p| {
        p.state().paused
            && (p.state().progress - 0.5).abs() < 0.02
            && p.session.as_ref().unwrap().selected("audio") == 1
    });
    p.dispatch(Action::Key("Ctrl+]".into()));
    assert_eq!(p.opts.audio_delay, 0);
    assert_eq!(p.hint.as_ref().unwrap().0, "当前没有可与画面对齐的声音");
    p.show(Panel::Audio);
    let rows = p.rows();
    assert_eq!(rows.len(), 2);
    assert!(rows[1].selected);
    assert!(rows[0].label.starts_with("中文") && rows[0].label.ends_with("（OPUS · 1 声道）"));
    assert!(rows[1].label.starts_with("英语") && rows[1].label.ends_with("（OPUS · 1 声道）"));
    p.show(Panel::Closed);
    p.dispatch(Action::Faster);
    assert_eq!(p.state().rate, "1.25x")
}

fn captions_on_red(p: &Player) -> bool {
    p.session
        .as_ref()
        .and_then(|s| s.picture.as_ref())
        .is_some_and(|picture| {
            picture
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[0] > 100 && px[1] > 100)
        })
}

#[test]
fn track_changes_survive_paused_seeks_and_rate_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tracks.mkv");
    fixture(&path, "tracks");
    let mut p = Player::create("tracks", dir.path().into(), vec![path]);
    wait_for(&mut p, |p| p.times().0 > 0.);
    p.dispatch(Action::Pause);
    wait_for(&mut p, captions_on_red);
    for (track, rate, t) in [(1, 1.5, 4.), (0, 0.5, 1.), (1, 2., 3.)] {
        p.show(Panel::Audio);
        p.pick(p.rows()[track].choice.clone());
        p.dispatch(Action::Subtitles);
        p.change_rate(rate);
        p.seek(t);
        wait_for(&mut p, |p| {
            p.session.as_ref().unwrap().shown_start == Some(t)
        });
        assert!(!captions_on_red(&p));
        p.dispatch(Action::Subtitles);
        wait_for(&mut p, captions_on_red);
        assert!(p.state().paused);
        assert_eq!(p.session.as_ref().unwrap().selected("audio"), track as i32);
        assert_eq!(p.times().0, t);
        assert_eq!(p.lib.rate(), rate);
    }
    p.dispatch(Action::Toggle);
    wait_for(&mut p, |p| p.times().0 > 3.2);
}

#[test]
fn speed_resets_on_restart_without_affecting_other_settings() {
    let dir = tempfile::tempdir().unwrap();
    let open = || Player::create("rate", dir.path().into(), vec![]);
    std::fs::write(
        dir.path().join("library.json"),
        r#"{"speed":4,"volume":41}"#,
    )
    .unwrap();
    let mut p = open();
    assert_eq!(p.state().rate, "1x");
    let rate = 1.0050000000000001;
    p.change_rate(rate);
    p.dispatch(Action::Speed);
    assert_eq!(p.state().rate, "1.01x");
    assert!(p.rows().iter().all(|row| !row.selected));
    drop(p);

    let mut p = open();
    assert_eq!(p.state().rate, "1x");
    p.change_rate(rate);
    assert_eq!(p.state().volume, 41);
    p.dispatch(Action::Slower);
    assert_eq!(p.state().rate, "1x");
    p.change_rate(1.1);
    p.dispatch(Action::Faster);
    assert_eq!(p.state().rate, "1.25x");
    p.dispatch(Action::Speed);
    assert!(
        p.rows()
            .iter()
            .any(|row| row.selected && row.label == "1.25x")
    );
    drop(p);
    assert_eq!(open().state().rate, "1x");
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
    assert!(captions_on_red(&p));
    let capture = p.session.as_ref().unwrap().capture().unwrap();
    let media = capture.media.clone();
    let moved = tmp.path().join("moved.webm");
    std::fs::rename(&media, &moved).unwrap();
    let clean = capture.picture().unwrap();
    std::fs::rename(&moved, &media).unwrap();
    assert_eq!((clean.width, clean.height), (160, 90));
    assert!(
        clean
            .bgra
            .as_chunks::<4>()
            .0
            .iter()
            .all(|px| px[1] < 40 && px[2] > 180)
    );
    let output = tmp.path().join("截图.png");
    for (fit, sideways, dimensions) in [
        (0, false, (160, 90)),
        (1, false, (120, 90)),
        (1, true, (160, 120)),
        (2, false, (160, 90)),
        (3, false, (212, 90)),
        (5, false, (160, 90)),
    ] {
        view::screenshot(&clean, &output, fit, sideways).unwrap();
        let png = cairo::ImageSurface::create_from_png(&mut std::fs::File::open(&output).unwrap())
            .unwrap();
        assert_eq!((png.width(), png.height()), dimensions);
    }
    p.dispatch(Action::Key("Ctrl+T".into()));
    assert!(Library::load(tmp.path()).hide_subs);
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
    p.show(Panel::Batch);
    assert_eq!(p.menu.panel, Panel::Batch);
    p.dispatch(row(3));
    p.dispatch(row(5));
    p.dispatch(row(0));
    assert_eq!(p.lib.list().files, paths[1..2]);
    assert_eq!(p.lib.list().selected, 0);
    assert!(p.has_video() && p.state.paused);
    p.show(Panel::Batch);
    p.dispatch(row(1));
    p.dispatch(row(0));
    assert!(p.lib.list().files.is_empty());
    assert!(p.has_video() && p.state.paused);
    assert!(!p.state.can_previous && !p.state.can_next);
    p.dispatch(Action::Next);
    assert_eq!(p.state.title, "b.webm");
    p.dispatch(Action::Seek(0.98));
    p.dispatch(Action::Toggle);
    wait_for(&mut p, |p| !p.state.playing);
    assert!(paths.iter().all(|p| p.exists()));
}

#[test]
fn steps_across_variable_frame_intervals() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vfr.webm");
    fixture(&path, "variable");
    let times = player_ffmpeg::frame_times(&path, 2.9, 4.90001, Default::default()).unwrap();
    let tail = &times[times.len() - 4..];
    for (actual, expected) in tail.iter().zip([4.5, 4.8, 4.9, 5.2]) {
        assert!((actual - expected).abs() < 0.000_01);
    }
    let mut p = Player::create("test_vfr", dir.path().to_owned(), vec![path]);
    wait_for(&mut p, |p| p.has_video() && p.times().1 > 9.);
    p.dispatch(Action::Toggle);
    p.seek(4.8);
    let at = |p: &Player, t: f64| {
        p.session
            .as_ref()
            .unwrap()
            .shown_start
            .is_some_and(|v| (v - t).abs() < 0.01)
    };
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
    fixture(&path, "chapters");
    let mut p = Player::create("test_chapters", dir.path().to_owned(), vec![path]);
    wait_for(&mut p, |p| {
        p.has_video() && p.session.as_ref().unwrap().chapters.len() == 2
    });
    assert_eq!(p.session.as_ref().unwrap().chapters[0].1, "开场 介绍");
    p.dispatch(Action::Toggle);
    p.dispatch(Action::Key("PageDown".into()));
    wait_for(&mut p, |p| (p.times().0 - 4.).abs() < 0.02);
    assert_eq!(p.hint.as_ref().unwrap().0, "章节 2");
    p.seek(7.5);
    p.dispatch(Action::Key("PageUp".into()));
    assert_eq!(p.times().0, 4.);
    p.dispatch(Action::Key("PageUp".into()));
    assert_eq!(p.times().0, 0.);
    p.seek(2.);
    p.mark();
    p.seek(2.1);
    p.mark();
    assert_eq!(
        p.hint.as_ref().unwrap().0,
        "终点须在起点 00:00:02 之后至少半秒"
    );
    assert!(matches!(p.ab, Loop::Start(_)));
    p.seek(3.);
    p.mark();
    p.tick();
    assert!(p.times().0 > 2.9);
    let duration = p.times().1;
    assert_eq!(p.state.timeline.chapters, vec![4. / duration]);
    assert_eq!(p.state.timeline.a, Some(2. / duration));
    assert_eq!(p.state.timeline.b, Some(3. / duration));
    p.dispatch(Action::Toggle);
    wait_for(&mut p, |p| (2.0..2.5).contains(&p.times().0));
    p.mark();
    assert!(matches!(p.ab, Loop::Off));
    p.seek(2.95);
    wait_for(&mut p, |p| p.times().0 > 3.05);
}

#[test]
fn history_clears_only_recorded_resume_positions() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("history_check", dir.path().into(), vec![]);
    let file = dir.path().join("● test.webm");
    std::fs::write(&file, []).unwrap();
    p.lib.history.paths.push(file.clone());
    p.lib.list_mut().positions.insert(file.clone(), 18);
    let mut other = library::List::new("其他".into());
    other.positions.insert(dir.path().join("other.mkv"), 35);
    p.lib.lists.push(other);
    p.key("Ctrl+H");
    assert!(!p.rows()[0].selected);
    keys(&mut p, &["End", "Enter"]);
    let lib = Library::load(dir.path());
    assert!(lib.history.paths.is_empty());
    assert!(!lib.lists[0].positions.contains_key(&file));
    assert_eq!(lib.lists[1].positions.values().next(), Some(&35));
    assert_eq!(p.menu.panel, Panel::Closed);
}

#[test]
fn help_blocks_window_controls_but_keeps_desktop_playback_commands() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a.webm");
    fixture(&file, RED);
    let mut p = Player::create("help_modal", dir.path().into(), vec![file]);
    wait_for(&mut p, |p| p.has_video());
    p.dispatch(Action::Pause);
    p.dispatch(Action::Help);
    for control in player_ui::controls() {
        assert!(!control.enabled(p.state()));
        p.dispatch(control.into());
    }
    p.dispatch(Action::Volume(1));
    assert_ne!(p.state().volume, 1);
    assert!(p.state().paused);
    p.handle_action(Action::Play);
    assert!(!p.state().paused);
    assert!(p.state().help_open);
    p.key("Escape");
    p.dispatch(Action::Toggle);
    assert!(p.state().paused);
}

#[test]
fn menu_has_searchable_help_and_restores_parent_focus() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("menu_check", dir.path().into(), vec![]);
    p.dispatch(Action::Menu);
    p.key("End");
    p.key("Up");
    let history = p.menu.focus.unwrap();
    p.key("Right");
    assert_eq!(p.menu.panel, Panel::History);
    p.key("Escape");
    assert_eq!((p.menu.panel, p.menu.focus), (Panel::Main, Some(history)));
    p.key("Escape");
    p.key("?");
    assert!(p.rows().iter().all(|r| !r.enabled));
    p.click(0.85, 0.12);
    p.key("Enter");
    p.key("Space");
    assert_eq!(p.menu.panel, Panel::Help);
    assert!(p.dialog.is_none());
    let first = p.frame().unwrap();
    p.key("PageDown");
    assert!(p.frame().unwrap().rgba != first.rgba);
    p.key("PageUp");
    assert!(p.frame().unwrap().rgba == first.rgba);
    p.key("Escape");
    p.dispatch(Action::OpenMenu);
    assert!(p.browser.is_some());
}

#[test]
fn resize_and_wheel_keep_keyboard_focus_visible() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = Player::create("menu_resize", dir.path().into(), vec![]);
    p.dispatch(Action::Menu);
    p.key("End");
    p.resize(500, 258);
    let cap = view::Layout::new(&p).capacity;
    assert!(p.menu.scroll > 0);
    assert!((p.menu.scroll..p.menu.scroll + cap).contains(&p.menu.focus.unwrap()));
    p.dispatch(Action::Scroll(1.));
    assert!((p.menu.scroll..p.menu.scroll + cap).contains(&p.menu.focus.unwrap()));
    p.key("Escape");
    for button in [
        crate::Control::Mute,
        crate::Control::Stop,
        crate::Control::Back,
        crate::Control::Toggle,
        crate::Control::Forward,
        crate::Control::Speed,
    ] {
        p.key("Tab");
        assert_eq!(p.state.focus, Some(button));
    }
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
    p.dispatch(Action::Playlist);
    for key in ["End", "Enter", "Escape"] {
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

fn keys(p: &mut Player, sequence: &[&str]) {
    for key in sequence {
        p.dispatch(Action::Key((*key).into()));
    }
}

#[test]
fn media_keys_control_playback_without_toggling_an_explicit_pause() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b] = ["a.webm", "b.webm"].map(|name| dir.path().join(name));
    fixture(&a, RED);
    std::fs::copy(&a, &b).unwrap();
    let mut p = Player::create("media_keys", dir.path().into(), vec![a, b]);
    wait_for(&mut p, |p| p.has_video());
    for (key, paused) in [
        ("MediaPause", true),
        ("AudioPause", true),
        ("MediaPlay", false),
        ("MediaPlay", true),
        ("Toggle Media Play/Pause", false),
        ("XF86AudioPlay", true),
        ("MediaPlayPause", false),
    ] {
        keys(&mut p, &[key]);
        assert_eq!(p.state().paused, paused, "{key}");
    }
    keys(&mut p, &["Media Next"]);
    wait_for(&mut p, |p| p.has_video() && p.state().title == "b.webm");
    keys(&mut p, &["MediaTrackPrevious"]);
    wait_for(&mut p, |p| p.has_video() && p.state().title == "a.webm");
    keys(&mut p, &["AudioStop", "MediaPause"]);
    assert!(!p.state().playing);
    p.dispatch(Action::Play);
    wait_for(&mut p, |p| p.has_video());
    p.set_fullscreen(true);
    for (request, paused) in [(Action::Play, false), (Action::Pause, true)] {
        p.dispatch(request.clone());
        p.last_motion = Instant::now() - Duration::from_secs(4);
        p.sync();
        assert!(!p.state().controls);
        p.dispatch(request);
        assert_eq!(p.state().paused, paused);
        assert!(!p.state().controls);
    }
}

#[test]
fn playlist_shortcuts_keep_playback_separate_from_selection() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b] = ["a.mkv", "b.mkv"].map(|name| dir.path().join(name));
    fixture(&a, "long_chapters");
    std::fs::copy(&a, &b).unwrap();
    let mut p = Player::create("playlist_keys", dir.path().into(), vec![a, b]);
    wait_for(&mut p, |p| {
        p.has_video() && !p.state.timeline.chapters.is_empty()
    });
    p.dispatch(Action::Toggle);
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Pointer(0.85, 137. / 540.));
    keys(&mut p, &["Space"]);
    assert_eq!(p.state.title, "a.mkv");
    assert!(!p.state.paused);
    keys(&mut p, &[" "]);
    assert!(p.state.paused);
    keys(&mut p, &["PageDown"]);
    assert_eq!(p.times().0, 4.);
    keys(&mut p, &["Right"]);
    assert_eq!(p.times().0, 19.);
    keys(&mut p, &["Left", "PageUp"]);
    assert_eq!(p.times().0, 0.);
    let volume = p.state.volume;
    keys(&mut p, &["Up"]);
    assert_eq!(p.state.volume, volume + 5);
    keys(&mut p, &["Down"]);
    assert_eq!(p.state.volume, volume);
    assert!(p.state.playlist_open);
    keys(&mut p, &["Enter"]);
    assert_eq!(p.state.title, "b.mkv");
    keys(&mut p, &["End", "Up"]);
    assert_eq!(p.state.volume, volume);
    p.dispatch(Action::Pointer(0.2, 0.5));
    keys(&mut p, &["Up"]);
    assert_eq!(p.state.volume, volume + 5);
}

fn open_list_settings(p: &mut Player) {
    keys(p, &["Home", "Enter"]);
    let settings = p
        .rows()
        .iter()
        .position(|row| row.label == "列表设置")
        .unwrap();
    p.dispatch(Action::ActivateRow(settings, "列表设置".into()));
    assert_eq!(p.menu.panel, Panel::Manage);
}

#[test]
fn append_targets_the_original_list_while_playing() {
    use crate::menu::Choice;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let file = dir.join("playing.webm");
    fixture(&file, RED);
    let mut p = Player::create("append", dir.into(), vec![file.clone()]);
    wait_for(&mut p, |p| p.has_video());
    p.dispatch(Action::Toggle);
    let position = p.times().0;
    p.lib.lists.push(library::List::new("目标".into()));
    let target = p.lib.lists[1].id;
    p.dispatch(Action::Playlist);
    open_list_settings(&mut p);
    keys(&mut p, &["End", "Right"]);
    assert_eq!(p.menu.panel, Panel::ListActions(1));
    let rows = p.rows();
    assert_eq!(rows[0].label, "添加媒体到该播放列表");
    let Choice::Pick(picker @ Picker::Append(_)) = rows[0].choice else {
        panic!()
    };
    keys(&mut p, &["Escape", "Escape", "Escape"]);
    let media = dir.join("videos");
    std::fs::create_dir_all(media.join("sub")).unwrap();
    let a = media.join("sub/a.webm");
    let b = media.join("b.webm");
    for path in [&a, &b, &media.join("other.txt")] {
        std::fs::write(path, []).unwrap();
    }
    let deliver = |p: &mut Player, picker: Picker, paths| {
        let (tx, rx) = mpsc::channel();
        p.dialog = Some(rx);
        tx.send(picker.collect(paths)).unwrap();
        p.tick();
    };
    p.lib.lists[1].name = "改名".into();
    p.lib.lists.swap(0, 1);
    p.lib.active = 1;
    deliver(&mut p, picker, vec![media]);
    deliver(&mut p, picker, vec![b.clone(), file.clone()]);
    let saved = Library::load(dir);
    assert_eq!(saved.lists[0].id, target);
    assert_eq!(saved.lists[0].files, [a, b, file.clone()]);
    assert_eq!(saved.list().files, [file]);
    assert_eq!(saved.lists[0].selected, 0);
    p.lib.lists[0] = library::List::new("改名".into());
    deliver(&mut p, picker, vec![dir.join("playing.webm")]);
    assert!(p.lib.lists[0].files.is_empty());
    assert!(p.state.paused && p.has_video());
    assert_eq!(p.state.title, "playing.webm");
    assert!((p.times().0 - position).abs() < 0.15);
}

#[test]
fn copy_then_move_preserves_playback_and_tracks_the_destination() {
    let tmp = tempfile::tempdir().unwrap();
    let [a, b, c] = ["a", "b", "c"].map(|name| tmp.path().join(format!("{name}.webm")));
    fixture(&a, RED);
    for path in [&b, &c] {
        std::fs::copy(&a, path).unwrap();
    }
    let mut p = Player::create(
        "transfer",
        tmp.path().into(),
        vec![a.clone(), b.clone(), c.clone()],
    );
    wait_for(&mut p, |p| p.has_video());
    p.dispatch(Action::Toggle);
    p.seek(3.);
    wait_for(&mut p, |p| (p.times().0 - 3.).abs() < 0.01);
    p.lib.lists.push(library::List::new("目标".into()));
    p.dispatch(Action::Playlist);
    keys(
        &mut p,
        &[
            "Tab",
            "Shift+Tab",
            "Right",
            "Home",
            "Down",
            "Down",
            "Enter",
            "Enter",
        ],
    );
    assert_eq!(p.lib.lists[1].files, std::slice::from_ref(&a));
    assert_eq!(p.lib.list().files.len(), 3);
    assert_eq!(p.lib.active, 0);
    open_list_settings(&mut p);
    keys(
        &mut p,
        &[
            "End", "Up", "Up", "Up", "Enter", "End", "Enter", "Up", "Up", "Enter", "Home", "Down",
            "Down", "Down", "Enter", "Enter",
        ],
    );
    assert_eq!(p.lib.active, 1);
    assert_eq!(p.lib.lists[0].files, [b]);
    assert_eq!(p.lib.list().files, [a.clone(), c]);
    assert_eq!(p.lib.list().selected, 0);
    assert!(p.state.paused && p.has_video());
    assert!((p.times().0 - 3.).abs() < 0.01);
    assert_eq!(p.state.title, "a.webm");
    assert_eq!(Library::load(tmp.path()).recent_list(&a), Some(1));
}

#[test]
fn recent_uses_last_playlist_and_clearing_removes_progress_across_lists() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shared.webm");
    fixture(&path, &RED.replace("d=8", "d=60"));
    let mut lib = Library::default();
    lib.lists.push(library::List::new("另一列表".into()));
    for (list, t) in lib.lists.iter_mut().zip([12, 23]) {
        list.files.push(path.clone());
        list.positions.insert(path.clone(), t);
    }
    lib.active = 1;
    lib.history.record(&path, lib.list().id);
    lib.active = 0;
    lib.save(dir.path()).unwrap();
    let mut p = Player::create("history_source", dir.path().into(), vec![]);
    keys(&mut p, &["Ctrl+H"]);
    assert!(p.rows()[0].label.contains("00:00:23"));
    keys(&mut p, &["Home", "Enter"]);
    wait_for(&mut p, |p| {
        p.has_video() && (23.0..24.).contains(&p.times().0)
    });
    assert_eq!(p.lib.active, 1);
    assert_eq!(p.lib.lists[0].positions[&path], 12);
    keys(&mut p, &["Ctrl+H", "End", "Enter"]);
    let saved = Library::load(dir.path());
    assert!(saved.history.paths.is_empty());
    assert!(saved.lists.iter().all(|l| l.positions.is_empty()));
}

#[test]
fn browsing_lists_keeps_navigation_progress_and_eos_with_the_playing_list() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b] = ["a.webm", "b.webm"].map(|f| dir.path().join(f));
    fixture(&a, &RED.replace("d=8", "d=60"));
    std::fs::copy(&a, &b).unwrap();
    let mut p = Player::create("browse", dir.path().into(), vec![a.clone(), b.clone()]);
    p.lib.set_order(Order::Sequential);
    wait_for(&mut p, |p| p.has_video() && p.times().1 > 59.);
    p.dispatch(Action::Toggle);
    p.seek(15.);
    p.dispatch(Action::Playlist);
    open_list_settings(&mut p);
    keys(&mut p, &["Enter"]);
    p.dispatch(Action::Text("浏览".into()));
    keys(&mut p, &["Enter"]);
    assert_eq!(p.lib.list().name, "浏览");
    assert!(p.state.paused && p.has_video());
    assert!(p.state.can_next && !p.state.can_previous);
    // 浏览同一文件的另一份列表。切换和重排列表都不能改变正在播放的文件归属。
    p.lib.list_mut().files.push(a.clone());
    p.lib.list_mut().positions.insert(a.clone(), 26);
    open_list_settings(&mut p);
    keys(&mut p, &["Home", "Down", "Down", "Enter"]);
    assert_eq!(p.lib.active, 0);
    keys(&mut p, &["End", "Enter"]);
    open_list_settings(&mut p);
    keys(&mut p, &["End", "Up", "Enter"]);
    assert_eq!(p.lib.active, 0);
    assert!(p.state.paused && p.has_video());
    p.save();
    let saved = Library::load(dir.path());
    assert_eq!(saved.lists[0].positions[&a], 26);
    assert_eq!(saved.lists[1].positions[&a], 15);
    assert_eq!(saved.recent_list(&a), Some(1));
    p.dispatch(Action::Next);
    wait_for(&mut p, |p| p.has_video() && p.state.title == "b.webm");
    assert!(p.state.can_previous && !p.state.can_next);
    p.dispatch(Action::Previous);
    wait_for(&mut p, |p| p.has_video() && p.state.title == "a.webm");
    p.dispatch(Action::Seek(0.998));
    wait_for(&mut p, |p| p.has_video() && p.state.title == "b.webm");
    let saved = Library::load(dir.path());
    assert_eq!(saved.lists[0].positions[&a], 26);
    assert!(!saved.lists[1].positions.contains_key(&a));
    assert_eq!(saved.recent_list(&b), Some(1));
}

#[test]
fn deleting_the_playing_list_rebinds_to_an_existing_copy() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b] = ["a.webm", "b.webm"].map(|f| dir.path().join(f));
    fixture(&a, RED);
    std::fs::copy(&a, &b).unwrap();
    let mut p = Player::create("delete_list", dir.path().into(), vec![a.clone()]);
    wait_for(&mut p, |p| p.has_video());
    p.dispatch(Action::Toggle);
    let mut other = library::List::new("备份".into());
    other.files = vec![b, a.clone()];
    p.lib.lists.push(other);
    p.dispatch(Action::Playlist);
    open_list_settings(&mut p);
    keys(&mut p, &["End", "Up", "Up", "Enter", "Down", "Enter"]);
    assert_eq!(p.lib.lists.len(), 1);
    assert_eq!(p.lib.list().files[p.lib.list().selected], a);
    assert!(p.has_video() && p.state.paused && p.state.can_previous);
    p.dispatch(Action::Previous);
    wait_for(&mut p, |p| p.has_video() && p.state.title == "b.webm");
}

#[test]
fn presentation_retains_decoded_pixels_across_overlays_and_stop() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("red.webm");
    fixture(&file, RED);
    let mut p = Player::create("test", tmp.path().to_owned(), vec![file]);
    p.resize(400, 400);
    wait_for(&mut p, |p| p.has_video());
    let Some(crate::Presentation::Video {
        picture,
        background: Some(bg),
    }) = p.presentation()
    else {
        panic!("等比视频应带有背景纹理");
    };
    assert_eq!(picture.size(), [160, 90]);
    assert_eq!(bg.size(), [32, 32]);
    assert!(p.presentation().is_none());
    p.dispatch(Action::Playlist);
    assert!(matches!(
        p.presentation(),
        Some(crate::Presentation::Canvas(_))
    ));
    p.dispatch(Action::Stop);
    assert!(picture.as_ref()[2] > 200);
}

#[test]
fn subtitle_failure_before_ready_preserves_resume_and_explicit_seek() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("retry.webm");
    fixture(&path, &RED.replace("d=8", "d=60"));
    let sub = path.with_extension("srt");
    std::fs::write(&sub, "1\n00:00:00,000 --> 00:00:02,000\nHi\n").unwrap();
    let mut lib = Library::default();
    lib.list_mut().files.push(path.clone());
    lib.list_mut().positions.insert(path.clone(), 16);
    lib.save(tmp.path()).unwrap();
    let mut p = Player::create("test_sub_retry", tmp.path().into(), vec![path]);
    let fail_before_ready = |p: &mut Player| {
        let session = p.session.as_ref().unwrap();
        assert!(session.sub.is_some() && !session.ready);
        p.event(Event::Error {
            message: "subtitle error".into(),
            hardware: false,
        });
        assert!(p.session.as_ref().unwrap().sub.is_none());
        wait_for(p, |p| p.has_video() && p.session.as_ref().unwrap().ready);
    };
    fail_before_ready(&mut p);
    assert!((16.0..17.0).contains(&p.times().0), "{:?}", p.times());
    p.dispatch(Action::Toggle);
    p.dispatch(Action::Seek(0.4));
    // 切换字幕不再重建播放器，当前跳转和暂停状态必须保留。
    p.reload(Some(sub));
    assert!(
        p.session
            .as_ref()
            .is_some_and(|s| s.ready && s.sub.is_some())
    );
    p.reload(None);
    wait_for(&mut p, |p| {
        p.session.as_ref().unwrap().shown_start.is_some()
    });
    assert!(p.state().paused && (p.times().0 - 24.).abs() < 0.1);
}

#[test]
fn explicit_open_uses_content_while_scans_skip_hidden_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let video = dir.join("无扩展名");
    fixture(&video, RED);
    let p = Player::create("open_any", dir.into(), vec![video.clone()]);
    assert_eq!(p.state.title, "无扩展名");
    let visible = dir.join("正片.webm");
    std::fs::create_dir(dir.join(".cache")).unwrap();
    for path in [
        visible.clone(),
        dir.join(".隐藏.webm"),
        dir.join(".cache/a.webm"),
    ] {
        std::fs::copy(&video, path).unwrap();
    }
    assert_eq!(library::collect(vec![dir.to_owned()]), [visible]);
}

#[test]
fn subtitles_prefer_an_untagged_file() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    for name in ["影片.srt", "影片.ZH.ass", "影片.2.srt"] {
        std::fs::write(dir.join(name), []).unwrap();
    }
    assert_eq!(
        library::subtitles(&dir.join("影片.mp4")),
        [dir.join("影片.srt"), dir.join("影片.ZH.ass")]
    );
}

#[test]
fn paused_seeks_update_history_and_do_not_revive_an_old_bookmark() {
    let tmp = tempfile::tempdir().unwrap();
    let video = tmp.path().join("episode.webm");
    fixture(&video, &RED.replace("d=8", "d=60"));
    let create = || Player::create("progress", tmp.path().into(), vec![video.clone()]);
    let saved = || {
        Library::load(tmp.path())
            .list()
            .positions
            .get(&video)
            .copied()
            .unwrap_or_default()
    };
    let mut p = create();
    wait_for(&mut p, |p| p.has_video() && p.times().1 > 59.);
    p.dispatch(Action::Pause);
    p.seek(20.);
    assert_eq!(saved(), 20);
    drop(p);
    let mut p = create();
    wait_for(&mut p, |p| p.has_video() && p.times().0 >= 20.);
    p.dispatch(Action::Pause);
    p.seek(4.);
    assert_eq!(saved(), 4);
    p.seek(42.);
    assert_eq!(saved(), 42);
    p.seek(59.);
    assert_eq!(saved(), 0);
    p.seek(18.);
    p.seek(0.);
    drop(p);
    let mut p = create();
    wait_for(&mut p, |p| p.has_video() && p.times().1 > 59.);
    assert!(p.times().0 < 2.);
}

#[test]
fn repeat_one_preserves_sync_delays() {
    let tmp = tempfile::tempdir().unwrap();
    let video = tmp.path().join("repeat.webm");
    fixture(&video, "repeat");
    let mut p = Player::create("repeat", tmp.path().into(), vec![video]);
    wait_for(&mut p, |p| p.has_video() && p.times().1 > 7.);
    p.lib.set_order(Order::One);
    p.dispatch(Action::AudioDelay(200));
    assert_eq!(p.opts.audio_delay, 200);
    p.seek(7.8);
    wait_for(&mut p, |p| p.has_video() && p.times().0 < 2.);
    assert_eq!(p.opts.audio_delay, 200);
}

#[test]
fn media_drops_only_append_and_preserve_playback() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let [first, next, ignored, sub] =
        ["first.webm", "next.webm", "notes.txt", "other.srt"].map(|name| dir.join(name));
    fixture(&first, RED);
    std::fs::copy(&first, &next).unwrap();
    std::fs::write(&ignored, []).unwrap();
    std::fs::write(&sub, "1\n00:00:00,000 --> 00:00:03,000\n字幕\n").unwrap();
    let mut p = Player::create("drops", dir.into(), vec![]);
    p.dispatch(Action::DropFiles(vec![first.clone(), ignored.clone()]));
    assert!(!p.state.playing);
    assert_eq!(
        Library::load(dir).list().files,
        std::slice::from_ref(&first)
    );
    p.dispatch(Action::Play);
    wait_for(&mut p, |p| p.has_video());
    p.dispatch(Action::Pause);
    p.dispatch(Action::DropFiles(vec![
        sub.clone(),
        next.clone(),
        first.clone(),
    ]));
    assert_eq!(Library::load(dir).list().files, [first, next]);
    assert!(p.state.paused && p.state.can_next);
    assert_eq!(p.state.title, "first.webm");
    assert!(p.session.as_ref().unwrap().sub.is_none());
    p.dispatch(Action::DropFiles(vec![ignored, sub]));
    wait_for(&mut p, |p| {
        p.has_video() && p.session.as_ref().unwrap().sub.is_some()
    });
    assert!(p.state.paused);
}

#[test]
fn passing_by_preserves_a_bookmark_until_a_new_position_is_resumable() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let [a, b] = ["a.webm", "b.webm"].map(|name| dir.join(name));
    fixture(&a, &RED.replace("d=8", "d=60"));
    std::fs::copy(&a, &b).unwrap();
    let mut p = Player::create("pass_by", dir.into(), vec![a.clone(), b]);
    wait_for(&mut p, |p| p.has_video() && p.times().1 > 59.);
    p.seek(20.);
    for (pos, expected) in [(4., 20), (15., 15)] {
        p.dispatch(Action::Next);
        p.dispatch(Action::Previous);
        wait_for(&mut p, |p| p.has_video() && p.times().1 > 59.);
        assert!(p.times().0 < 5.);
        p.dispatch(Action::Pause);
        p.seek(pos);
        p.dispatch(Action::Stop);
        assert_eq!(Library::load(dir).list().positions[&a], expected);
    }
}

#[test]
fn no_subtitle_only_offers_loading_and_does_not_hide_future_tracks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plain.webm");
    fixture(&path, RED);
    let mut p = Player::create("plain", dir.path().into(), vec![path]);
    wait_for(&mut p, |p| p.has_video());
    p.dispatch(Action::Subtitles);
    p.dispatch(Action::SubtitleDelay(200));
    assert!(!Library::load(dir.path()).hide_subs);
    assert_eq!(p.opts.sub_delay, 0);
    p.show(Panel::Sub);
    let rows = p.rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label, "载入字幕文件…");
}

#[test]
fn subtitle_language_preference_and_hidden_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("film.webm");
    fixture(&path, RED);
    for suffix in ["eng.srt", "zh.srt"] {
        std::fs::write(
            path.with_extension(suffix),
            "1\n00:00:00,000 --> 00:00:07,500\nTEXT\n\n",
        )
        .unwrap();
    }
    std::fs::write(dir.path().join("library.json"), r#"{"sub_language":"zho"}"#).unwrap();
    let open = || Player::create("languages", dir.path().into(), vec![path.clone()]);
    let mut p = open();
    wait_for(&mut p, |p| p.has_video() && p.state.progress > 0.02);
    p.show(Panel::Sub);
    let rows = p.rows();
    assert_eq!(rows.iter().filter(|r| r.selected).count(), 1);
    assert!(
        rows.iter()
            .any(|r| r.label == "字幕文件 zh.srt" && r.selected)
    );
    p.pick(rows[0].choice.clone());
    assert!(Library::load(dir.path()).hide_subs);
    drop(p);
    let mut p = open();
    wait_for(&mut p, |p| p.has_video() && p.state.progress > 0.02);
    assert!(!captions_on_red(&p));
    p.dispatch(Action::Subtitles);
    wait_for(&mut p, captions_on_red);
    p.dispatch(Action::Pause);
    let broken = dir.path().join("broken.srt");
    std::fs::write(&broken, "bad").unwrap();
    p.dispatch(Action::Files(vec![broken]));
    assert!(p.state.paused && captions_on_red(&p));
    assert!(p.hint.as_ref().unwrap().0.contains("字幕载入失败"));
}

#[test]
fn paused_subtitles_follow_fullscreen_controls_and_visibility() {
    check_paused_layout("srt", "1\n00:00:00,000 --> 00:00:07,500\nTEXT\n\n");
}

#[test]
fn paused_ass_follows_fullscreen_controls_and_visibility() {
    check_paused_layout(
        "ass",
        r"[Script Info]
ScriptType: v4.00+
PlayResX: 720
PlayResY: 480
[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,DejaVu Sans,32,&H00FFFFFF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,0,0,2,0,0,0,1
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:00.00,0:00:06.00,Default,,0,0,0,,Subtitle
",
    );
}

fn check_paused_layout(extension: &str, subtitle: &str) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layout.webm");
    fixture(&path, RED);
    std::fs::write(path.with_extension(extension), subtitle).unwrap();
    let mut p = Player::create("layout", dir.path().into(), vec![path]);
    p.resize(960, 540);
    let bottom = |p: &Player| {
        let pic = p.session.as_ref()?.picture.as_ref()?;
        let y = pic
            .bgra
            .chunks_exact(pic.width as usize * 4)
            .rposition(|row| row.as_chunks::<4>().0.iter().any(|pixel| pixel[1] > 40))?;
        Some((y + 1) * 540 / pic.height as usize)
    };
    wait_for(&mut p, |p| {
        p.state.progress > 0.06 && bottom(p).is_some_and(|y| y > 460)
    });
    p.dispatch(Action::Pause);
    p.dispatch(Action::Fullscreen);
    assert!(!p.state.controls && bottom(&p).is_some_and(|y| y > 460));
    p.dispatch(Action::Surface(player_ui::SurfaceEvent::Move, 0.5, 0.98));
    wait_for(&mut p, |p| bottom(p).is_some_and(|y| y < 444));
    p.dispatch(Action::Subtitles);
    wait_for(&mut p, |p| bottom(p).is_none());
    p.dispatch(Action::Subtitles);
    wait_for(&mut p, |p| bottom(p).is_some_and(|y| y < 444));
    p.dispatch(Action::ExitFullscreen);
    wait_for(&mut p, |p| bottom(p).is_some_and(|y| y > 460));
    p.dispatch(Action::SubtitleDelay(2500));
    wait_for(&mut p, |p| bottom(p).is_none());
    p.dispatch(Action::SubtitleDelay(0));
    wait_for(&mut p, |p| bottom(p).is_some_and(|y| y > 460));
    assert!(p.state.paused);
}

#[test]
fn sidebar_browsing_another_list_preserves_the_playing_item() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("正在播放.webm");
    let b = dir.path().join("另一个.webm");
    fixture(&a, RED);
    std::fs::copy(&a, &b).unwrap();
    let mut p = Player::create("sidebar_play", dir.path().into(), vec![a.clone()]);
    wait_for(&mut p, |p| p.has_video());
    p.dispatch(Action::Pause);
    let mut second = library::List::new("另一组".into());
    second.files = vec![a, b.clone()];
    p.lib.lists.push(second);
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Pointer(0.85, 205. / 540.));
    assert!(p.state().paused);
    assert_eq!(p.state().title, "正在播放.webm");
    let rows = p.rows();
    assert!(rows[p.menu.pinned() + 1].selected);
    assert!(!rows[p.menu.pinned() + 3].selected);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Playlist);
    assert_eq!(p.menu.focused_file(), Some((1, 1)));
    keys(&mut p, &["Ctrl+A"]);
    assert_eq!(p.menu.focused_file(), Some((1, 1)));
    keys(&mut p, &["End"]);
    let extra = dir.path().join("追加.webm");
    std::fs::copy(&b, &extra).unwrap();
    let (tx, rx) = mpsc::channel();
    p.dialog = Some(rx);
    tx.send(Picker::Append(p.lib.lists[0].id).collect(vec![extra]))
        .unwrap();
    p.tick();
    p.cache_rows();
    assert_eq!(p.menu.focused_file(), Some((1, 1)));
    p.dispatch(Action::Key("Enter".into()));
    wait_for(&mut p, |p| {
        p.has_video() && p.state().title == "另一个.webm"
    });
    assert!(
        p.rows()
            .iter()
            .any(|r| r.selected && r.label == "另一个.webm")
    );
}

#[test]
fn info_panel_keeps_a_translucent_black_background_and_can_close_in_all_themes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir
        .path()
        .join(format!("{}<b>&片段.webm", "很长的文件名".repeat(8)));
    fixture(&path, RED);
    let mut p = Player::create("info_colors", dir.path().into(), vec![path]);
    wait_for(&mut p, |p| p.has_video());
    p.dispatch(Action::Pause);
    p.dispatch(Action::Info);
    for theme in ["dark", "light", "macos", "xp"] {
        p.lib.theme = theme.into();
        p.sync();
        for width in [320, 960] {
            p.resize(width, 360);
            let frame = view::draw(&mut p).unwrap();
            let pixel = |x: u32, y: u32| {
                let i = ((y * width + x) * 4) as usize;
                &frame.rgba[i..i + 3]
            };
            let fill = pixel(13, 69);
            assert!(fill.iter().all(|&v| v <= 60), "{theme} {fill:?}");
            assert!((20..120).any(|y| (20..90).any(|x| pixel(x, y).iter().all(|v| *v > 210))));
            let right = (width - 10).min(442);
            p.dispatch(Action::Pointer(
                (right - 15) as f64 / width as f64,
                26. / 360.,
            ));
            assert!(!p.info && p.state.paused);
            p.dispatch(Action::Info);
        }
    }
}

#[test]
fn tree_selection_does_not_retarget_drops_or_replay_after_stop() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, c] = ["a.webm", "b.webm", "c.webm"].map(|name| dir.path().join(name));
    fixture(&a, RED);
    for file in [&b, &c] {
        std::fs::copy(&a, file).unwrap();
    }
    let mut p = Player::create("drop_source", dir.path().into(), vec![a.clone()]);
    wait_for(&mut p, |p| p.has_video());
    p.dispatch(Action::Pause);
    let mut other = library::List::new("浏览".into());
    other.files = vec![a.clone(), b.clone()];
    p.lib.lists.push(other);
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Pointer(0.85, 205. / 540.));
    p.dispatch(Action::DropFiles(vec![c.clone()]));
    let saved = Library::load(dir.path());
    assert_eq!(saved.list().files, [a.clone(), c]);
    assert_eq!(saved.lists[1].files, [a, b]);
    assert!(p.state().paused);
    p.dispatch(Action::Stop);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Play);
    wait_for(&mut p, |p| p.has_video());
    assert_eq!(p.state().title, "a.webm");
    assert_ne!(Library::load(dir.path()).list().name, "浏览");
}

#[test]
fn play_uses_the_clicked_file_or_falls_back_from_an_empty_list() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.webm");
    let b = dir.path().join("b.webm");
    fixture(&a, RED);
    std::fs::copy(&a, &b).unwrap();
    let mut p = Player::create("tree_play", dir.path().into(), vec![a, b]);
    p.dispatch(Action::Stop);
    p.lib.lists.push(library::List::new("空".into()));
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Pointer(0.85, 137. / 540.));
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Toggle);
    wait_for(&mut p, |p| p.has_video());
    assert_eq!(p.state().title, "b.webm");
    p.dispatch(Action::Stop);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Pointer(0.85, 171. / 540.));
    assert!(p.state().can_play);
    keys(&mut p, &["Space"]);
    wait_for(&mut p, |p| p.has_video());
    assert_eq!(p.state().title, "b.webm");
}

#[cfg(unix)]
#[test]
fn forwarded_file_waits_for_playlist_name_and_uses_the_confirmed_list() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("第二次打开.webm");
    fixture(&file, RED);
    let mut p = Player::create("launch_name", dir.path().into(), vec![]);
    p.resize(1000, 540);
    p.dispatch(Action::Playlist);
    p.dispatch(Action::Pointer(0.894, 29. / 540.));
    p.dispatch(Action::Text("刚创建".into()));
    assert!(p.text_input());

    let request = serde_json::to_vec(&[&file]).unwrap();
    use std::io::Write;
    let mut client = std::os::unix::net::UnixStream::connect(dir.path().join("open.sock")).unwrap();
    client.write_all(&request).unwrap();
    client.shutdown(std::net::Shutdown::Write).unwrap();
    p.tick();
    assert!(matches!(
        p.take_window_request(),
        Some(crate::WindowRequest::Raise)
    ));
    assert!(p.text_input());
    assert!(!p.state().playing);
    p.dispatch(Action::Key("Enter".into()));
    wait_for(&mut p, |p| p.has_video());
    assert!(p.state().playlist_open);
    assert_eq!(p.state().title, "第二次打开.webm");
    let saved = Library::load(dir.path());
    assert_eq!(saved.list().name, "刚创建");
    assert_eq!(saved.list().files, [file]);
    assert!(saved.lists[0].files.is_empty());
}

#[test]
fn stop_after_open_uri_applies_to_the_new_track_in_the_same_tick() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("转发.webm");
    fixture(&file, RED);
    let mut p = Player::create("launch_stop", dir.path().into(), vec![]);
    p.receive_launch(vec![file]);
    p.dispatch(Action::Stop);
    p.tick();
    assert!(!p.state().playing);
    assert!(p.session.is_none());
}

#[test]
fn repeated_skips_accumulate_and_stop_one_second_before_overshoot() {
    let tmp = tempfile::tempdir().unwrap();
    let media = tmp.path().join("skip.webm");
    fixture(&media, &RED.replace("d=8", "d=40"));
    let mut p = Player::create("skip", tmp.path().into(), vec![media.clone()]);
    wait_for(&mut p, |p| p.has_video() && p.times().1 > 39.);
    p.dispatch(Action::Pause);
    p.seek(5.);
    for expected in [20., 35., 39.] {
        p.dispatch(Action::Forward);
        assert_eq!(p.times().0, expected);
    }
    assert_eq!(Library::load(tmp.path()).list().positions[&media], 5);
    p.dispatch(Action::Step(false));
    wait_for(&mut p, |p| {
        p.session
            .as_ref()
            .unwrap()
            .shown_start
            .is_some_and(|t| (t - 39.).abs() < 0.02)
    });
    assert!(p.state.paused);
    assert!(
        !Library::load(tmp.path())
            .list()
            .positions
            .contains_key(&media)
    );
    p.dispatch(Action::Back);
    p.dispatch(Action::Seek(0.5));
    wait_for(&mut p, |p| {
        p.session
            .as_ref()
            .unwrap()
            .shown_start
            .is_some_and(|t| (t - 20.).abs() < 0.02)
    });
}

#[test]
fn manual_open_reports_a_bad_track_but_automatic_playback_skips_it() {
    let tmp = tempfile::tempdir().unwrap();
    let [a, bad, b] = ["a.webm", "bad.webm", "b.webm"].map(|file| tmp.path().join(file));
    fixture(&a, RED);
    std::fs::write(&bad, b"bad").unwrap();
    std::fs::copy(&a, &b).unwrap();
    let mut p = Player::create("bad_track", tmp.path().into(), vec![a, bad, b]);
    p.dispatch(Action::CycleOrder);
    wait_for(&mut p, |p| p.has_video());
    p.dispatch(Action::Next);
    wait_for(&mut p, |p| !p.state.playing);
    assert!(p.hint.as_ref().is_some_and(|(s, _)| s.contains("失败")));
    p.choose_file(0);
    wait_for(&mut p, |p| p.has_video());
    p.dispatch(Action::Seek(0.98));
    wait_for(&mut p, |p| p.has_video() && p.state.title == "b.webm");
}

#[test]
fn audio_only_keeps_playing_and_restores_video_and_preview() {
    let tmp = tempfile::tempdir().unwrap();
    let video = tmp.path().join("movie.webm");
    fixture(&video, RED);
    let mut p = Player::create("video_toggle", tmp.path().into(), vec![video]);
    wait_for(&mut p, |p| p.has_video() && p.times().1 >= 7.9);
    for _ in 0..2 {
        let start = p.times().0;
        p.pick(crate::menu::Choice::ToggleAudio);
        wait_for(&mut p, |p| p.times().0 > start + 0.2);
        assert!(!p.has_video() && !p.state.paused);
        p.pick(crate::menu::Choice::ToggleAudio);
        wait_for(&mut p, |p| p.has_video());
        assert!(p.times().0 > start && !p.state.paused);
    }
    p.dispatch(Action::Hover(0.25));
    wait_for(&mut p, |p| p.preview.image().is_some());
    let (second, pic) = p.preview.image().unwrap();
    assert_eq!(*second, 2);
    assert!(pic.bgra[2] > 210 && pic.bgra[0] < 40);
}

#[test]
fn audio_only_accepts_external_subtitles_and_restores_the_paused_frame() {
    let tmp = tempfile::tempdir().unwrap();
    let media = tmp.path().join("movie.webm");
    let sub = tmp.path().join("other.srt");
    fixture(&media, RED);
    std::fs::write(media.with_extension("srt"), "time --> invalid").unwrap();
    std::fs::write(&sub, "1\n00:00:00,000 --> 00:00:05,000\nHello\n").unwrap();
    let mut p = Player::create("audio_only", tmp.path().into(), vec![media]);
    wait_for(&mut p, |p| p.has_video());
    assert!(p.subtitle_files.is_empty());
    p.dispatch(Action::Pause);
    p.pick(crate::menu::Choice::ToggleAudio);
    assert!(!p.has_video());
    assert!(p.session.as_ref().unwrap().picture.is_none());
    p.dispatch(Action::DropFiles(vec![sub.clone()]));
    wait_for(&mut p, |p| {
        p.source_has_video() && p.session.as_ref().unwrap().has_text()
    });
    assert_eq!(p.subtitle_files, [sub]);
    p.pick(crate::menu::Choice::ToggleAudio);
    wait_for(&mut p, |p| p.has_video());
    assert!(p.state.paused);
}

#[test]
fn pending_rewind_wins_over_end_of_stream() {
    let tmp = tempfile::tempdir().unwrap();
    let media = tmp.path().join("rewind.webm");
    fixture(&media, &RED.replace("d=8", "d=40"));
    let mut p = Player::create("rewind", tmp.path().into(), vec![media]);
    wait_for(&mut p, |p| p.has_video() && p.times().1 > 39.);
    p.seek(39.);
    p.dispatch(Action::Back);
    p.event(Event::End);
    wait_for(&mut p, |p| {
        p.session
            .as_ref()
            .and_then(|s| s.shown_start)
            .is_some_and(|t| (24.0..25.0).contains(&t))
    });
    assert!(p.state().playing && !p.state().paused);
}

#[cfg(unix)]
#[test]
fn full_launch_queue_rejects_the_forwarding_instance() {
    use std::{
        io::{Read, Write},
        os::unix::net::UnixStream,
    };
    let tmp = tempfile::tempdir().unwrap();
    let mut p = Player::create("full_queue", tmp.path().into(), vec![]);
    p.dispatch(Action::Help);
    p.pending_launch_bytes = 32 * 1024 * 1024;
    let mut client = UnixStream::connect(tmp.path().join("open.sock")).unwrap();
    client.write_all(br#"["/next.webm"]"#).unwrap();
    client.shutdown(std::net::Shutdown::Write).unwrap();
    p.tick();
    let mut ack = [1];
    client.read_exact(&mut ack).unwrap();
    assert_eq!(ack, [0]);
    assert!(p.pending_launches.is_empty());
}

#[test]
fn yuv_survives_redraw_overlay_audio_mode_and_renderer_fallback() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("red.webm");
    fixture(&file, RED);
    let mut player = Player::with_options(
        "planes",
        tmp.path().into(),
        vec![file],
        Options {
            yuv: true,
            ..Default::default()
        },
    );
    wait_for(&mut player, |p| p.has_video() && p.times().1 > 0.);
    player.resize(320, 240);
    let (held, overlay) = player.take_yuv_frame().unwrap();
    assert!(overlay.is_none());
    assert_eq!(held.size(), [160, 90]);
    assert_eq!(held.uv_scale(), [1., 4. / 3.]);
    assert_eq!(held.planes().len(), 3);
    let bg = held.background().unwrap();
    assert_eq!(bg.size(), [32, 32]);
    assert!(bg.as_ref()[2] > 140 && bg.as_ref()[0] < 10);
    assert!(player.frame().is_none());
    player.dispatch(Action::Info);
    let (video, info) = player.take_yuv_frame().unwrap();
    assert!(video.same_image(&held));
    let info = info.unwrap();
    assert_eq!(info.viewport, [320, 240]);
    assert_eq!(info.origin, [10, 10]);
    assert_eq!(info.width, 300);
    assert!(info.height <= 220);
    assert_eq!(&info.premultiplied_rgba[..4], &[0, 0, 0, 195]);
    assert!(
        info.premultiplied_rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|rgb| rgb[0] > 220)
    );
    assert!(player.frame().is_none());
    player.dispatch(Action::Info);
    assert!(player.take_yuv_frame().unwrap().1.is_none());
    player.dispatch(Action::Scrub(0.5));
    let preview = player.take_yuv_frame().unwrap().1.unwrap();
    assert!(preview.origin[0] < 160 && preview.origin[0] + preview.width > 160);
    assert!(preview.origin[1] + preview.height <= 240);
    player.dispatch(Action::CancelSeek);
    assert!(player.take_yuv_frame().unwrap().1.is_none());
    player.dispatch(Action::Fullscreen);
    player.dispatch(Action::Volume(32));
    let volume = player.take_yuv_frame().unwrap().1.unwrap();
    assert_eq!(volume.origin, [16, 16]);
    assert!(
        volume
            .premultiplied_rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|&[r, g, b, a]| a == 224 && r < g && g < b && b < 29)
    );
    player.dispatch(Action::ExitFullscreen);
    assert!(player.take_yuv_frame().unwrap().1.is_none());
    player.dispatch(Action::Menu);
    assert!(player.take_yuv_frame().is_none());
    assert!(player.frame().is_some());
    player.dispatch(Action::Key("Escape".into()));
    player.pick(crate::menu::Choice::ToggleAudio);
    assert!(player.take_yuv_frame().is_none());
    player.pick(crate::menu::Choice::ToggleAudio);
    wait_for(&mut player, |p| p.plain_video().is_some());
    assert!(player.take_yuv_frame().is_some());
    for (fit, scale) in [
        (1, [1., 1.]),
        (2, [1., 4. / 3.]),
        (3, [1., 1.7625]),
        (4, [0.75, 1.]),
        (5, [1., 1.]),
    ] {
        player.fit = fit;
        player.invalidate_frame();
        let (frame, _) = player.take_yuv_frame().unwrap();
        assert_eq!(frame.uv_scale(), scale);
        assert_eq!(frame.background().is_some(), matches!(fit, 2 | 3));
    }
    player.disable_yuv();
    assert!(player.take_yuv_frame().is_none());
    let frame = player.frame().unwrap();
    let center = frame.rgba.len() / 2;
    assert!(frame.rgba[center] > 210 && frame.rgba[center + 2] < 40);
    player.stop();
    assert!(held.planes()[1].data[0] < 110 && held.planes()[2].data[0] > 220);
}

#[test]
fn ffmpeg_playback_seeks_both_streams_and_steps_bidirectionally() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("同步.webm");
    fixture(&path, "av");
    let mut p = Player::with_options(
        "ffmpeg",
        dir.path().into(),
        vec![path],
        Options {
            yuv: true,
            ..Default::default()
        },
    );
    p.dispatch(Action::Pause);
    wait_for(&mut p, |p| {
        p.session
            .as_ref()
            .is_some_and(|s| s.ready && s.picture.is_some())
    });
    let s = p.session.as_ref().unwrap();
    assert!(s.paused);
    assert_eq!(s.audio_count(), 1);
    assert_eq!(s.details.rate, Some(48000));
    assert_eq!(s.details.video, "VP8");
    assert_eq!(s.details.container, "Matroska");
    assert_eq!(s.details.decoder, "FFmpeg 软件解码");
    assert!(s.details.color.ends_with("yuv420p"));
    assert!(p.take_yuv_frame().is_some());
    for (t, white) in [
        (3.15, true),
        (4.25, false),
        (0.25, false),
        (0.999999, true),
        (1., false),
    ] {
        p.seek(t);
        wait_for(&mut p, |p| {
            p.session.as_ref().unwrap().shown_start.is_some()
        });
        let s = p.session.as_ref().unwrap();
        assert!(s.paused);
        assert!(
            (s.position - t).abs() < 0.002,
            "目标 {t}，实际 {}",
            s.position
        );
        assert_eq!(s.picture.as_ref().unwrap().bgra[0] > 128, white, "定位 {t}");
    }
    p.dispatch(Action::Step(true));
    wait_for(&mut p, |p| {
        p.session
            .as_ref()
            .unwrap()
            .shown_start
            .is_some_and(|t| t > 1.05)
    });
    p.dispatch(Action::Step(false));
    wait_for(&mut p, |p| {
        p.session
            .as_ref()
            .unwrap()
            .shown_start
            .is_some_and(|t| (t - 1.).abs() < 0.002)
    });
    let s = p.session.as_mut().unwrap();
    assert!(s.paused && (s.position - 1.).abs() < 0.01);
    assert!(!s.retry_software(&p.lib, &p.opts).unwrap());
}

#[test]
fn ffmpeg_route_preserves_chapters_and_external_subtitles() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("chapter.mkv");
    fixture(&file, "chapters");
    let next = tmp.path().join("simple.webm");
    fixture(&next, RED);
    let mut p = Player::with_options(
        "ffmpeg_chapters",
        tmp.path().into(),
        vec![file, next],
        Options {
            ..Default::default()
        },
    );
    wait_for(&mut p, |p| {
        p.session
            .as_ref()
            .is_some_and(|s| s.ready && !s.chapters.is_empty())
    });
    assert_eq!(
        p.session.as_ref().unwrap().details.decoder,
        "FFmpeg 软件解码"
    );
    p.dispatch(Action::Next);
    wait_for(&mut p, |p| {
        p.session
            .as_ref()
            .is_some_and(|s| s.ready && s.picture.is_some())
    });
    assert_eq!(
        p.session.as_ref().unwrap().details.decoder,
        "FFmpeg 软件解码"
    );
    let sub = tmp.path().join("external.srt");
    std::fs::write(&sub, "1\n00:00:00,000 --> 00:00:04,000\nTest\n\n").unwrap();
    p.reload(Some(sub));
    wait_for(&mut p, |p| {
        p.session.as_ref().is_some_and(|s| s.ready && s.has_text())
    });
    assert_eq!(
        p.session.as_ref().unwrap().details.decoder,
        "FFmpeg 软件解码"
    );
}
