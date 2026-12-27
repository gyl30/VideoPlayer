pub(crate) fn shorten_dates(data: &mut [u8], elapsed: u16) -> Option<()> {
    let mut seq = usize::from(word(data, 2)?);
    let mut dates = Vec::new();
    loop {
        let date = word(data, seq)?.saturating_sub(elapsed);
        let next = usize::from(word(data, seq + 2)?);
        dates.push((seq, date));
        if seq < 4 || next < seq || (next != seq && next < seq + 4) {
            return None;
        }
        if next == seq {
            break;
        }
        seq = next;
    }
    for (at, date) in dates {
        data[at..at + 2].copy_from_slice(&date.to_be_bytes());
    }
    Some(())
}

pub(crate) fn dialogue(data: &str, header: &str, fraction: f32) -> Option<Vec<u8>> {
    let mut fields = data.splitn(9, ',').collect::<Vec<_>>();
    let [_, _, style, _, _, _, margin, "", text] = fields.as_slice() else {
        return None;
    };
    if text.contains(r"\pos(") || text.contains(r"\move(") {
        return None;
    }
    let alignment = text.split('\\').skip(1).find_map(|tag| {
        let digits = tag.strip_prefix("an").or_else(|| tag.strip_prefix('a'))?;
        digits
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse::<u8>()
            .ok()
    });
    let mut resolution = 288u16;
    let mut format = None;
    for line in header.lines() {
        let Some((kind, rest)) = line.split_once(':') else {
            continue;
        };
        if kind.trim().eq_ignore_ascii_case("PlayResY") {
            resolution = rest.trim().parse().ok()?;
        } else if kind.trim().eq_ignore_ascii_case("Format") {
            format = Some(rest);
        } else if kind.trim().eq_ignore_ascii_case("Style") {
            let mut values = rest.split(',').map(str::trim);
            if !values.next()?.eq_ignore_ascii_case(style.trim()) {
                continue;
            }
            let mut original = margin.trim().parse::<u16>().ok()?;
            for (name, value) in format?.split(',').skip(1).zip(values) {
                match name.trim() {
                    "Alignment"
                        if !matches!(alignment.or_else(|| value.parse().ok()), Some(1..=3)) =>
                    {
                        return None;
                    }
                    "MarginV" if original == 0 => original = value.parse().ok()?,
                    _ => {}
                }
            }
            let shifted = original
                .saturating_add((fraction * f32::from(resolution)).ceil() as u16)
                .to_string();
            fields[6] = &shifted;
            return Some(fields.join(",").into_bytes());
        }
    }
    None
}

fn word(data: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        data.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct Bounds {
    pub width: u16,
    pub height: u16,
    pub top: f32,
    pub bottom: f32,
}

impl Bounds {
    fn shift(self, top: u16, bottom: u16, canvas: u16, center: i32) -> Option<i32> {
        if bottom <= top || bottom > canvas {
            return None;
        }
        let height = if self.height == 0 {
            canvas
        } else {
            self.height
        };
        let min = (f32::from(height) * self.top).ceil() as i32;
        let max = (f32::from(height) * (1. - self.bottom)).floor() as i32;
        let delta = center
            .min(max - i32::from(bottom))
            .max(min - i32::from(top));
        (delta != 0).then_some(delta)
    }
}

// 一组 PGS 显示段中的对象和窗口必须整体移动，否则会被窗口裁剪。
pub(crate) fn pgs(data: &[u8], bounds: Bounds) -> Option<Vec<u8>> {
    let mut canvas = None;
    let mut objects = Vec::new();
    let mut windows = Vec::new();
    let mut heights = std::collections::HashMap::new();
    let mut pos = 0;
    loop {
        let kind = *data.get(pos)?;
        let size = usize::from(word(data, pos + 1)?);
        pos += 3;
        let segment = data.get(pos..pos + size)?;
        match kind {
            0x16 if canvas.is_none() => {
                canvas = Some((word(segment, 0)?, word(segment, 2)?));
                let mut i = 11;
                for _ in 0..*segment.get(10)? {
                    let id = word(segment, i)?;
                    let cropped = *segment.get(i + 3)? & 0x80 != 0;
                    let y = word(segment, i + 6)?;
                    let height = if cropped {
                        Some(word(segment, i + 14)?)
                    } else {
                        None
                    };
                    objects.push((id, y, pos + i + 6, height));
                    i += if cropped { 16 } else { 8 };
                    segment.get(..i)?;
                }
            }
            0x17 => {
                for i in 0..usize::from(*segment.first()?) {
                    let y = 4 + i * 9;
                    let start = word(segment, y)?;
                    let end = start.checked_add(word(segment, y + 4)?)?;
                    windows.push((pos + y, end, end - start));
                }
            }
            0x15 if *segment.get(3)? & 0x80 != 0 => {
                heights.insert(word(segment, 0)?, word(segment, 9)?);
            }
            0x80 => break,
            _ => {}
        }
        pos += size;
    }
    // 窗口可能覆盖整个画布，优先采用对象本身的高度。复用缓存图像时
    // 当前包没有 ODS，退回到显示窗口的下边缘。
    let mut top = u16::MAX;
    let mut bottom = 0;
    let window_end = windows.iter().map(|&(_, end, _)| end).max();
    for (id, y, _, cropped) in &objects {
        top = top.min(*y);
        bottom = bottom.max(match cropped.as_ref().or_else(|| heights.get(id)) {
            Some(h) => y.checked_add(*h)?,
            None => window_end?,
        });
    }
    let (width, height) = canvas?;
    let height = if height == 0 { bounds.height } else { height };
    let video = if bounds.height == 0 {
        height
    } else {
        bounds.height
    };
    let center = if height > 576 && width == bounds.width {
        (i32::from(video) - i32::from(height)) / 2
    } else {
        0
    };
    let delta = bounds.shift(top, bottom, height, center)?;
    let mut output = data.to_vec();
    for (_, y, at, _) in objects {
        let moved = u16::try_from(i32::from(y) + delta).ok()?;
        output[at..at + 2].copy_from_slice(&moved.to_be_bytes());
    }
    for (at, _, h) in windows {
        let y = i32::from(word(data, at)?) + delta;
        let moved = y.clamp(0, i32::from(video.saturating_sub(h))) as u16;
        output[at..at + 2].copy_from_slice(&moved.to_be_bytes());
    }
    Some(output)
}

pub(crate) fn dvd(data: &[u8], canvas: u16, bounds: Bounds) -> Option<Vec<u8>> {
    // SP_DCSQ 中 SET_DAREA 的两个纵坐标各占 12 位，末行包含在显示区域内。
    let mut seq = usize::from(word(data, 2)?);
    while seq >= 4 {
        let next = usize::from(word(data, seq + 2)?);
        let mut i = seq + 4;
        loop {
            match *data.get(i)? {
                0..=2 => i += 1,
                3 | 4 => i += 3,
                5 => {
                    let top = word(data, i + 4)? >> 4;
                    let last = word(data, i + 5)? & 0xfff;
                    let delta = bounds.shift(top, last + 1, canvas, 0)?;
                    let moved = |y: u16| {
                        u32::try_from(i32::from(y) + delta)
                            .ok()
                            .filter(|v| *v <= 0xfff)
                    };
                    let packed = (moved(top)? << 12) | moved(last)?;
                    let mut output = data.to_vec();
                    output[i + 4..i + 7].copy_from_slice(&packed.to_be_bytes()[1..]);
                    return Some(output);
                }
                6 => i += 5,
                0xff if next > i => break,
                _ => return None,
            }
        }
        seq = next;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn covered(bottom: f32) -> Bounds {
        Bounds {
            width: 720,
            height: 480,
            top: 0.,
            bottom,
        }
    }

    #[test]
    fn only_unpositioned_bottom_dialogue_moves() {
        let header =
            "PlayResY: 480\nFormat: Name, Alignment, MarginV\nStyle: D,2,12\nStyle: T,7,12";
        for line in [
            r"0,0,D,,0,0,0,,{\pos(30,20)}固定",
            r"0,0,D,,0,0,0,,{\move(0,0,1,2)}滚动",
            r"0,0,D,,0,0,0,,{\an8}上方",
            "0,0,T,,0,0,0,,标题",
        ] {
            assert_eq!(dialogue(line, header, 0.2), None);
        }
        let shifted = dialogue(r"0,0,D,,0,0,0,,{\an2}a,b", header, 0.2).unwrap();
        assert_eq!(shifted, br"0,0,D,,0,0,108,,{\an2}a,b");
    }

    #[test]
    fn pgs_uses_object_extent_with_full_canvas_window() {
        let packet = [
            0x16, 0, 19, 2, 208, 1, 224, 16, 0, 0, 128, 0, 0, 1, 0, 0, 0, 0, 0, 144, 1, 146, 0x17,
            0, 10, 1, 0, 0, 0, 0, 0, 2, 208, 1, 224, 0x15, 0, 11, 0, 0, 0, 192, 0, 0, 4, 0, 180, 0,
            64, 0x80, 0, 0,
        ];
        for n in 0..packet.len() {
            assert!(pgs(&packet[..n], covered(0.2)).is_none());
        }
        assert!(pgs(&packet, covered(0.01)).is_none());
        let mut expected = packet;
        expected[20..22].copy_from_slice(&320u16.to_be_bytes());
        assert_eq!(pgs(&packet, covered(0.2)).unwrap(), expected);
    }

    #[test]
    fn dvd_preserves_height_and_only_runs_for_the_remaining_time() {
        let packet = [
            0, 22, 0, 4, 0, 0, 0, 16, 5, 0, 0, 0, 0x19, 0x21, 0xd1, 0xff, 1, 7, 0, 16, 2, 0xff,
        ];
        for n in 0..15 {
            assert!(dvd(&packet[..n], 480, covered(0.2)).is_none());
        }
        for n in 0..20 {
            let mut truncated = packet[..n].to_vec();
            if n >= 6 {
                truncated[5] = 50;
            }
            let original = truncated.clone();
            assert!(shorten_dates(&mut truncated, 100).is_none());
            assert_eq!(truncated, original);
        }
        let mut out = dvd(&packet, 480, covered(0.2)).unwrap();
        assert_eq!(word(&out, 12).unwrap() >> 4, 320);
        assert_eq!(word(&out, 13).unwrap() & 0xfff, 383);
        shorten_dates(&mut out, 100).unwrap();
        assert_eq!(word(&out, 4), Some(0));
        assert_eq!(word(&out, 16), Some(163));
    }
}
