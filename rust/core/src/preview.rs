use crate::{
    engine::{Options, Picture, Pixels, Session},
    library::Library,
    view,
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};

enum WorkerState {
    Decoding(u64),
    IdleSince(Instant),
}

type Wake = Arc<dyn Fn() + Send + Sync>;

struct Worker {
    request: SyncSender<u64>,
    result: Receiver<Option<Picture>>,
    state: WorkerState,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

fn decode(
    path: PathBuf,
    input: Receiver<u64>,
    stop: Arc<AtomicBool>,
    publish: impl Fn(Option<Picture>) -> Option<()>,
) -> Option<()> {
    let trace = std::env::var_os("VP_PREVIEW_TRACE").is_some();
    let mut requests = input.into_iter().peekable();
    let bounds = (view::PREVIEW_WIDTH as u32, view::PREVIEW_HEIGHT as u32);
    if let Ok(mut reader) = player_ffmpeg::ThumbnailReader::open(&path, bounds, stop.clone()) {
        while let Some(&second) = requests.peek() {
            let Ok(frame) = reader.read(second) else {
                break;
            };
            if trace {
                eprintln!("preview ffmpeg {second}");
            }
            requests.next();
            publish(Some(Picture {
                width: frame.width as i32,
                height: frame.height as i32,
                bgra: Pixels::Owned(frame.bgra),
            }))?;
        }
    }
    // 退出上面的作用域先释放 FFmpeg，再用原管道重试尚未交付的请求。
    requests.peek()?;
    if stop.load(Ordering::Relaxed) {
        return None;
    }
    let mut video = Session::open(
        path,
        None,
        &Library::default(),
        &Options::default(),
        true,
        true,
    )
    .ok()?;
    for second in requests {
        let image = video.thumbnail(second as f64).and_then(view::thumbnail);
        if trace && image.is_some() {
            eprintln!("preview gstreamer {second}");
        }
        publish(image)?;
    }
    Some(())
}

impl Worker {
    fn start(path: &Path, wake: Option<Wake>) -> Self {
        let path = path.to_owned();
        let (request, input) = mpsc::sync_channel(1);
        let (output, result) = mpsc::sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        std::thread::spawn(move || {
            let publish = |image| {
                output.send(image).ok()?;
                if let Some(wake) = &wake {
                    wake();
                }
                Some(())
            };
            decode(path, input, stop, publish);
        });
        Self {
            request,
            result,
            cancelled,
            state: WorkerState::IdleSince(Instant::now()),
        }
    }

    fn request(&mut self, second: u64) {
        if matches!(self.state, WorkerState::IdleSince(_)) && self.request.try_send(second).is_ok()
        {
            self.state = WorkerState::Decoding(second);
        }
    }
}

#[derive(Default)]
pub struct Preview {
    pub fraction: Option<f64>,
    pub backdrop: Option<view::Backdrop>,
    wake: Option<Wake>,
    worker: Option<Worker>,
    target: Option<u64>,
    cache: VecDeque<(u64, Picture)>,
}

impl crate::Player {
    pub fn on_preview_ready(&mut self, wake: impl Fn() + Send + Sync + 'static) {
        self.preview.wake = Some(Arc::new(wake));
    }

    pub fn poll_preview(&mut self) -> bool {
        let changed = self.preview.poll();
        self.dirty |= changed;
        changed
    }
}

impl Preview {
    pub fn reset(&mut self) {
        *self = Self {
            wake: self.wake.take(),
            ..Self::default()
        };
    }

    pub fn clear(&mut self) {
        self.fraction = None;
        self.backdrop = None;
        self.target = None;
    }

    pub fn image(&self) -> Option<&(u64, Picture)> {
        let second = self.target?;
        self.cache.iter().find(|(t, _)| *t == second)
    }

    pub fn request(&mut self, path: &Path, t: f64) {
        let second = t.round() as u64;
        if self.target.replace(second) == Some(second) || self.image().is_some() {
            return;
        }
        self.worker
            .get_or_insert_with(|| Worker::start(path, self.wake.clone()))
            .request(second);
    }

    pub fn poll(&mut self) -> bool {
        let Some(worker) = &mut self.worker else {
            return false;
        };
        let decoded = match worker.state {
            WorkerState::Decoding(second) => second,
            WorkerState::IdleSince(start) => {
                if start.elapsed() >= Duration::from_millis(500) {
                    self.worker = None;
                }
                return false;
            }
        };
        let image = match worker.result.try_recv() {
            Ok(image) => image,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.worker = None;
                return false;
            }
        };
        worker.state = WorkerState::IdleSince(Instant::now());
        let Some(second) = self.target else {
            return false;
        };
        if decoded == second {
            if let Some(image) = image {
                self.cache.push_front((second, image));
                self.cache.truncate(8);
                return true;
            }
        } else if !self.cache.iter().any(|(t, _)| *t == second) {
            worker.request(second);
        }
        false
    }
}
