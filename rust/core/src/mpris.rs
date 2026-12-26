//! 会话总线只读状态快照，控制请求在窗口线程执行。
use crate::{Action, Player, WindowRequest, library::Order, player::SPEEDS};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
};
use zbus::{
    blocking::{Connection, connection::Builder},
    zvariant::{ObjectPath, OwnedObjectPath, Value},
};

const OBJECT: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const SAVER: &str = "org.freedesktop.ScreenSaver";

#[derive(Default, Clone, PartialEq)]
struct Snapshot {
    playing: bool,
    paused: bool,
    fullscreen: bool,
    video: bool,
    next: bool,
    previous: bool,
    volume: u32,
    rate: f64,
    order: Order,
    duration: i64,
    path: Option<PathBuf>,
}
impl Snapshot {
    fn id(&self) -> OwnedObjectPath {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let Some(p) = &self.path else {
            return OwnedObjectPath::try_from("/org/mpris/MediaPlayer2/TrackList/NoTrack").unwrap();
        };
        let mut hash = DefaultHasher::new();
        p.hash(&mut hash);
        OwnedObjectPath::try_from(format!("/VideoPlayer/track/{:x}", hash.finish())).unwrap()
    }
    fn meta(&self) -> HashMap<&'static str, Value<'static>> {
        let mut values =
            HashMap::from([("mpris:trackid", Value::from(ObjectPath::from(self.id())))]);
        if let Some(path) = &self.path {
            values.insert("mpris:length", self.duration.into());
            values.insert(
                "xesam:title",
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
                    .into(),
            );
            if let Ok(url) = url::Url::from_file_path(path) {
                values.insert("xesam:url", url.to_string().into());
            }
        }
        values
    }
    fn status(&self) -> &'static str {
        if !self.playing {
            "Stopped"
        } else if self.paused {
            "Paused"
        } else {
            "Playing"
        }
    }
    fn mode(&self) -> &'static str {
        match self.order {
            Order::All => "Playlist",
            Order::One => "Track",
            _ => "None",
        }
    }
}
pub enum Request {
    Window(WindowRequest),
    Action(Action),
    Order(Order),
    Rate(f64),
    Play(bool),
    Seek(i64),
    SetPosition(OwnedObjectPath, i64),
}
#[derive(Clone)]
struct Remote {
    tx: SyncSender<Request>,
    snapshot: Arc<Mutex<(Snapshot, i64)>>,
}
impl Remote {
    fn state(&self) -> Snapshot {
        self.snapshot.lock().unwrap().0.clone()
    }
    fn send(&self, r: Request) {
        let _ = self.tx.try_send(r);
    }
    fn command(&self, a: Action) {
        self.send(Request::Action(a))
    }
}

struct Root(Remote);
#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    #[zbus(property)]
    fn identity(&self) -> &str {
        "VideoPlayer"
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
    fn raise(&self) {
        self.0.send(Request::Window(WindowRequest::Raise))
    }
    fn quit(&self) {
        self.0.send(Request::Window(WindowRequest::Quit))
    }
    #[zbus(property)]
    fn can_set_fullscreen(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn fullscreen(&self) -> bool {
        self.0.state().fullscreen
    }
    #[zbus(property)]
    fn set_fullscreen(&self, v: bool) {
        if v != self.fullscreen() {
            self.0.command(Action::Fullscreen)
        }
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<&str> {
        vec!["file"]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<&str> {
        vec![
            "video/mp4",
            "video/x-matroska",
            "video/webm",
            "audio/mpeg",
            "audio/flac",
            "audio/ogg",
        ]
    }
}
#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Remote {
    fn next(&self) {
        self.command(Action::Next)
    }
    fn previous(&self) {
        self.command(Action::Previous)
    }
    fn play_pause(&self) {
        self.command(Action::Toggle)
    }
    fn play(&self) {
        self.send(Request::Play(true))
    }
    fn pause(&self) {
        self.send(Request::Play(false))
    }
    fn stop(&self) {
        self.command(Action::Stop)
    }
    fn seek(&self, offset: i64) {
        self.send(Request::Seek(offset))
    }
    fn set_position(&self, track_id: OwnedObjectPath, position: i64) {
        self.send(Request::SetPosition(track_id, position))
    }
    fn open_uri(&self, uri: &str) {
        if let Ok(u) = url::Url::parse(uri)
            && u.scheme() == "file"
            && let Ok(path) = u.to_file_path()
        {
            self.command(Action::Files(vec![path]))
        }
    }
    #[zbus(signal)]
    async fn seeked(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        position: i64,
    ) -> zbus::Result<()>;
    #[zbus(property)]
    fn playback_status(&self) -> &str {
        self.state().status()
    }
    #[zbus(property)]
    fn loop_status(&self) -> &str {
        self.state().mode()
    }
    #[zbus(property)]
    fn set_loop_status(&self, v: &str) {
        self.send(Request::Order(match v {
            "Playlist" => Order::All,
            "Track" => Order::One,
            "None" => Order::Sequential,
            _ => return,
        }))
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        self.state().rate
    }
    #[zbus(property)]
    fn set_rate(&self, r: f64) {
        if r == 0. {
            self.pause()
        } else if r.is_finite() && r > 0. {
            self.send(Request::Rate(r))
        }
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        0.5
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        2.
    }
    #[zbus(property)]
    fn shuffle(&self) -> bool {
        self.state().order == Order::Shuffle
    }
    #[zbus(property)]
    fn set_shuffle(&self, v: bool) {
        if v != self.shuffle() {
            self.send(Request::Order(if v {
                Order::Shuffle
            } else {
                Order::Sequential
            }))
        }
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<&'static str, Value<'static>> {
        self.state().meta()
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.state().volume as f64 / 100.
    }
    #[zbus(property)]
    fn set_volume(&self, v: f64) {
        if v.is_finite() {
            self.command(Action::Volume((v * 100.).round() as u32))
        }
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.snapshot.lock().unwrap().1
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.state().next
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.state().previous
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.state().playing
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.state().duration > 0
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

pub struct Service {
    connection: Connection,
    remote: Remote,
    requests: Receiver<Request>,
    inhibit: mpsc::Sender<bool>,
}
impl Service {
    pub fn new(id: &str) -> zbus::Result<Self> {
        let (tx, requests) = mpsc::sync_channel(64);
        let remote = Remote {
            tx,
            snapshot: Arc::default(),
        };
        let connection = Builder::session()?
            .name(format!(
                "org.mpris.MediaPlayer2.VideoPlayer_{}",
                id.replace('-', "_")
            ))?
            .serve_at(OBJECT, Root(remote.clone()))?
            .serve_at(OBJECT, remote.clone())?
            .build()?;
        let (inhibit, rx) = mpsc::channel();
        let bus = connection.clone();
        std::thread::spawn(move || {
            let mut cookie: Option<u32> = None;
            let call = |method: &str, body: &(u32,)| {
                bus.call_method(
                    Some(SAVER),
                    "/org/freedesktop/ScreenSaver",
                    Some(SAVER),
                    method,
                    body,
                )
            };
            while let Ok(active) = rx.recv() {
                let active = rx.try_iter().last().unwrap_or(active);
                if active && cookie.is_none() {
                    cookie = bus
                        .call_method(
                            Some(SAVER),
                            "/org/freedesktop/ScreenSaver",
                            Some(SAVER),
                            "Inhibit",
                            &("VideoPlayer", "正在播放视频"),
                        )
                        .ok()
                        .and_then(|m| m.body().deserialize().ok());
                } else if !active && let Some(id) = cookie.take() {
                    let _ = call("UnInhibit", &(id,));
                }
            }
            if let Some(id) = cookie {
                let _ = call("UnInhibit", &(id,));
            }
        });
        Ok(Self {
            connection,
            remote,
            requests,
            inhibit,
        })
    }
    pub fn seeked(&self, t: f64) {
        let _ = self.connection.emit_signal(
            None::<&str>,
            OBJECT,
            PLAYER,
            "Seeked",
            &((t * 1e6) as i64,),
        );
    }
    fn refresh(&self, p: &Player) {
        let (pos, dur) = p.times();
        let s = &p.state;
        let list = p.lib.list();
        let wrap = matches!(p.lib.order, Order::Shuffle | Order::All) && list.files.len() > 1;
        let new = Snapshot {
            playing: s.playing,
            paused: s.paused,
            fullscreen: s.fullscreen,
            video: p.has_video() && !s.paused,
            next: wrap || list.selected + 1 < list.files.len(),
            previous: wrap || list.selected > 0,
            volume: s.volume,
            rate: SPEEDS[p.lib.speed],
            order: p.lib.order,
            duration: (dur * 1e6) as i64,
            path: p.session.as_ref().map(|s| s.path.clone()),
        };
        let mut lock = self.remote.snapshot.lock().unwrap();
        lock.1 = (pos * 1e6) as i64;
        if lock.0 == new {
            return;
        }
        let prev = std::mem::replace(&mut lock.0, new.clone());
        drop(lock);
        if new.video != prev.video {
            let _ = self.inhibit.send(new.video);
        }
        let changed: HashMap<&str, Value<'_>> = HashMap::from([
            ("PlaybackStatus", new.status().into()),
            ("LoopStatus", new.mode().into()),
            ("Metadata", new.meta().into()),
            ("Rate", new.rate.into()),
            ("Shuffle", (new.order == Order::Shuffle).into()),
            ("Volume", (new.volume as f64 / 100.).into()),
            ("CanGoNext", new.next.into()),
            ("CanGoPrevious", new.previous.into()),
            ("CanPause", new.playing.into()),
            ("CanSeek", (new.duration > 0).into()),
        ]);
        let _ = self.connection.emit_signal(
            None::<&str>,
            OBJECT,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            &(PLAYER, changed, Vec::<&str>::new()),
        );
    }
}

impl Player {
    pub(crate) fn media_keys(&mut self) {
        let Some(service) = &self.desktop.service else {
            return;
        };
        let requests: Vec<_> = service.requests.try_iter().take(64).collect();
        for req in requests {
            match req {
                Request::Window(command) => {
                    if self.window_request != Some(WindowRequest::Quit) {
                        self.window_request = Some(command)
                    }
                }
                Request::Action(a) => self.dispatch(a),
                Request::Play(play) => {
                    if let Some(s) = &self.session {
                        if play == s.paused {
                            self.dispatch(Action::Toggle)
                        }
                    } else if play && !self.lib.list().files.is_empty() {
                        self.dispatch(Action::Toggle)
                    }
                }
                Request::Order(order) => self.lib.order = order,
                Request::Rate(rate) => {
                    if let Some((index, _)) = SPEEDS
                        .iter()
                        .enumerate()
                        .min_by(|a, b| (a.1 - rate).abs().total_cmp(&(b.1 - rate).abs()))
                    {
                        self.change_rate(index)
                    }
                }
                Request::Seek(us) => {
                    let (pos, dur) = self.times();
                    let t = pos + us as f64 / 1e6;
                    if t > dur {
                        self.dispatch(Action::Next)
                    } else {
                        self.seek(t.max(0.))
                    }
                }
                Request::SetPosition(id, us) => {
                    let t = us as f64 / 1e6;
                    if (0.0..=self.times().1).contains(&t)
                        && self
                            .desktop
                            .service
                            .as_ref()
                            .is_some_and(|s| s.remote.state().id() == id)
                    {
                        self.seek(t)
                    }
                }
            }
        }
        if let Some(service) = &self.desktop.service {
            service.refresh(self)
        }
    }
}
