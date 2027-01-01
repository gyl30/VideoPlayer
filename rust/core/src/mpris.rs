//! 会话总线只读状态快照，控制请求在窗口线程执行。
use crate::{Action, Player, WindowRequest, library::Order};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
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
const ROOT: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

fn track_id(path: &Path) -> OwnedObjectPath {
    use cairo::glib::{ChecksumType, compute_checksum_for_data};
    let id = compute_checksum_for_data(ChecksumType::Sha1, path.to_string_lossy().as_bytes())
        .expect("GLib supports SHA-1");
    OwnedObjectPath::try_from(format!("/VideoPlayer/track/{id}")).unwrap()
}

fn micros(seconds: f64) -> i64 {
    (seconds * 1e6).round() as i64
}

#[derive(Default, Clone, PartialEq)]
struct Snapshot {
    paused: bool,
    fullscreen: bool,
    next: bool,
    previous: bool,
    volume: f64,
    rate: f64,
    order: Order,
    duration: i64,
    path: Option<PathBuf>,
}
impl Snapshot {
    fn id(&self) -> OwnedObjectPath {
        self.path.as_deref().map(track_id).unwrap_or_else(|| {
            OwnedObjectPath::try_from("/org/mpris/MediaPlayer2/TrackList/NoTrack").unwrap()
        })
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
    fn changes(&self, prev: &Self) -> HashMap<&'static str, Value<'static>> {
        let mut changed = HashMap::new();
        if self.status() != prev.status() {
            changed.insert("PlaybackStatus", self.status().into());
        }
        if self.mode() != prev.mode() {
            changed.insert("LoopStatus", self.mode().into());
        }
        if self.path != prev.path || self.duration != prev.duration {
            changed.insert("Metadata", self.meta().into());
        }
        if self.rate != prev.rate {
            changed.insert("Rate", self.rate.into());
        }
        if self.shuffle() != prev.shuffle() {
            changed.insert("Shuffle", self.shuffle().into());
        }
        if self.volume != prev.volume {
            changed.insert("Volume", self.volume.into());
        }
        if self.next != prev.next {
            changed.insert("CanGoNext", self.next.into());
        }
        if self.previous != prev.previous {
            changed.insert("CanGoPrevious", self.previous.into());
        }
        if self.path.is_some() != prev.path.is_some() {
            changed.insert("CanSeek", self.path.is_some().into());
        }
        changed
    }
    fn status(&self) -> &'static str {
        if self.path.is_none() {
            "Stopped"
        } else if self.paused {
            "Paused"
        } else {
            "Playing"
        }
    }
    fn shuffle(&self) -> bool {
        self.order == Order::Shuffle
    }
    fn mode(&self) -> &'static str {
        match self.order {
            Order::All | Order::Shuffle => "Playlist",
            Order::One => "Track",
            Order::Once | Order::Sequential => "None",
        }
    }
}
pub enum Request {
    Window(WindowRequest),
    Action(Action),
    Open(PathBuf),
    Order(Order),
    Fullscreen(bool),
    Shuffle(bool),
    Rate(f64),
    Seek(i64),
    SetPosition(OwnedObjectPath, i64),
}
#[derive(Clone)]
struct Remote {
    tx: SyncSender<Request>,
    wake: Option<crate::engine::Wake>,
    snapshot: Arc<Mutex<(Snapshot, i64)>>,
}
impl Remote {
    fn state(&self) -> Snapshot {
        self.snapshot.lock().unwrap().0.clone()
    }
    fn send(&self, r: Request) -> zbus::fdo::Result<()> {
        self.tx.try_send(r).map_err(|e| match e {
            mpsc::TrySendError::Full(_) => {
                zbus::fdo::Error::LimitsExceeded("播放命令队列已满".into())
            }
            mpsc::TrySendError::Disconnected(_) => zbus::fdo::Error::Failed("播放器已关闭".into()),
        })?;
        if let Some(wake) = &self.wake
            && self.snapshot.lock().unwrap().0.paused
        {
            wake();
        }
        Ok(())
    }
    fn command(&self, a: Action) -> zbus::fdo::Result<()> {
        self.send(Request::Action(a))
    }
}

struct Root {
    remote: Remote,
    desktop_entry: String,
}
#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    #[zbus(property)]
    fn identity(&self) -> &str {
        "视频播放器"
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        &self.desktop_entry
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
    fn raise(&self) -> zbus::fdo::Result<()> {
        self.remote.send(Request::Window(WindowRequest::Raise))
    }
    fn quit(&self) -> zbus::fdo::Result<()> {
        self.remote.send(Request::Window(WindowRequest::Quit))
    }
    #[zbus(property)]
    fn can_set_fullscreen(&self) -> bool {
        true
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn fullscreen(&self) -> bool {
        self.remote.state().fullscreen
    }
    #[zbus(property)]
    fn set_fullscreen(&self, v: bool) -> zbus::fdo::Result<()> {
        self.remote.send(Request::Fullscreen(v))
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
            "video/mp2t",
            "video/mpeg",
            "audio/mpeg",
            "audio/flac",
        ]
    }
}
#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Remote {
    fn next(&self) -> zbus::fdo::Result<()> {
        self.command(Action::Next)
    }
    fn previous(&self) -> zbus::fdo::Result<()> {
        self.command(Action::Previous)
    }
    fn play_pause(&self) -> zbus::fdo::Result<()> {
        self.command(Action::Toggle)
    }
    fn play(&self) -> zbus::fdo::Result<()> {
        self.command(Action::Play)
    }
    fn pause(&self) -> zbus::fdo::Result<()> {
        self.command(Action::Pause)
    }
    fn stop(&self) -> zbus::fdo::Result<()> {
        self.command(Action::Stop)
    }
    fn seek(&self, offset: i64) -> zbus::fdo::Result<()> {
        self.send(Request::Seek(offset))
    }
    fn set_position(&self, track_id: OwnedObjectPath, position: i64) -> zbus::fdo::Result<()> {
        self.send(Request::SetPosition(track_id, position))
    }
    fn open_uri(&self, uri: &str) -> zbus::fdo::Result<()> {
        if let Ok(u) = url::Url::parse(uri)
            && u.scheme() == "file"
            && let Ok(path) = u.to_file_path()
        {
            self.send(Request::Open(path))?
        }
        Ok(())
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
    #[zbus(property(emits_changed_signal = "false"))]
    fn loop_status(&self) -> &str {
        self.state().mode()
    }
    #[zbus(property)]
    fn set_loop_status(&self, v: &str) -> zbus::fdo::Result<()> {
        self.send(Request::Order(match v {
            "Playlist" => Order::All,
            "Track" => Order::One,
            "None" => Order::Sequential,
            _ => return Ok(()),
        }))
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn rate(&self) -> f64 {
        self.state().rate
    }
    #[zbus(property)]
    fn set_rate(&self, r: f64) -> zbus::fdo::Result<()> {
        if r == 0. {
            self.pause()?
        } else if r > 0. {
            self.send(Request::Rate(
                r.clamp(self.minimum_rate(), self.maximum_rate()),
            ))?
        }
        Ok(())
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        0.5
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        2.
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn shuffle(&self) -> bool {
        self.state().shuffle()
    }
    #[zbus(property)]
    fn set_shuffle(&self, v: bool) -> zbus::fdo::Result<()> {
        self.send(Request::Shuffle(v))
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<&'static str, Value<'static>> {
        self.state().meta()
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn volume(&self) -> f64 {
        self.state().volume
    }
    #[zbus(property)]
    fn set_volume(&self, v: f64) -> zbus::fdo::Result<()> {
        if !v.is_nan() {
            self.command(Action::Volume((v * 100.).round() as u32))?
        }
        Ok(())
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
        true
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.state().path.is_some()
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
}
impl Service {
    pub fn new(id: &str, wake: Option<crate::engine::Wake>) -> zbus::Result<Self> {
        let (tx, requests) = mpsc::sync_channel(64);
        let remote = Remote {
            tx,
            wake,
            snapshot: Arc::default(),
        };
        let desktop_entry = format!("player-{id}");
        let file = format!("applications/{desktop_entry}.desktop");
        let installed = std::iter::once(cairo::glib::user_data_dir())
            .chain(cairo::glib::system_data_dirs())
            .any(|dir| dir.join(&file).is_file());
        let root = Root {
            remote: remote.clone(),
            desktop_entry: if installed {
                desktop_entry
            } else {
                "VideoPlayer".into()
            },
        };
        let connection = Builder::session()?
            .name(format!(
                "org.mpris.MediaPlayer2.VideoPlayer_{}",
                id.replace('-', "_")
            ))?
            .serve_at(OBJECT, root)?
            .serve_at(OBJECT, remote.clone())?
            .build()?;
        Ok(Self {
            connection,
            remote,
            requests,
        })
    }
    pub fn seeked(&self, t: f64) {
        let position = micros(t);
        self.remote.snapshot.lock().unwrap().1 = position;
        let _ = self
            .connection
            .emit_signal(None::<&str>, OBJECT, PLAYER, "Seeked", &(position,));
    }
    pub(crate) fn refresh(&self, p: &Player) {
        let (pos, dur) = p.times();
        let s = &p.state;
        let new = Snapshot {
            paused: s.paused,
            fullscreen: s.fullscreen,
            next: s.can_next,
            previous: s.can_previous,
            volume: s.volume as f64 / 100.,
            rate: p.lib.rate(),
            order: p.lib.order,
            duration: micros(dur),
            path: p.session.as_ref().map(|s| s.path.clone()),
        };
        let mut lock = self.remote.snapshot.lock().unwrap();
        lock.1 = micros(pos);
        if lock.0 == new {
            return;
        }
        let prev = std::mem::replace(&mut lock.0, new.clone());
        drop(lock);
        if new.fullscreen != prev.fullscreen {
            self.notify(ROOT, HashMap::from([("Fullscreen", new.fullscreen.into())]));
        }
        self.notify(PLAYER, new.changes(&prev));
    }

    fn notify(&self, interface: &str, changed: HashMap<&str, Value<'_>>) {
        if changed.is_empty() {
            return;
        }
        let _ = self.connection.emit_signal(
            None::<&str>,
            OBJECT,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            &(interface, changed, Vec::<&str>::new()),
        );
    }
}

impl Player {
    fn set_remote_order(&mut self, order: Order) {
        if self.lib.order != order {
            self.lib.set_order(order);
            self.menu.rows_cache = None;
            self.dirty = true;
        }
    }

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
                Request::Action(a) => self.desktop_command(a),
                Request::Open(path) => self.receive_launch(vec![path]),
                Request::Fullscreen(value) => {
                    if self.state.fullscreen != value {
                        self.desktop_command(Action::Fullscreen)
                    }
                }
                Request::Order(order) => self.set_remote_order(order),
                Request::Shuffle(value) => {
                    if (self.lib.order == Order::Shuffle) != value {
                        self.set_remote_order(if value {
                            Order::Shuffle
                        } else {
                            Order::Sequential
                        })
                    }
                }
                Request::Rate(rate) => self.change_rate(rate),
                Request::Seek(us) => {
                    let (pos, dur) = self.times();
                    let t = pos + us as f64 / 1e6;
                    if dur > 0. && t > dur {
                        self.desktop_command(Action::Next)
                    } else {
                        self.seek(t.max(0.))
                    }
                }
                Request::SetPosition(id, us) => {
                    let t = us as f64 / 1e6;
                    if let Some(session) = &self.session
                        && (0.0..=session.duration).contains(&t)
                        && track_id(&session.path) == id
                    {
                        self.seek(t)
                    }
                }
            }
        }
    }
}
