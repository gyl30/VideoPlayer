pub(super) fn timestamp(text: &str) -> Option<u64> {
    let mut fields = text.trim().split(':');
    let hours: u32 = fields.next()?.parse().ok()?;
    let mins: u32 = fields.next()?.parse().ok()?;
    let (seconds, fraction) = fields.next()?.split_once(['.', ','])?;
    let secs: u32 = seconds.parse().ok()?;
    if fields.next().is_some() || hours > 99 || mins >= 60 || secs >= 60 || fraction.len() > 3 {
        return None;
    }
    let ms = fraction.parse::<u32>().ok()? * 10_u32.pow(3 - fraction.len() as u32);
    Some(u64::from(((hours * 60 + mins) * 60 + secs) * 1000 + ms))
}

fn dialogue(line: &str) -> Option<()> {
    let (kind, content) = line.trim().split_once(':')?;
    if !kind.eq_ignore_ascii_case("Dialogue") {
        return None;
    }
    // 前三列是图层、开始与结束。保留余下各列及正文中的逗号和样式标记。
    let mut fields = content.splitn(4, ',');
    fields.next()?;
    let start = timestamp(fields.next()?)?;
    let end = timestamp(fields.next()?)?;
    let rest = fields.next()?;
    if end <= start || rest.splitn(7, ',').nth(6)?.is_empty() {
        return None;
    }
    Some(())
}

pub(super) fn has_dialogue(text: &str) -> bool {
    let mut lines = text.lines();
    lines.any(|line| line.trim().eq_ignore_ascii_case("[Events]"))
        && lines
            .take_while(|line| !line.trim_start().starts_with('['))
            .any(|line| dialogue(line).is_some())
}

#[cfg(test)]
mod tests {
    use crate::{Action, Player};

    use std::{
        path::Path,
        time::{Duration, Instant},
    };

    fn video(path: &Path) {
        assert!(
            std::process::Command::new("ffmpeg")
                .args([
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=red:s=320x180:r=15:d=6",
                    "-c:v",
                    "libvpx",
                    "-threads",
                    "1",
                    "-deadline",
                    "realtime"
                ])
                .arg(path)
                .status()
                .unwrap()
                .success()
        );
    }

    fn expect_overlay(p: &mut Player, green: bool) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            p.tick();
            if let Some(pic) = p.session.as_ref().and_then(|s| s.picture.as_ref()) {
                let pixel = |x: usize, y: usize| &pic.bgra[(y * 320 + x) * 4..][..3];
                let [_, g, r] = *pixel(60, 30) else {
                    unreachable!()
                };
                if (green && g > 200 && r < 60) || (!green && r > 200 && g < 60) {
                    assert!(pixel(160, 80)[2] > 200);
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("预期绿色字幕可见={green}，实际播放状态 {:?}", p.state());
    }

    #[test]
    fn external_subtitle_style_position_and_seek() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("film.webm");
        video(&path);
        let ass = r"[Script Info]
ScriptType: v4.00+
PlayResX: 320
PlayResY: 180
[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,DejaVu Sans,32,&H0000FF00,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,0,0,7,0,0,0,1
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:03.00,0:00:04.00,Default,,0,0,0,,later
Dialogue: 0,0:00:00.00,0:00:02.00,Default,,0,0,0,,{\pos(30,20)\p1}m 0 0 l 80 0 80 30 0 30
";
        let ssa = r"[Script Info]
ScriptType: v4.00
PlayResX: 320
PlayResY: 180
[V4 Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, TertiaryColour, BackColour, Bold, Italic, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, AlphaLevel, Encoding
Style: Default,DejaVu Sans,32,65280,255,0,0,0,0,1,0,0,5,0,0,0,0,1
[Events]
Format: Marked, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: Marked=0,0:00:00.00,0:00:02.00,Default,,0,0,0,,{\pos(30,20)\p1}m 0 0 l 80 0 80 30 0 30
";
        for (ext, text) in [("ass", ass), ("ssa", ssa)] {
            let source = path.with_extension(ext);
            std::fs::write(&source, text).unwrap();
            let mut player =
                Player::create("subtitle_style", dir.path().into(), vec![path.clone()]);
            expect_overlay(&mut player, true);
            player.dispatch(Action::Seek(0.8));
            expect_overlay(&mut player, false);
            player.dispatch(Action::Seek(0.1));
            expect_overlay(&mut player, true);
            let temp = player
                .session
                .as_ref()
                .unwrap()
                .sub
                .as_ref()
                .unwrap()
                .path()
                .to_owned();
            assert!(temp.is_file());
            drop(player);
            assert!(!temp.exists());
            assert_eq!(std::fs::read_to_string(&source).unwrap(), text);
            std::fs::remove_file(source).unwrap();
        }
    }
}
