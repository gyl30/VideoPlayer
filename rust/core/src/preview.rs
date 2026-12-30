use crate::{
    engine::{Options, Picture, Session},
    library::Library,
    view,
};
use std::{
    collections::VecDeque,
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
    time::{Duration, Instant},
};

enum WorkerState {
    Decoding(u64),
    IdleSince(Instant),
}

struct Worker {
    request: SyncSender<u64>,
    result: Receiver<Option<Picture>>,
    state: WorkerState,
}

impl Worker {
    fn start(path: &Path) -> Self {
        let path = path.to_owned();
        let (request, input) = mpsc::sync_channel(1);
        let (output, result) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let Ok(mut video) = Session::open(
                path,
                None,
                &Library::default(),
                &Options::default(),
                true,
                true,
            ) else {
                return;
            };
            while let Ok(second) = input.recv() {
                let image = video.thumbnail(second as f64).and_then(view::thumbnail);
                if output.send(image).is_err() {
                    break;
                }
            }
        });
        Self {
            request,
            result,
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
    worker: Option<Worker>,
    target: Option<u64>,
    cache: VecDeque<(u64, Picture)>,
}

impl Preview {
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
            .get_or_insert_with(|| Worker::start(path))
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
