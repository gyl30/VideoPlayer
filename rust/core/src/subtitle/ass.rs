//! assrender 接受带时间戳的 Matroska 字幕包。直接把 ASS 文件交给
//! playbin 时，GStreamer 1.20 只会传递未定时的原始字节。
use anyhow::{Context, Result, ensure};
use gst::{ClockTime, prelude::*};
use tempfile::NamedTempFile;

struct Event {
    start: ClockTime,
    duration: ClockTime,
    data: Vec<u8>,
}

pub(super) fn timestamp(text: &str) -> Option<ClockTime> {
    let mut fields = text.trim().split(':');
    let hours: u32 = fields.next()?.parse().ok()?;
    let mins: u32 = fields.next()?.parse().ok()?;
    let (seconds, fraction) = fields.next()?.split_once(['.', ','])?;
    let secs: u32 = seconds.parse().ok()?;
    if fields.next().is_some() || hours > 99 || mins >= 60 || secs >= 60 || fraction.len() > 3 {
        return None;
    }
    let ms = fraction.parse::<u32>().ok()? * 10_u32.pow(3 - fraction.len() as u32);
    Some(ClockTime::from_mseconds(u64::from(
        ((hours * 60 + mins) * 60 + secs) * 1000 + ms,
    )))
}

fn dialogue(line: &str, order: usize) -> Option<Event> {
    let (kind, content) = line.trim().split_once(':')?;
    if !kind.eq_ignore_ascii_case("Dialogue") {
        return None;
    }
    // 前三列是图层、开始与结束。保留余下各列及正文中的逗号和样式标记。
    let mut fields = content.splitn(4, ',');
    let layer = fields.next()?.trim().parse::<i32>().unwrap_or(0);
    let start = timestamp(fields.next()?)?;
    let end = timestamp(fields.next()?)?;
    let rest = fields.next()?;
    if end <= start || rest.splitn(7, ',').nth(6)?.is_empty() {
        return None;
    }
    Some(Event {
        start,
        duration: end - start,
        data: format!("{order},{layer},{rest}").into_bytes(),
    })
}

pub(super) fn has_dialogue(text: &str) -> bool {
    let mut lines = text.lines();
    lines.any(|line| line.trim().eq_ignore_ascii_case("[Events]"))
        && lines
            .take_while(|line| !line.trim_start().starts_with('['))
            .any(|line| dialogue(line, 0).is_some())
}

pub(super) fn mux(text: &str, ext: &str) -> Result<NamedTempFile> {
    gst::init()?;
    let mut lines = text.split_inclusive('\n');
    let mut header = String::new();
    for line in lines.by_ref() {
        header.push_str(line);
        if line.trim().eq_ignore_ascii_case("[Events]") {
            break;
        }
    }
    let mut events = Vec::new();
    for line in lines.take_while(|line| !line.trim_start().starts_with('[')) {
        if let Some(event) = dialogue(line, events.len()) {
            events.push(event);
        } else if events.is_empty() && line.trim_start().starts_with("Format:") {
            header.push_str(line);
        }
    }
    ensure!(!events.is_empty(), "没有可用的字幕事件");
    events.sort_by_key(|e| e.start);
    let mut events = events.into_iter();

    let output = tempfile::Builder::new().suffix(".mks").tempfile()?;
    let pipeline = gst::parse::launch(
        "appsrc name=src format=time ! mux.subtitle_0 matroskamux name=mux ! filesink name=file",
    )?
    .downcast::<gst::Pipeline>()
    .ok()
    .context("缺少 Matroska 字幕封装管道")?;
    pipeline
        .by_name("file")
        .context("缺少字幕输出")?
        .set_property("location", output.path());
    let src = pipeline
        .by_name("src")
        .and_then(|s| s.downcast::<gst_app::AppSrc>().ok())
        .context("缺少 appsrc")?;
    let caps = gst::Caps::builder(format!("application/x-{ext}"))
        .field(
            "codec_data",
            gst::Buffer::from_mut_slice(header.into_bytes()),
        )
        .build();
    src.set_caps(Some(&caps));
    src.set_callbacks(
        gst_app::AppSrcCallbacks::builder()
            .need_data(move |src, _| {
                if let Some(event) = events.next() {
                    let mut buf = gst::Buffer::from_mut_slice(event.data);
                    buf.make_mut().set_pts(event.start);
                    buf.make_mut().set_duration(event.duration);
                    let _ = src.push_buffer(buf);
                } else {
                    let _ = src.end_of_stream();
                }
            })
            .build(),
    );

    let bus = pipeline.bus().context("缺少字幕管道总线")?;
    let result = pipeline.set_state(gst::State::Playing).map(|_| {
        bus.timed_pop_filtered(
            ClockTime::from_seconds(5),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        )
    });
    pipeline.set_state(gst::State::Null)?;
    let message = result?.context("字幕封装超时")?;
    if let gst::MessageView::Error(error) = message.view() {
        anyhow::bail!("字幕封装失败，{}", error.error())
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use crate::{Action, Player};
    use gst::prelude::*;
    use std::{
        path::Path,
        time::{Duration, Instant},
    };

    fn video(path: &Path) {
        let pipeline = gst::parse::launch(
            "videotestsrc num-buffers=90 pattern=red ! video/x-raw,width=320,height=180,framerate=15/1 ! vp8enc deadline=1 ! webmmux ! filesink name=file",
        ).unwrap().downcast::<gst::Pipeline>().unwrap();
        pipeline
            .by_name("file")
            .unwrap()
            .set_property("location", path);
        pipeline.set_state(gst::State::Playing).unwrap();
        let result = pipeline.bus().unwrap().timed_pop_filtered(
            gst::ClockTime::from_seconds(5),
            &[gst::MessageType::Eos, gst::MessageType::Error],
        );
        pipeline.set_state(gst::State::Null).unwrap();
        assert_eq!(result.unwrap().type_(), gst::MessageType::Eos);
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
        gst::init().unwrap();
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
