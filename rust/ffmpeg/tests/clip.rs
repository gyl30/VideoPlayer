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
