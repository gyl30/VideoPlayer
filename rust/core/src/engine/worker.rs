//! 跳出缓冲范围时替换结果队列。丢弃旧接收端会唤醒正在等待空间的线程，旧帧不可能进入新队列。
use super::{Picture, Pixels, yuv::Yuv};
use crossbeam_channel::{self as channel, Receiver, Sender};
use player_ffmpeg::playback::{Image, Timed, Video};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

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
const CAPACITY: usize = 3;
type Frame = Result<Timed<Picture>, String>;
type Request = (u64, Sender<Frame>);
pub(super) struct VideoQueue {
    requests: Sender<Request>,
    frames: Receiver<Frame>,
    pub next: Option<Timed<Picture>>,
    pub eof: bool,
    _thread: Thread,
}
impl VideoQueue {
    pub fn new(mut video: Video) -> Self {
        let (requests, rx) = channel::unbounded::<Request>();
        let (out, frames) = channel::bounded(CAPACITY);
        let thread = Thread::spawn(move || {
            let mut tx = out;
            loop {
                let item = video.read().map(|opt| {
                    opt.map(|frame| {
                        let pixels = match frame.data {
                            Image::Yuv(planes) => {
                                Pixels::Yuv(Arc::new(Yuv::new(planes, video.format)))
                            }
                            Image::Bgra(p) => Pixels::Owned(p),
                        };
                        let mut picture = Picture {
                            width: video.format.width as i32,
                            height: video.format.height as i32,
                            bgra: pixels,
                        };
                        picture.rotate(video.rotation);
                        Timed {
                            data: picture,
                            pts: frame.pts,
                            duration: frame.duration,
                        }
                    })
                });
                match item {
                    Ok(Some(frame)) => {
                        if tx.send(Ok(frame)).is_ok() {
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
            _thread: thread,
            requests,
            frames,
            next: None,
            eof: false,
        }
    }
    pub fn seek(&mut self, ns: u64) -> anyhow::Result<()> {
        for _ in 0..=self.frames.len() {
            if self.fill().is_err() {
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
        let (tx, rx) = channel::bounded(CAPACITY);
        self.frames = rx;
        self.next = None;
        self.eof = false;
        self.requests
            .send((ns, tx))
            .map_err(|_| anyhow::anyhow!("视频解码线程已退出"))
    }
    pub fn usage(&self) -> (u32, u32) {
        (self.frames.len() as u32, CAPACITY as u32)
    }
    pub fn fill(&mut self) -> Result<(), String> {
        if self.next.is_none() && !self.eof {
            match self.frames.try_recv() {
                Ok(frame) => self.next = Some(frame?),
                Err(channel::TryRecvError::Disconnected) => self.eof = true,
                Err(_) => {}
            }
        }
        Ok(())
    }
}
