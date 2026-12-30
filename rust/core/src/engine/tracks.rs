use super::Session;

use std::path::Path;

fn language(code: &str) -> (&str, &str) {
    match code {
        "chi" | "zho" | "zh" => ("chi", "中文"),
        "eng" | "en" => ("eng", "英语"),
        "jpn" | "ja" => ("jpn", "日语"),
        "kor" | "ko" => ("kor", "韩语"),
        "fre" | "fra" | "fr" => ("fre", "法语"),
        "ger" | "deu" | "de" => ("ger", "德语"),
        "spa" | "es" => ("spa", "西班牙语"),
        "por" | "pt" => ("por", "葡萄牙语"),
        "ita" | "it" => ("ita", "意大利语"),
        "rus" | "ru" => ("rus", "俄语"),
        "ara" | "ar" => ("ara", "阿拉伯语"),
        "tha" | "th" => ("tha", "泰语"),
        "vie" | "vi" => ("vie", "越南语"),
        "und" => ("", ""),
        _ => (code, code),
    }
}

#[derive(Clone)]
pub(crate) struct TrackLabel {
    pub language: String,
    pub name: String,
}

impl TrackLabel {
    pub fn external(media: &Path, path: &Path) -> Self {
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        let stem = media.file_stem().unwrap_or_default().to_string_lossy();
        let suffix = file
            .strip_prefix(stem.as_ref())
            .and_then(|s| s.strip_prefix('.'));
        let code = suffix
            .and_then(|s| s.split_once('.'))
            .map_or("", |(code, _)| code);
        Self {
            language: language(&code.to_lowercase()).0.to_owned(),
            name: suffix.unwrap_or(&file).to_owned(),
        }
    }

    pub fn preference(&self, lang: &str, name: &str) -> u8 {
        if !name.is_empty() && self.name == name {
            2
        } else if !self.language.is_empty() && self.language == language(&lang.to_lowercase()).0 {
            1
        } else {
            0
        }
    }
}

pub(crate) struct Track {
    pub index: i32,
    pub label: TrackLabel,
    pub description: String,
}

impl Session {
    pub fn external_index(&self) -> Option<i32> {
        self.sub.as_ref().map(|_| self.media.subtitles.len() as i32)
    }
    pub fn has_text(&self) -> bool {
        self.sub.is_some() || !self.media.subtitles.is_empty()
    }
    pub fn audio_count(&self) -> i32 {
        self.media.audio.len() as i32
    }
    pub fn can_shift_audio(&self) -> bool {
        self.has_video() && self.audio_count() > 0
    }
    pub fn tracks(&self, kind: &str) -> Vec<Track> {
        let list = if kind == "audio" {
            &self.media.audio
        } else {
            &self.media.subtitles
        };
        list.iter()
            .enumerate()
            .map(|(number, t)| {
                let index = number as i32;
                let (code, language) = language(&t.language);
                let title = &t.title;
                let name = format!("{language} {title}").trim().to_owned();
                let mut description = if name.is_empty() {
                    let prefix = if kind == "audio" { "音轨" } else { "字幕" };
                    format!("{prefix} {}", number + 1)
                } else {
                    name.clone()
                };
                if kind == "audio" {
                    let codec = &t.codec;
                    if let Some(channels) = t.channels {
                        description.push_str(&format!("（{codec} · {channels} 声道）"));
                    }
                }
                Track {
                    index,
                    label: TrackLabel {
                        language: code.to_owned(),
                        name,
                    },
                    description,
                }
            })
            .collect()
    }

    pub(super) fn preferred_track(&self, kind: &str, lang: &str, name: &str) -> Option<i32> {
        let mut score = 0;
        let mut selected = None;
        if kind == "text"
            && let Some(sub) = &self.sub
        {
            let label = TrackLabel::external(&self.path, &sub.original);
            selected = self.external_index();
            if label.language.is_empty() {
                return selected;
            }
            score = label.preference(lang, name);
        }
        if !name.is_empty() || !lang.is_empty() {
            for track in self.tracks(kind) {
                let rank = track.label.preference(lang, name);
                if rank > score {
                    score = rank;
                    selected = Some(track.index);
                }
            }
        }
        selected
    }
}
