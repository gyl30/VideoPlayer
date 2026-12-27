use crate::{
    engine::{Options, Picture, Session},
    library::Library,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
};

type Request = (PathBuf, u64);
struct Worker {
    request: Sender<Request>,
    result: Receiver<(Request, Picture)>,
}
impl Worker {
    fn start() -> Self {
        let (request, input) = mpsc::channel::<Request>();
        let (output, result) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut video: Option<Session> = None;
            while let Ok(mut req) = input.recv() {
                if let Some(latest) = input.try_iter().last() {
                    req = latest
                }
                if video.as_ref().is_none_or(|s| s.path != req.0) {
                    video = Session::open(
                        req.0.clone(),
                        None,
                        &Library::default(),
                        &Options::default(),
                        true,
                        true,
                    )
                    .ok();
                }
                if let Some(pic) = video.as_mut().and_then(|v| v.thumbnail(req.1 as f64))
                    && output.send((req, pic)).is_err()
                {
                    break;
                }
            }
        });
        Self { request, result }
    }
}
#[derive(Default)]
pub struct Preview {
    pub fraction: Option<f64>,
    worker: Option<Worker>,
    target: Option<Request>,
    pub image: Option<(u64, Picture)>,
}
impl Preview {
    pub fn clear(&mut self) {
        *self = Self::default()
    }
    pub fn request(&mut self, path: &Path, t: f64) {
        let second = t.round() as u64;
        if self
            .target
            .as_ref()
            .is_some_and(|(file, time)| file == path && *time == second)
        {
            return;
        }
        let target = (path.to_owned(), second);
        self.image = None;
        let worker = self.worker.get_or_insert_with(Worker::start);
        let _ = worker.request.send(target.clone());
        self.target = Some(target);
    }
    pub fn poll(&mut self) -> bool {
        if let Some(w) = &self.worker
            && let Ok((target, pic)) = w.result.try_recv()
            && Some(&target) == self.target.as_ref()
        {
            self.image = Some((target.1, pic));
            return true;
        }
        false
    }
}
