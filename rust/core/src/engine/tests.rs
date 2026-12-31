use super::*;
use crate::{Action, Player};
use anyhow::Context;
#[test]
fn display_orientation_preserves_pixels() {
    let mut picture = Picture {
        width: 3,
        height: 2,
        bgra: Pixels::Owned((0..6).flat_map(|x| [x, 0, 0, 255]).collect()),
    };
    let original = picture.bgra.to_vec();
    picture.rotate(90);
    assert_eq!((picture.width, picture.height), (2, 3));
    assert_eq!(
        picture.bgra.iter().step_by(4).copied().collect::<Vec<_>>(),
        [3, 0, 4, 1, 5, 2]
    );
    picture.rotate(270);
    assert_eq!(&*picture.bgra, original);
}
#[test]
#[ignore = "需要 VP_HW_VIDEO 和可用的硬件解码器"]
fn hardware_then_software() {
    let dir = tempfile::tempdir().unwrap();
    let path = std::env::var_os("VP_HW_VIDEO").unwrap().into();
    let mut library = crate::library::Library::default();
    assert!(!library.hardware);
    library.hardware = true;
    library.save(dir.path()).unwrap();
    let mut p = Player::create("decoder_check", dir.path().into(), vec![path]);
    let wait = |p: &mut Player, hardware: bool| {
        let start = std::time::Instant::now();
        loop {
            p.tick();
            let s = p.session.as_ref().unwrap();
            if s.ready
                && let Some(pic) = &s.picture
                && s.hardware == hardware
            {
                eprintln!(
                    "decoder={} frame={}x{} position={}",
                    s.details.decoder, pic.width, pic.height, s.position
                );
                break;
            }
            assert!(start.elapsed().as_secs() < 10, "{:?}", s.details);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    wait(&mut p, true);
    let session = p.session.as_mut().unwrap();
    let multi_audio = session.tracks("audio").len() > 1;
    if multi_audio {
        session.request_track("audio", 1);
    }
    p.dispatch(Action::Toggle);
    p.dispatch(Action::Seek(0.5));
    p.tick();
    if multi_audio {
        assert_eq!(p.session.as_ref().unwrap().selected("audio"), 1);
    }
    let (before, duration) = p.times();
    assert!(duration > 0. && (before - duration / 2.).abs() < 0.1);
    // 模拟硬解器在播放中报告错误。后续会话仍须真实解码同一文件。
    p.event(Event::Error {
        hardware: true,
        message: "模拟硬件解码中断".into(),
    });
    wait(&mut p, false);
    assert!(p.state().paused && p.lib.hardware);
    if multi_audio {
        assert_eq!(p.session.as_ref().unwrap().selected("audio"), 1);
    }
    assert!((p.times().0 - before).abs() < 0.1);
    assert!(
        !p.session
            .as_mut()
            .unwrap()
            .retry_software(&p.lib, &p.opts)
            .unwrap()
    );
}
#[test]
#[ignore = "需要 VP_BENCH_VIDEO 和 VP_BENCH_FRAMES，详见 docs/rust-player.md"]
fn decode_and_render() -> Result<()> {
    use std::{
        env,
        hash::{DefaultHasher, Hasher},
        time::Instant,
    };
    let dir = tempfile::tempdir()?;
    let mut player = crate::Player::create("benchmark", dir.path().into(), vec![]);
    let expected = env::var("VP_BENCH_FRAMES")?.parse::<usize>()?;
    if let Ok(size) = env::var("VP_BENCH_SIZE") {
        let (w, h) = size.split_once('x').context("尺寸应为 宽x高")?;
        let size = (w.parse()?, h.parse()?);
        player.resize(size.0, size.1);
        ensure!(player.size == size, "输出尺寸超出播放器范围");
    }
    let verify = env::var_os("VP_BENCH_VERIFY").is_some();
    let audio_only = env::var_os("VP_BENCH_AUDIO_ONLY").is_some();
    ensure!(!audio_only || !verify, "仅音频模式没有可校验的输出画面");
    player.opts.audio_only = audio_only;
    player.lib.hardware = env::var_os("VP_BENCH_HARDWARE").is_some();
    let mut hash = DefaultHasher::new();
    let mut frames = 0;
    let start = Instant::now();
    let path = PathBuf::from(env::var_os("VP_BENCH_VIDEO").context("缺少测试视频")?);
    let mut session = Session::open(path, None, &player.lib, &player.opts, true)?;
    let playback = session
        .opening
        .take()
        .unwrap()
        .recv_timeout(Duration::from_secs(15))??;
    let video = playback.video.as_ref().context("缺少视频轨")?;
    ensure!(
        video.hardware == player.lib.hardware,
        "实际解码器与指定模式不符"
    );
    println!(
        "decoder={} hardware={} format={}",
        video.codec, video.hardware, video.pixel
    );
    session.install(playback);
    session.ready = true;
    let mut queue = session.video.take().unwrap();
    player.session = Some(session);
    loop {
        ensure!(start.elapsed() < Duration::from_secs(60), "解码超时");
        queue.fill(true).map_err(anyhow::Error::msg)?;
        if let Some(frame) = queue.next.take() {
            frames += 1;
            if !audio_only {
                player.session.as_mut().unwrap().picture = Some(Arc::new(frame.data));
                let output = crate::view::draw(&mut player)?;
                if verify {
                    hash.write(&output.rgba);
                }
                std::hint::black_box(output);
            }
        } else if queue.eof {
            break;
        } else {
            std::thread::sleep(Duration::from_micros(100));
        }
    }
    ensure!(
        frames == expected && frames > 0,
        "得到 {frames} 帧，期望 {expected} 帧"
    );
    println!(
        "frames={frames} ms={} verify={verify} hash={:x}",
        start.elapsed().as_millis(),
        hash.finish()
    );
    Ok(())
}

#[test]
#[ignore = "需要 VP_HW_VIDEO 指定至少 90 帧的 CUDA NV12 视频及支持互操作的构建"]
fn retained_cuda_frames_survive_decoder_shutdown() {
    use player_ffmpeg::playback::Image;
    use std::collections::VecDeque;

    let path = PathBuf::from(std::env::var_os("VP_HW_VIDEO").unwrap());
    let capacity = worker::RETAINED_FRAMES;
    let mut video = Playback::open_with_textures(&path, Arc::default(), true, capacity)
        .unwrap()
        .video
        .unwrap();
    let mut frames = VecDeque::new();
    for _ in 0..90 {
        if frames.len() == capacity {
            frames.pop_front();
        }
        let frame = video.read().unwrap().unwrap();
        let Image::Yuv(data) = frame.data else {
            panic!("要求 CUDA NV12 输出")
        };
        assert!(data.native());
        frames.push_back((frame.pts, data));
    }
    drop(video);

    // 模拟保存截图时已关闭播放器，按同一时间戳对照普通硬解下载的像素。
    let (pts, data) = frames.pop_back().unwrap();
    drop(frames);
    let actual = data.planes();
    assert_eq!(actual.len(), 2);
    assert!(std::ptr::eq(actual, data.planes()));
    let mut reference = Playback::open(&path, Arc::default(), true)
        .unwrap()
        .video
        .unwrap();
    assert!(reference.hardware);
    reference.seek(pts).unwrap();
    let frame = reference.read().unwrap().unwrap();
    assert_eq!(frame.pts, pts);
    let Image::Yuv(expected) = frame.data else {
        panic!("要求硬解 NV12 输出")
    };
    assert_eq!(
        actual[0].frame_bgra().unwrap(),
        expected.planes()[0].frame_bgra().unwrap()
    );
}
