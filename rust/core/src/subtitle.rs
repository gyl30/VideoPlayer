mod ass;
pub(crate) mod placement;
use anyhow::{Context, Result, ensure};
use encoding_rs::{Encoding, GB18030, UTF_8};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const MAX_BYTES: u64 = 20 * 1024 * 1024;

/// 播放管道异步读取字幕，临时文件必须保留到会话结束。
pub struct ExternalSubtitle {
    pub original: PathBuf,
    normalized: Option<NamedTempFile>,
}
impl ExternalSubtitle {
    pub fn open(original: PathBuf) -> Result<Self> {
        let mut bytes = vec![];
        File::open(&original)?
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
            .context("字幕编码无效")?;
        let ext = crate::library::extension(&original);
        ensure!(!text.contains('\0'), "字幕格式无效");
        if matches!(ext.as_str(), "ass" | "ssa") {
            return Ok(Self {
                original,
                normalized: Some(ass::mux(&text, &ext)?),
            });
        }
        ensure!(
            matches!(ext.as_str(), "srt" | "vtt") && text.contains("-->"),
            "字幕格式无效"
        );
        // GStreamer 1.20 的 typefind 要读取超过 128 字节才能识别短 SRT。
        let normalized = if encoding != UTF_8 || skip != 0 || text.len() <= 128 {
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
        std::fs::write(&source, b"invalid").unwrap();
        assert!(ExternalSubtitle::open(source).is_err());
    }
}
