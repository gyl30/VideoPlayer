mod ass;
pub(crate) mod placement;
use anyhow::{Result, ensure};
use encoding_rs::{Encoding, GB18030, UTF_8};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const MAX_BYTES: u64 = 20 * 1024 * 1024;

fn contains_srt_cue(text: &str) -> bool {
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        if let Some((a, b)) = line.split_once("-->")
            && let Some(start) = ass::timestamp(a)
            && let Some(end) = b.split_whitespace().next().and_then(ass::timestamp)
            && end > start
            && lines.peek().is_some_and(|line| !line.trim().is_empty())
        {
            return true;
        }
    }
    false
}

/// 播放管道异步读取字幕，临时文件必须保留到会话结束。
pub struct ExternalSubtitle {
    pub original: PathBuf,
    normalized: Option<NamedTempFile>,
}
impl ExternalSubtitle {
    fn decode(original: &Path) -> Result<(String, bool)> {
        let mut bytes = vec![];
        File::open(original)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= MAX_BYTES, "字幕文件超过 20 MiB");
        let (encoding, skip) = Encoding::for_bom(&bytes).unwrap_or_else(|| {
            if str::from_utf8(&bytes).is_ok() {
                (UTF_8, 0)
            } else {
                (GB18030, 0)
            }
        });
        let text = encoding
            .decode_without_bom_handling_and_without_replacement(&bytes[skip..])
            .unwrap_or_else(|| {
                let (text, _) = GB18030.decode_without_bom_handling(&bytes);
                text.replace('\u{fffd}', "?").into()
            });
        ensure!(!text.contains('\0'), "字幕格式无效");
        let normalize = encoding != UTF_8 || skip != 0 || text.len() <= 128;
        Ok((text.into_owned(), normalize))
    }

    pub fn valid(path: &Path) -> bool {
        let Ok((text, _)) = Self::decode(path) else {
            return false;
        };
        match crate::library::extension(path).as_str() {
            "ass" | "ssa" => ass::has_dialogue(&text),
            "srt" => contains_srt_cue(&text),
            _ => false,
        }
    }

    pub fn open(original: PathBuf) -> Result<Self> {
        let (text, normalize) = Self::decode(&original)?;
        let ext = crate::library::extension(&original);
        if matches!(ext.as_str(), "ass" | "ssa") {
            return Ok(Self {
                original,
                normalized: Some(ass::mux(&text, &ext)?),
            });
        }
        ensure!(ext == "srt" && contains_srt_cue(&text), "字幕格式无效");
        // GStreamer 1.20 的 typefind 要读取超过 128 字节才能识别短 SRT。
        let normalized = if normalize {
            let mut file = tempfile::Builder::new()
                .suffix(&format!(".{ext}"))
                .tempfile()?;
            file.write_all(text.as_bytes())?;
            if text.len() <= 128 {
                file.write_all(&[b'\n'; 129])?;
            }
            Some(file)
        } else {
            None
        };
        Ok(Self {
            original,
            normalized,
        })
    }
    pub fn path(&self) -> &Path {
        self.normalized
            .as_ref()
            .map_or(&self.original, |f| f.path())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_legacy_subtitles_without_modifying_originals() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("test.srt");
        let text = "1\n00:00:01,000 --> 00:00:02,000\n中文\n";
        for bytes in [
            GB18030.encode(text).0.into_owned(),
            text.as_bytes().to_vec(),
            std::iter::once(0xfeff)
                .chain(text.encode_utf16())
                .flat_map(u16::to_le_bytes)
                .collect(),
        ] {
            std::fs::write(&source, &bytes).unwrap();
            let sub = ExternalSubtitle::open(source.clone()).unwrap();
            let temp = sub.path().to_owned();
            let parsed = std::fs::read_to_string(&temp).unwrap();
            assert!(parsed.starts_with(text) && parsed.len() > 128);
            drop(sub);
            assert!(!temp.exists());
            assert_eq!(bytes, std::fs::read(&source).unwrap());
        }
        std::fs::write(&source, b"1\n00:00:01,000 --> 00:00:02,000\na\xffb\n").unwrap();
        let sub = ExternalSubtitle::open(source.clone()).unwrap();
        assert!(std::fs::read_to_string(sub.path()).unwrap().contains("a?b"));
        for invalid in [
            "invalid",
            "time --> time\ntext",
            "00:00:01,000 --> 00:00:02,000\n\n",
        ] {
            std::fs::write(&source, invalid).unwrap();
            assert!(ExternalSubtitle::open(source.clone()).is_err());
        }
    }
}
