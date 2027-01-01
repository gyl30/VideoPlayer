//! 跳出缓冲范围时替换结果队列。丢弃旧接收端会唤醒正在等待空间的线程，旧帧不可能进入新队列。
use super::{Picture, Pixels, yuv::Yuv};
use crossbeam_channel::{self as channel, Receiver, Sender};
use player_ffmpeg::playback::{Image, Timed, Video};
use preview::{PreviewSource, SeekPreview};
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

mod preview;

#[derive(Default)]
pub(super) struct Cancel(pub Arc<AtomicBool>);
impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

// 必须声明在取消令牌和通道之后。先断开收发端，再等待线程释放解码器和显卡上下文。
#[derive(Default)]
pub(super) struct Thread(Option<std::thread::JoinHandle<()>>);
impl Thread {
    pub fn spawn(f: impl FnOnce() + Send + 'static) -> Self {
        Self(Some(std::thread::spawn(f)))
    }
}
impl Drop for Thread {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            let _ = handle.join();
        }
    }
}
const HOST_CAPACITY: usize = 3;
// 跳转时旧画面可能仍持有整个 CUDA 解码池，新池需要同时分配。
const DEVICE_CAPACITY: usize = 1;
// 队列之外，发送端、next、当前画面、渲染器和截图任务可分别持有一个设备帧。
pub(super) const RETAINED_FRAMES: usize = DEVICE_CAPACITY + 5;
type Frame = Result<Timed<Picture>, String>;
type Request = (u64, Sender<Frame>);

fn read_picture(video: &mut Video) -> Result<Option<Timed<Picture>>, player_ffmpeg::Error> {
    let Some(frame) = video.read()? else {
        return Ok(None);
    };
    let mut picture = Picture {
        width: video.format.width as i32,
        height: video.format.height as i32,
        bgra: match frame.data {
            Image::Yuv(planes) => Pixels::Yuv(Arc::new(Yuv::new(planes, video.format))),
            Image::Bgra(p) => Pixels::Owned(p),
        },
    };
    picture.rotate(video.rotation);
    Ok(Some(Timed {
        data: picture,
        pts: frame.pts,
        duration: frame.duration,
    }))
}

pub(super) struct VideoQueue {
    preview_source: Option<PreviewSource>,
    preview: Option<SeekPreview>,
    requests: Sender<Request>,
    frames: Receiver<Frame>,
    pub next: Option<Timed<Picture>>,
    pub eof: bool,
    _thread: Thread,
}
impl VideoQueue {
    pub fn new(mut video: Video, path: &Path, mut wake: Option<super::Wake>) -> Self {
        let preview_source = PreviewSource::new(&video, path, wake.clone());
        let (requests, rx) = channel::unbounded::<Request>();
        let capacity = if video.device_output() {
            DEVICE_CAPACITY
        } else {
            HOST_CAPACITY
        };
        let (out, frames) = channel::bounded(capacity);
        let thread = Thread::spawn(move || {
            let mut tx = out;
            loop {
                let item = read_picture(&mut video);
                match item {
                    Ok(Some(frame)) => {
                        if tx.send(Ok(frame)).is_ok() {
                            if let Some(wake) = wake.take() {
                                wake();
                            }
                            continue;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e.to_string()));
                    }
                    Ok(None) => {}
                }
                drop(tx);
                let Ok(mut request) = rx.recv() else { break };
                while let Ok(newer) = rx.try_recv() {
                    request = newer;
                }
                let (target, sender) = request;
                tx = sender;
                if let Err(e) = video.seek(target) {
                    let _ = tx.send(Err(e.to_string()));
                }
            }
        });
        Self {
            preview_source,
            preview: None,
            _thread: thread,
            requests,
            frames,
            next: None,
            eof: false,
        }
    }
    pub fn scrub(&mut self, target: Option<u64>, position: u64, now: std::time::Instant) {
        if let Some(source) = &mut self.preview_source {
            source.scrub(target, position, now);
        }
    }
    pub fn seek(
        &mut self,
        ns: u64,
        paused: bool,
        previous: Option<Arc<Picture>>,
    ) -> anyhow::Result<()> {
        for _ in 0..=self.frames.len() {
            if self.fill(true).is_err() {
                break;
            }
            let Some(frame) = &self.next else { break };
            if ns < frame.pts {
                break;
            }
            if ns - frame.pts < frame.duration {
                return Ok(());
            }
            self.next = None;
        }
        let (tx, rx) = channel::bounded(self.capacity());
        self.preview = None;
        self.frames = rx;
        self.next = None;
        self.eof = false;
        self.requests
            .send((ns, tx))
            .map_err(|_| anyhow::anyhow!("视频解码线程已退出"))?;
        if paused && let Some(source) = &mut self.preview_source {
            self.preview = source.start(ns, previous);
        }
        Ok(())
    }
    pub fn showing_preview(&self) -> bool {
        self.preview.as_ref().is_some_and(|p| p.through.is_some())
    }

    fn capacity(&self) -> usize {
        self.frames.capacity().expect("视频队列必须有界")
    }
    pub fn usage(&self) -> (u32, u32) {
        (self.frames.len() as u32, self.capacity() as u32)
    }
    pub fn fill(&mut self, allow_preview: bool) -> Result<(), String> {
        while self.next.is_none() && !self.eof {
            match self.frames.try_recv() {
                Ok(frame) => {
                    let frame = frame?;
                    // 主解码器独立定位。追上最后一个预览时间戳时结束辅助解码，避免重复出帧。
                    let through = self.preview.as_ref().and_then(|p| p.through);
                    if through.is_some_and(|pts| frame.pts < pts) {
                        continue;
                    }
                    self.preview = None;
                    if through.is_some() && std::env::var_os("VP_VIDEO_TRACE").is_some() {
                        eprintln!("FFmpeg seek handoff hardware {}", frame.pts);
                    }
                    if through == Some(frame.pts) {
                        continue;
                    }
                    self.next = Some(frame);
                }
                Err(channel::TryRecvError::Disconnected) => {
                    self.eof = true;
                    self.preview = None;
                }
                Err(channel::TryRecvError::Empty) => {
                    if allow_preview {
                        self.next = self.preview.as_mut().and_then(SeekPreview::try_next);
                    }
                    break;
                }
            }
        }
        Ok(())
    }
}
