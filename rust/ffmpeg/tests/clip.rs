use player_ffmpeg::{ThumbnailReader, frame_times};
use std::{path::PathBuf, sync::Arc};

#[test]
#[ignore = "由 scripts/test-rust-ffmpeg.sh 生成含 B 帧的样片"]
fn reordered_frames_and_end_of_stream() {
    let path = PathBuf::from(std::env::var_os("VP_FFMPEG_TEST_VIDEO").unwrap());
    let mut reader = ThumbnailReader::open(&path, (208, 117), Arc::default()).unwrap();
    for second in [2, 0, 1, 2] {
        let frame = reader.read(second).unwrap();
        assert_eq!((frame.width, frame.height), (208, 117));
        let [blue, _, red, alpha] = frame.bgra.as_chunks::<4>().0[0];
        assert_eq!(alpha, 255);
        if second == 0 {
            assert!(red > 220 && blue < 30);
        } else {
            assert!(blue > 220 && red < 30);
        }
    }
    drop(reader);

    let times = frame_times(&path, 0., 3., Arc::default()).unwrap();
    assert_eq!(times.len(), 31);
    assert_eq!(times[30], f64::INFINITY);
    for (n, time) in times[..30].iter().enumerate() {
        assert!((time - n as f64 / 10.).abs() < 0.000_01);
    }
    let middle = frame_times(&path, 1.2, 1.60001, Arc::default()).unwrap();
    assert!(middle[0] <= 1.2);
    assert!((middle.last().unwrap() - 1.7).abs() < 0.000_01);
}

#[test]
#[ignore = "由 scripts/test-rust-ffmpeg.sh 生成含 B 帧和 AAC 音轨的样片"]
fn playback_keeps_frame_ownership_and_seeks_both_streams() {
    use player_ffmpeg::playback::{Audio, Image, Playback, Video};
    fn luma(frame: &Image) -> u8 {
        let Image::Yuv(data) = frame else {
            panic!("要求 YUV 输出")
        };
        data.planes()[0].as_ref()[0]
    }
    use std::sync::atomic::{AtomicBool, Ordering};
    let path = PathBuf::from(std::env::var_os("VP_FFMPEG_TEST_VIDEO").unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let mut playback = Playback::open(&path, stop.clone(), false).unwrap();
    let video = playback.video.as_mut().unwrap();
    let mut audio = Audio::open(&path, stop.clone(), 0, 1.).unwrap();
    assert_eq!(audio.format.channels, 2);
    assert_eq!(audio.format.rate, 48000);
    let first = video.read().unwrap().unwrap();
    assert_eq!(first.pts, 0);
    let red = luma(&first.data);
    for n in 1..30 {
        let frame = video.read().unwrap().unwrap();
        assert_eq!(frame.pts, n * 100_000_000);
        assert_eq!(frame.duration, 100_000_000);
        assert_eq!(luma(&frame.data) == red, n < 10);
    }
    assert!(video.read().unwrap().is_none());
    for target in [2_255_000_000, 999_999_000, 1_000_000_000, 0, 1_112_000_000] {
        video.seek(target).unwrap();
        audio.seek(target).unwrap();
        let frame = video.read().unwrap().unwrap();
        assert!(frame.pts <= target && target < frame.pts + frame.duration);
        assert_eq!(luma(&frame.data) == red, target < 1_000_000_000);
        let mut preview = Video::seek_preview(&path, stop.clone(), target).unwrap();
        let exact = preview.read().unwrap().unwrap();
        assert_eq!(exact.pts, frame.pts);
        assert_eq!(exact.duration, frame.duration);
        assert_eq!(luma(&exact.data), luma(&frame.data));
        let samples = audio.read().unwrap().unwrap();
        assert!(
            (target..=target + 21_000).contains(&samples.pts),
            "定位 {target} 实际 {}",
            samples.pts
        );
        assert_eq!(samples.data.len() % 2, 0);
        assert!(samples.data.iter().any(|value| value.abs() > 0.001));
    }
    stop.store(true, Ordering::Relaxed);
    assert!(audio.read().is_err());
    assert!(video.read().is_err());
    drop(playback);
    assert_eq!(luma(&first.data), red);
}

#[test]
#[ignore = "由 scripts/test-rust-ffmpeg.sh 生成含 B 帧的 H.264 样片"]
fn native_decoder_seeks_across_a_scene_change() {
    use player_ffmpeg::playback::{Image, Playback};

    let path = PathBuf::from(std::env::var_os("VP_FFMPEG_H264").unwrap());
    let mut video = Playback::open(&path, Arc::default(), true)
        .unwrap()
        .video
        .unwrap();
    println!(
        "{} H.264 hardware={} pixel={}",
        std::env::consts::OS,
        video.hardware,
        video.pixel
    );
    if std::env::var_os("VP_REQUIRE_HARDWARE").is_some() {
        assert!(video.hardware, "未使用硬件解码器");
    }
    for target in [1_250_000_000, 999_999_999, 1_000_000_000, 0] {
        video.seek(target).unwrap();
        let frame = video.read().unwrap().unwrap();
        assert!(frame.pts <= target && target < frame.pts + frame.duration);
        let Image::Yuv(data) = frame.data else {
            panic!("要求 YUV 输出")
        };
        let luma = data.planes()[0].as_ref()[0];
        if target < 1_000_000_000 {
            assert!(luma < 30);
        } else {
            assert!(luma > 220);
        }
    }
}

#[test]
#[ignore = "由 scripts/test-rust-ffmpeg.sh 生成长 GOP 变帧率样片"]
fn seek_preview_preserves_b_frames_and_long_intervals() {
    use player_ffmpeg::playback::{Image, Playback, Video};
    let path = PathBuf::from(std::env::var_os("VP_FFMPEG_VFR").unwrap());
    let mut full = Playback::open(&path, Arc::default(), false)
        .unwrap()
        .video
        .unwrap();
    let read = |video: &mut Video| {
        let frame = video.read().unwrap()?;
        let Image::Yuv(yuv) = frame.data else {
            panic!("要求 YUV 输出")
        };
        Some((
            frame.pts,
            frame.duration,
            yuv.planes()[0].frame_bgra().unwrap(),
        ))
    };
    let frames: Vec<_> = std::iter::from_fn(|| read(&mut full)).collect();
    assert_eq!(frames.len(), 90);
    assert!(frames[33].1 > 1_000_000_000);
    for target in [
        0,
        935_000_000,
        1_980_000_000,
        frames[34].0 - 1,
        frames[34].0,
        3_095_000_000,
        frames[89].0,
    ] {
        let mut preview = Video::seek_preview(&path, Arc::default(), target).unwrap();
        let first = frames.partition_point(|frame| frame.0 <= target) - 1;
        for expected in frames[first..].iter().take(8) {
            let actual = read(&mut preview).unwrap();
            assert_eq!((actual.0, actual.1), (expected.0, expected.1));
            assert!(
                actual.2 == expected.2,
                "预览像素与顺序解码不同，时间戳 {}",
                expected.0
            );
        }
        preview.seek(0).unwrap();
        assert!(read(&mut preview).unwrap() == frames[0]);
    }
}

#[test]
fn subtitle_chunks_keep_the_style_and_text_separate_from_timing() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/captions.srt");
    let mut cues = Vec::new();
    player_ffmpeg::playback::subtitles::read(&path, 0, Arc::default(), 0, |cue| {
        cues.push(cue);
        true
    })
    .unwrap();
    assert_eq!(cues.len(), 2);
    for (cue, text) in cues.iter().zip(["First, second", "Next"]) {
        let event = std::str::from_utf8(&cue.text[0]).unwrap();
        let fields: Vec<_> = event.splitn(9, ',').collect();
        assert_eq!(fields[2], "Default", "{event}");
        assert_eq!(fields[8], text);
    }
    assert_eq!(cues[0].end - cues[0].start, 1250);
    assert_eq!(cues[1].start - cues[0].start, 1500);
}
