use crate::{
    engine::{Options, Picture, Session},
    library::Library,
    view,
};
use std::{
    collections::VecDeque,
    path::Path,
    sync::mpsc::{self, Receiver, SyncSender},
};

struct Worker {
    request: SyncSender<u64>,
    result: Receiver<Option<Picture>>,
    decoding: Option<u64>,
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
            decoding: None,
        }
    }

    fn request(&mut self, second: u64) {
        if self.decoding.is_none() && self.request.try_send(second).is_ok() {
            self.decoding = Some(second);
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
        if self.worker.as_ref().is_some_and(|w| w.decoding.is_none()) {
            self.worker = None;
        }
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
        let missing = self.image().is_none();
        let Some(worker) = &mut self.worker else {
            return false;
        };
        let image = match worker.result.try_recv() {
            Ok(image) => image,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.worker = None;
                return false;
            }
        };
        let decoded = worker.decoding.take();
        let Some(second) = self.target else {
            self.worker = None;
            return false;
        };
        if decoded == Some(second) {
            if let Some(image) = image {
                self.cache.push_front((second, image));
                self.cache.truncate(8);
                return true;
            }
        } else if missing {
            worker.request(second);
        }
        false
    }
}
