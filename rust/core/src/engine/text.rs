use super::{Library, Picture, Pixels, Session, worker::Cancel};
use crate::native::*;
use player_ffmpeg::playback::subtitles::{self, Cue};
use std::{
    ptr,
    sync::{Arc, mpsc},
};

const HEADER: &str = "[Script Info]
ScriptType: v4.00+
PlayResX: 1280
PlayResY: 720
[V4+ Styles]
Format: Name,Fontname,Fontsize,PrimaryColour,SecondaryColour,OutlineColour,BackColour,Bold,Italic,Underline,StrikeOut,ScaleX,ScaleY,Spacing,Angle,BorderStyle,Outline,Shadow,Alignment,MarginL,MarginR,MarginV,Encoding
Style: Default,Sans,44,&H00FFFFFF,&H000000FF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,2,1,2,32,32,18,1
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
";

struct Renderer {
    lib: *mut ASS_Library,
    render: *mut ASS_Renderer,
    track: *mut ASS_Track,
}
impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: 仅在窗口线程使用，按创建的逆序释放各独占句柄。
        unsafe {
            if !self.track.is_null() {
                ass_free_track(self.track);
            }
            if !self.render.is_null() {
                ass_renderer_done(self.render);
            }
            ass_library_done(self.lib);
        }
    }
}
impl Renderer {
    fn new(mut document: Option<Vec<u8>>, header: Option<Vec<u8>>) -> Option<Self> {
        // SAFETY: 所有字符串在调用期间有效，libass 自行保存解析结果。
        unsafe {
            let lib = ass_library_init();
            if lib.is_null() {
                return None;
            }
            let mut r = Self {
                lib,
                render: ass_renderer_init(lib),
                track: ptr::null_mut(),
            };
            if r.render.is_null() {
                return None;
            }
            ass_set_fonts(
                r.render,
                ptr::null(),
                c"sans-serif".as_ptr(),
                1,
                ptr::null(),
                1,
            );
            r.track = if let Some(doc) = &mut document {
                ass_read_memory(lib, doc.as_mut_ptr().cast(), doc.len(), ptr::null_mut())
            } else {
                let t = ass_new_track(lib);
                let mut header = header.unwrap_or_else(|| HEADER.as_bytes().to_vec());
                if !t.is_null() {
                    ass_process_codec_private(t, header.as_mut_ptr().cast(), header.len() as i32);
                }
                t
            };
            (!r.track.is_null()).then_some(r)
        }
    }
    fn add(&mut self, cue: &mut Cue) {
        for line in &mut cue.text {
            // SAFETY: FFmpeg 返回一条有长度的 ASS 事件，libass 在调用中解析并复制。
            unsafe {
                ass_process_chunk(
                    self.track,
                    line.as_mut_ptr().cast(),
                    line.len() as i32,
                    cue.start,
                    cue.end.saturating_sub(cue.start).clamp(1, 86400000),
                );
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Subtitles {
    renderer: Option<Renderer>,
    rx: Option<mpsc::Receiver<Cue>>,
    _cancel: Cancel,
    thread: super::worker::Thread,
    pictures: std::collections::VecDeque<Cue>,
    // 预读只覆盖短时间窗口，独立字幕流不能在暂停时扫描整部影片。
    from_ms: i64,
    ahead_ms: i64,
    bytes: usize,
    last: Option<(usize, i64, i32)>,
}
impl Subtitles {
    pub fn load(session: &Session, index: i32) -> Self {
        let mut state = Self::default();
        let (path, index) = if session.external_index() == Some(index) {
            let path = session.sub.as_ref().unwrap().path();
            if matches!(crate::library::extension(path).as_str(), "ass" | "ssa") {
                if let Ok(data) = std::fs::read(path) {
                    state.renderer = Renderer::new(Some(data), None);
                }
                return state;
            }
            (path.to_owned(), 0)
        } else {
            (session.path.clone(), index as usize)
        };
        let from_ms = if session
            .external_index()
            .is_some_and(|i| i == session.text_index)
        {
            0
        } else {
            ((session.position * 1000.) as i64 - 30_000).max(0)
        };
        state.from_ms = from_ms;
        state.ahead_ms = from_ms;
        let (tx, rx) = mpsc::sync_channel(2);
        state.rx = Some(rx);
        let stop = state._cancel.0.clone();
        state.thread = super::worker::Thread::spawn(move || {
            if let Err(e) = subtitles::read(&path, index, stop, from_ms, |cue| tx.send(cue).is_ok())
            {
                eprintln!("字幕读取失败 {e}");
            }
        });
        state
    }
    fn poll(&mut self, ms: i64) {
        while self.pictures.front().is_some_and(|p| p.end < ms - 15_000) {
            let old = self.pictures.pop_front().unwrap();
            self.from_ms = self.from_ms.max(old.end);
            self.bytes = self
                .bytes
                .saturating_sub(old.images.iter().map(|i| i.pixels.len() * 4).sum::<usize>() + 128);
        }

        let Some(rx) = &self.rx else {
            return;
        };
        for _ in 0..64 {
            if self.ahead_ms > ms + 15_000 {
                break;
            }
            let Ok(mut cue) = rx.try_recv() else { break };
            self.ahead_ms = cue.start;
            self.bytes = self.bytes.saturating_add(
                cue.images.iter().map(|i| i.pixels.len() * 4).sum::<usize>()
                    + cue.text.iter().map(Vec::len).sum::<usize>()
                    + 128,
            );
            if self.bytes > 128 * 1024 * 1024 {
                self.rx = None;
                break;
            }
            if !cue.text.is_empty() {
                if self.renderer.is_none() {
                    self.renderer = Renderer::new(None, cue.header.take());
                }
                if let Some(renderer) = &mut self.renderer {
                    renderer.add(&mut cue);
                }
            } else {
                if let Some(prev) = self.pictures.back_mut() {
                    prev.end = prev.end.min(cue.start);
                }
                self.pictures.push_back(cue);
            }
            self.last = None;
        }
    }
}

fn blend(pic: &mut Picture, x: i32, y: i32, color: [u8; 4]) {
    if x < 0 || y < 0 || x >= pic.width || y >= pic.height {
        return;
    }
    let Pixels::Owned(ref mut pixels) = pic.bgra else {
        return;
    };
    let i = ((y * pic.width + x) * 4) as usize;
    let alpha = u32::from(color[3]);
    for (p, c) in pixels[i..i + 3].iter_mut().zip(color) {
        *p = ((u32::from(*p) * (255 - alpha) + u32::from(c) * alpha + 127) / 255) as u8;
    }
}
impl Session {
    pub fn layout_text(
        &mut self,
        viewport: (f64, f64),
        display: (f64, f64),
        covered: f64,
        delay: i32,
        lib: &Library,
    ) -> bool {
        let now = ((self.position * 1000.).round() as i64 - i64::from(delay)).max(0);
        if self.text.rx.is_some()
            && (now < self.text.from_ms
                || (self.external_index() != Some(self.text_index)
                    && now > self.text.ahead_ms + 60_000))
        {
            self.text = Subtitles::load(self, self.text_index);
        }
        let Some(original) = &self.original else {
            return false;
        };
        self.text.poll(now);
        let ms = if lib.hide_subs {
            -1
        } else {
            (self.position * 1000.).round() as i64 - i64::from(delay)
        };
        let (width, height) = (original.width, original.height);
        let pad = (((display.1 - viewport.1) * 0.5 + covered).max(0.) / display.1 * height as f64)
            .round()
            .clamp(0., height as f64) as i32;
        let key = (Arc::as_ptr(original) as usize, ms, pad);
        if self.text.last == Some(key) {
            return false;
        }
        self.text.last = Some(key);
        let mut output = None;
        let mut canvas = || Picture {
            width,
            height,
            bgra: Pixels::Owned(original.bgra.to_vec()),
        };
        if ms >= 0
            && let Some(renderer) = &self.text.renderer
        {
            // SAFETY: ASS_Image 链表仅在下一次渲染前有效，按实际行宽读取，最后一行不读取填充。
            unsafe {
                ass_set_frame_size(renderer.render, width, height);
                let mut node =
                    ass_render_frame(renderer.render, renderer.track, ms, ptr::null_mut());
                while let Some(img) = node.as_ref() {
                    if img.w > 0 && img.h > 0 && img.stride >= img.w && !img.bitmap.is_null() {
                        let target = output.get_or_insert_with(&mut canvas);
                        let [r, g, b, a] = img.color.to_be_bytes();
                        let offset = if img.dst_y > height / 2 { pad } else { 0 };
                        for y in 0..img.h {
                            let row = std::slice::from_raw_parts(
                                img.bitmap.add(y as usize * img.stride as usize),
                                img.w as usize,
                            );
                            for (x, &mask) in row.iter().enumerate() {
                                let alpha = (u16::from(mask) * u16::from(255 - a) / 255) as u8;
                                if alpha > 0 {
                                    blend(
                                        target,
                                        img.dst_x + x as i32,
                                        img.dst_y + y - offset,
                                        [b, g, r, alpha],
                                    );
                                }
                            }
                        }
                    }
                    node = img.next;
                }
            }
        }
        if ms >= 0
            && let Some(cue) = self
                .text
                .pictures
                .iter()
                .rev()
                .find(|c| c.start <= ms && ms < c.end)
        {
            for img in &cue.images {
                let target = output.get_or_insert_with(&mut canvas);
                let y0 = img.y.min(height - pad - img.height as i32);
                for (i, &c) in img.pixels.iter().enumerate() {
                    blend(
                        target,
                        img.x + (i % img.width) as i32,
                        y0 + (i / img.width) as i32,
                        c,
                    );
                }
            }
        }
        let changed = output.is_some()
            || self
                .picture
                .as_ref()
                .is_some_and(|p| !Arc::ptr_eq(p, original));
        self.picture = Some(output.map_or_else(|| original.clone(), Arc::new));
        changed
    }
}
