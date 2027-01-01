mod interaction;
mod picker;
use crate::{
    Action, Frame, State,
    desktop::Desktop,
    engine::{Event, Options, Session, TrackLabel},
    library::{self, Library, Order, SPEEDS},
    menu::Panel,
    preview::Preview,
    subtitle::ExternalSubtitle,
    view,
};
pub(crate) use picker::{MediaBrowser, Picker, browser};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

fn rate_label(rate: f64) -> String {
    format!("{}x", (rate * 100.).round() / 100.)
}

pub fn clock(seconds: f64) -> String {
    let n = seconds as u64;
    format!("{:02}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
}

#[derive(Default, Clone, Copy)]
pub enum Loop {
    #[default]
    Off,
    Start(f64),
    Range(f64, f64),
}

#[derive(Default)]
enum StartFrom {
    #[default]
    Beginning,
    Resume,
    Restore(f64),
}

pub struct Player {
    pub(crate) state: State,
    pub(crate) lib: Library,
    pub(crate) session: Option<Session>,
    pub(crate) subtitle_files: Vec<PathBuf>,
    pub(crate) playing_list: Option<library::ListId>,
    pub(crate) opts: Options,
    pub(crate) menu: crate::menu::Menu,
    pub(crate) info: bool,
    pub(crate) fit: usize,
    pub(crate) ab: Loop,
    pub(crate) hint: Option<(String, Instant)>,
    pub(crate) hint_pointer: Option<(i16, i16)>,
    pub(crate) dirty: bool,
    pub(crate) preview: Preview,
    pub(crate) size: (u32, u32),
    pub(crate) dir: PathBuf,
    pub(crate) desktop: Desktop,
    pub(crate) window_request: Option<crate::WindowRequest>,
    pub(crate) browser: Option<MediaBrowser>,
    dialog: Option<mpsc::Receiver<picker::Selection>>,
    pending_launches: Vec<Vec<PathBuf>>,
    pending_launch_bytes: usize,
    pub(crate) interaction: interaction::Interaction,
    last_motion: Instant,
    volume_before_mute: u32,
    volume_changed: Option<Instant>,
    saved_second: u64,
    deferred_seek: Option<(f64, Instant)>,
    start_at: StartFrom,
    keep_bookmark: bool,
    auto_attempt: usize,
}

impl Player {
    pub fn new(id: &'static str) -> Self {
        Self::from_args(id, Options::default())
    }

    pub fn new_with_yuv(id: &'static str) -> Self {
        Self::from_args(
            id,
            Options {
                yuv: true,
                ..Default::default()
            },
        )
    }

    pub fn with_wakeup(
        id: &'static str,
        yuv: bool,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self::from_args(
            id,
            Options {
                yuv,
                wake: Some(std::sync::Arc::new(wake)),
                ..Default::default()
            },
        )
    }

    fn from_args(id: &'static str, opts: Options) -> Self {
        let dir = directories::ProjectDirs::from("org", "gyl30", &format!("VideoPlayer-{id}"))
            .expect("无法确定配置目录")
            .config_dir()
            .to_owned();
        let paths = std::env::args_os()
            .skip(1)
            .filter_map(|p| library::argument(p.to_str()?))
            .collect();
        let mut player = Self::with_options(id, dir, paths, opts);
        player.desktop.watch_appearance();
        player
    }
    #[cfg(test)]
    pub(crate) fn create(id: &str, dir: PathBuf, paths: Vec<PathBuf>) -> Self {
        Self::with_options(id, dir, paths, Options::default())
    }
    fn with_options(id: &str, dir: PathBuf, paths: Vec<PathBuf>, opts: Options) -> Self {
        let desktop = Desktop::new(id, &dir, &paths, opts.wake.clone());
        let lib = Library::load(&dir);
        let mut p = Self {
            state: State {
                controls: true,
                ..State::default()
            },
            lib,
            dir,
            desktop,
            window_request: None,
            session: None,
            subtitle_files: Vec::new(),
            playing_list: None,
            opts,
            menu: Default::default(),
            info: false,
            fit: 0,
            ab: Loop::Off,
            hint: None,
            hint_pointer: None,
            dirty: true,
            preview: Preview::default(),
            size: (960, 540),
            browser: None,
            dialog: None,
            pending_launches: Vec::new(),
            pending_launch_bytes: 0,
            interaction: Default::default(),
            last_motion: Instant::now(),
            volume_before_mute: library::DEFAULT_VOLUME,
            volume_changed: None,
            saved_second: 0,
            deferred_seek: None,
            start_at: StartFrom::Beginning,
            keep_bookmark: false,
            auto_attempt: 0,
        };
        p.open_media(paths);
        p.sync();
        p
    }
    pub fn take_window_request(&mut self) -> Option<crate::WindowRequest> {
        self.window_request.take()
    }
    pub fn needs_redraw(&self) -> bool {
        self.dirty || self.window_request.is_some()
    }
    pub fn state(&self) -> &State {
        &self.state
    }
    pub fn on_top_failed(&mut self) {
        self.state.on_top = false;
        self.menu.rows_cache = None;
        self.toast("当前窗口系统不支持置顶");
    }
    pub fn text_input(&self) -> bool {
        matches!(self.menu.panel, Panel::Name(_))
            || self.menu.panel == Panel::Help && self.menu.help.searching()
            || self.browser.as_ref().is_some_and(MediaBrowser::editing)
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        self.resize_in_window(w, h, w);
    }

    pub fn resize_in_window(&mut self, w: u32, h: u32, window_width: u32) {
        if w < 2 || h < 2 {
            return;
        }
        self.state.compact = window_width < player_ui::layout::COMPACT_WIDTH;
        let scale = (3840. / w as f64).min(2160. / h as f64).min(1.);
        let size = (
            ((w as f64 * scale) as u32).max(1),
            ((h as f64 * scale) as u32).max(1),
        );
        if size != self.size {
            self.size = size;
            self.menu.cancel_hover();
            if let Some(main) = self.menu.main.as_deref() {
                let capacity = view::Layout::for_menu(self, main).capacity;
                self.menu.main.as_mut().unwrap().fit(capacity);
            }
            self.menu.fit(view::Layout::new(self).capacity);
            self.dirty = true
        }
    }
    pub fn frame(&mut self) -> Option<Frame> {
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        match view::draw(self) {
            Ok(f) => Some(f),
            Err(e) => {
                eprintln!("绘制失败 {e}");
                None
            }
        }
    }
    fn navigation_list(&self) -> Option<usize> {
        if self.session.is_some() {
            self.lib.index_of(self.playing_list?)
        } else {
            Some(self.lib.active)
        }
    }
    fn sync(&mut self) {
        let (pos, dur) = self.times();
        let pos = self.interaction.scrub.map_or(pos, |f| f * dur);
        self.sync_surface(dur);
        let paused = self.session.as_ref().is_some_and(|s| s.paused);
        let editing = self.text_input();
        let video = self.has_video();
        let list = self.navigation_list().map(|i| &self.lib.lists[i]);
        let can_play = self.session.is_some() || self.play_target().is_some();
        let visible = self.controls_visible();
        let state = &mut self.state;
        state.menu_open = self.menu.panel != Panel::Closed || self.browser.is_some();
        state.help_open = self.menu.panel == Panel::Help;
        state.modal = state.help_open
            || self.menu.editor.is_some()
            || self.browser.is_some()
            || matches!(self.menu.panel, Panel::Name(_));
        state.muted = self.lib.volume == 0;
        state.video = video;
        state.can_play = can_play;
        state.can_seek = dur > 0.;
        (state.can_previous, state.can_next) = list
            .map(|list| list.navigation(self.lib.order))
            .unwrap_or_default();
        state.playing = self.session.is_some();
        state.paused = paused;
        if state.focus.is_some_and(|c| !c.enabled(state)) {
            state.focus = None;
        }
        state.elapsed = clock(pos);
        state.duration = clock(dur);
        state.progress = if dur > 0. {
            (pos / dur).clamp(0., 1.)
        } else {
            0.
        };
        state.volume = self.lib.volume;
        state.theme.clone_from(&self.lib.theme);
        state.rate = rate_label(self.lib.rate());
        state.cursor_visible = visible
            || state.menu_open && !state.playlist_open
            || self.interaction.over_drawer
            || self.last_motion.elapsed() < Duration::from_secs(3);
        if self
            .interaction
            .volume_hint
            .is_some_and(|t| visible || t.elapsed() >= Duration::from_millis(1100))
        {
            self.interaction.volume_hint = None;
            self.dirty = true;
        }
        self.dirty |= state.controls != visible;
        state.controls = visible;
        state.editing = editing;
    }
    pub(crate) fn source_has_video(&self) -> bool {
        self.session.as_ref().is_some_and(Session::has_video)
    }
    pub(crate) fn has_video(&self) -> bool {
        !self.opts.audio_only && self.session.as_ref().is_some_and(|s| s.picture.is_some())
    }
    pub(crate) fn times(&self) -> (f64, f64) {
        self.session
            .as_ref()
            .map(|s| {
                (
                    self.deferred_seek.map_or(s.position, |(t, _)| t),
                    s.duration,
                )
            })
            .unwrap_or_default()
    }
    pub(crate) fn toast(&mut self, text: impl Into<String>) {
        self.hint = Some((text.into(), Instant::now()));
        self.hint_pointer = None;
        self.dirty = true;
    }
    fn update_progress(&mut self) -> bool {
        let (Some(s), Some(i)) = (&self.session, self.navigation_list()) else {
            return false;
        };
        let finished = s.duration > 1. && s.position >= s.duration - 2.;
        if !s.ready || (self.keep_bookmark && !finished && s.position < 10.) {
            return false;
        }
        self.keep_bookmark = false;
        let positions = &mut self.lib.lists[i].positions;
        let pos = if finished { 0 } else { s.position as u64 };
        self.saved_second = pos;
        if pos == 0 {
            positions.remove(&s.path).is_some()
        } else {
            positions.insert(s.path.clone(), pos) != Some(pos)
        }
    }
    pub(crate) fn save(&mut self) {
        self.update_progress();
        self.persist();
    }
    pub(crate) fn persist(&mut self) {
        if let Err(e) = self.lib.save(&self.dir) {
            eprintln!("保存失败 {e}")
        }
        self.volume_changed = None;
    }
    fn open_files(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if paths.len() == 1 && library::SUBS.contains(&library::extension(&paths[0]).as_str()) {
            if let Some(path) = paths[0].canonicalize().ok().filter(|p| p.is_file())
                && self.source_has_video()
            {
                self.reload(Some(path));
            } else {
                self.toast("请先打开视频，再载入字幕")
            }
            return;
        }
        self.open_media(paths)
    }
    fn open_media(&mut self, paths: Vec<PathBuf>) {
        let Some(index) = self.lib.list_mut().add(library::collect(paths)) else {
            return;
        };
        self.menu = Default::default();
        self.choose_file(index);
    }
    pub(crate) fn stop(&mut self) {
        self.menu.rows_cache = None;
        self.save();
        self.session = None;
        self.saved_second = 0;
        self.deferred_seek = None;
        self.auto_attempt = 0;
        self.subtitle_files.clear();
        self.hint = None;
        if self.playing_list.take().is_some() {
            self.reset_tree_after_stop();
        }
        self.ab = Loop::Off;
        self.interaction.scrub = None;
        self.preview.reset();
        self.state.title.clear();
        self.dirty = true;
    }
    fn play_target(&self) -> Option<usize> {
        let browsed = self.browsed_index();
        [browsed, self.lib.active]
            .into_iter()
            .find(|&i| !self.lib.lists[i].files.is_empty())
    }
    pub(crate) fn choose_file(&mut self, index: usize) {
        self.clear_cursor();
        let order = self.lib.order;
        let list = self.lib.list_mut();
        if index >= list.files.len() {
            return;
        }
        list.choose(index, order, self.playing_list == Some(list.id));
        self.play_selected(self.lib.active, StartFrom::Resume);
    }
    fn play_selected(&mut self, index: usize, start_at: StartFrom) {
        let list = &self.lib.lists[index];
        let Some(path) = list.files.get(list.selected).cloned() else {
            return;
        };
        self.stop();
        self.playing_list = Some(self.lib.lists[index].id);
        self.opts.sub_delay = 0;
        self.opts.audio_delay = 0;
        self.start_at = start_at;
        self.keep_bookmark = false;
        let mut candidates = library::subtitles(&path);
        candidates.sort_by_cached_key(|file| {
            let label = TrackLabel::external(&path, file);
            std::cmp::Reverse((
                label.language.is_empty(),
                label.preference(&self.lib.sub_language, &self.lib.sub_name),
            ))
        });
        let mut sub = None;
        for file in candidates {
            if sub.is_none() {
                if let Ok(track) = ExternalSubtitle::open(file) {
                    self.subtitle_files.push(track.original.clone());
                    sub = Some(track);
                }
            } else if ExternalSubtitle::valid(&file) {
                self.subtitle_files.push(file);
            }
        }
        self.start(path, sub, false);
    }
    pub(crate) fn reload(&mut self, sub: Option<PathBuf>) {
        let Some(session) = &self.session else { return };
        let sub = if let Some(file) = sub {
            let track = match ExternalSubtitle::open(file) {
                Ok(track) => track,
                Err(e) => return self.toast(format!("字幕载入失败  {e}")),
            };
            if !self.subtitle_files.contains(&track.original) {
                self.subtitle_files.push(track.original.clone());
            }
            let label = TrackLabel::external(&session.path, &track.original);
            self.lib.sub_name = label.name;
            self.lib.sub_language = label.language;
            self.lib.hide_subs = false;
            Some(track)
        } else {
            None
        };
        if let Some(s) = &mut self.session {
            s.change_subtitle(sub, &self.lib);
            self.menu.rows_cache = None;
            self.dirty = true;
        }
    }
    fn start(&mut self, path: PathBuf, sub: Option<ExternalSubtitle>, paused: bool) {
        self.dirty = true;
        match Session::open(path.clone(), sub, &self.lib, &self.opts, paused) {
            Ok(s) => {
                self.state.title = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.session = Some(s);
            }
            Err(e) => {
                self.playing_list = None;
                self.state.title.clear();
                self.toast(format!("打开失败  {e}"))
            }
        }
    }
    fn advance(&mut self, forward: bool, automatic: bool) {
        let next = self.navigation_list().and_then(|i| {
            self.lib.lists[i]
                .adjacent(self.lib.order, forward, automatic)
                .map(|row| (i, row))
        });
        if automatic {
            if let Some((i, row)) = next
                && self.lib.lists[i].selected == row
            {
                self.keep_bookmark = false;
                self.seek(0.);
                return;
            }
            // EOS 已清除断点，停止旧会话时不要再写回它的进度。
            self.session = None;
        }
        let Some((i, mut row)) = next else {
            if automatic {
                self.stop();
            }
            return;
        };
        let mut attempt = self.auto_attempt;
        loop {
            self.lib.lists[i].selected = row;
            self.play_selected(i, StartFrom::Beginning);
            if !automatic {
                return;
            }
            attempt += 1;
            if self.session.is_some() {
                self.auto_attempt = attempt;
                return;
            }
            if attempt >= 20 {
                break;
            }
            let Some(next) = self.lib.lists[i].adjacent(self.lib.order, true, true) else {
                break;
            };
            if next == row {
                break;
            }
            row = next;
        }
        self.toast(format!("后续 {attempt} 个媒体文件均无法打开，已停止播放"));
    }
    pub(crate) fn event(&mut self, event: Event) {
        self.menu.rows_cache = None;
        self.dirty = true;
        let source = self.navigation_list();
        let Some(s) = &mut self.session else { return };
        match event {
            Event::Ready => {
                self.auto_attempt = 0;
                if let Some(i) = source {
                    self.lib.history.record(&s.path, self.lib.lists[i].id);
                }
                let speed = self.lib.rate();
                let saved = source
                    .and_then(|i| self.lib.lists[i].positions.get(&s.path))
                    .copied()
                    .unwrap_or_default() as f64;
                let can_resume = saved >= 10. && (s.duration <= 1. || saved < s.duration - 30.);
                let t = match std::mem::take(&mut self.start_at) {
                    StartFrom::Beginning => {
                        self.keep_bookmark = can_resume;
                        0.
                    }
                    StartFrom::Restore(position) => position,
                    StartFrom::Resume if can_resume => saved,
                    StartFrom::Resume => 0.,
                };
                let seek = if t > 0. || speed != 1. {
                    s.seek(t, speed)
                } else {
                    Ok(())
                };
                s.select_defaults(&self.lib);
                if let Err(e) = seek {
                    self.toast(e.to_string())
                }
                self.save();
            }
            Event::Seeked => {
                #[cfg(target_os = "linux")]
                if self.deferred_seek.is_none()
                    && let Some(service) = &self.desktop.service
                {
                    service.seeked(s.position);
                }
            }
            Event::End => {
                if let Some((target, _)) = self.deferred_seek.take() {
                    match s.request_seek(target, self.lib.rate()) {
                        Ok(()) => return,
                        Err(error) => eprintln!("片尾跳转失败 {error}"),
                    }
                }
                if let Loop::Range(a, _) = self.ab {
                    self.seek(a);
                    return;
                }
                if let Some(i) = source
                    && self.lib.lists[i].positions.remove(&s.path).is_some()
                {
                    self.persist();
                }
                self.advance(true, true);
            }
            Event::Error {
                message: e,
                hardware,
            } => {
                if hardware {
                    eprintln!("解码器回退 {e}");
                    let restore = s.ready.then_some(s.position);
                    match s.retry_software(&self.lib, &self.opts) {
                        Ok(true) => {
                            if let Some(position) = restore {
                                self.start_at = StartFrom::Restore(position);
                            }
                            self.toast("硬件解码失败，正在改用软件解码");
                            return;
                        }
                        Err(error) => eprintln!("软件解码重试失败  {error}"),
                        Ok(false) => {}
                    }
                }
                if let Some(sub) = &s.sub
                    && !s.ready
                {
                    self.subtitle_files.retain(|file| file != &sub.original);
                    self.reload(None);
                    self.toast(format!("字幕载入失败，已尝试仅打开媒体  {e}"));
                    return;
                }
                if (1..20).contains(&self.auto_attempt)
                    && source.is_some_and(|i| self.lib.lists[i].files.len() > 1)
                    && !matches!(self.lib.order, Order::One | Order::Once)
                {
                    self.advance(true, true);
                } else {
                    self.stop();
                }
                if self.session.is_none() {
                    self.toast(format!("播放失败  {e}"));
                }
            }
        }
    }
    pub fn tick(&mut self) {
        // 菜单和模态窗口关闭后再切换，避免移动正在点击的控件。
        if matches!(self.menu.panel, Panel::Closed | Panel::List)
            && self.browser.is_none()
            && self.dialog.is_none()
            && let Some(appearance) = &self.desktop.appearance
            && appearance.poll(&mut self.lib)
        {
            self.dirty = true;
            self.persist();
        }
        #[cfg(target_os = "linux")]
        if self.menu.panel == Panel::Help {
            self.poll_help_window();
        }
        #[cfg(target_os = "linux")]
        if self.track_window() {
            self.persist();
        }
        if self
            .volume_changed
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(500))
        {
            self.persist();
        }
        self.poll_picker();
        let now = Instant::now();
        self.poll_submenu(now);
        #[cfg(target_os = "linux")]
        self.poll_toolbar_popup();
        self.dirty |= self.menu.list_bar.expire(now);
        self.poll_launches();
        if let Some(e) = self.session.as_mut().and_then(Session::poll) {
            self.event(e)
        }
        if let Some((target, deadline)) = self.deferred_seek
            && now >= deadline
            && self.session.as_ref().is_some_and(|s| s.ready)
        {
            self.seek(target);
        }
        if let Some(s) = &mut self.session {
            s.scrub(self.interaction.scrub, now);
            self.dirty |= s.update_picture();
            if self.info && s.picture.is_some() && !self.opts.audio_only {
                self.dirty |= s.refresh_statistics();
            }
            let playing = !s.paused;
            let save = playing && self.saved_second.abs_diff(s.position as u64) >= 5;
            if let Loop::Range(a, b) = self.ab
                && playing
                && self.interaction.scrub.is_none()
                && self.deferred_seek.is_none()
                && s.position >= b
            {
                self.seek(a)
            } else if save && self.update_progress() {
                self.persist();
            }
        }
        if self
            .hint
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(3))
        {
            self.hint = None;
            self.dirty = true;
        }
        self.poll_preview();
        #[cfg(target_os = "linux")]
        self.media_keys();
        self.sync();
        if let Some(s) = &self.session
            && let Some(pic) = &s.picture
            && s.has_text()
        {
            let w = view::Layout::new(self).viewport_width(self);
            let h = self.size.1 as f64;
            let display = view::picture_size(pic, w, h, self.fit);
            let covered = if self.state.fullscreen && self.state.controls {
                player_ui::layout::BAR_HEIGHT as f64
            } else {
                0.
            };
            if let Some(s) = &mut self.session {
                self.dirty |=
                    s.layout_text((w, h), display, covered, self.opts.sub_delay, &self.lib);
            }
        }
        self.desktop
            .inhibitor
            .set_active(self.has_video() && !self.state.paused);
        #[cfg(target_os = "linux")]
        if let Some(service) = &self.desktop.service {
            service.refresh(self)
        }
    }
    fn seek_relative(&mut self, target: f64) {
        if let Some(s) = &self.session {
            self.deferred_seek = Some((
                s.bounded_target(target),
                Instant::now() + Duration::from_millis(180),
            ));
        }
    }
    pub(crate) fn seek(&mut self, t: f64) {
        if let Some(s) = &mut self.session
            && t.is_finite()
        {
            self.deferred_seek = None;
            if let Err(e) = s.request_seek(t, self.lib.rate()) {
                self.toast(e.to_string())
            } else {
                if self.update_progress() {
                    self.persist();
                }
                self.dirty = true
            }
        }
    }
    pub(crate) fn mark(&mut self) {
        if self.session.is_none() {
            return;
        }
        let t = self.times().0;
        self.ab = match self.ab {
            Loop::Off => {
                self.toast(format!("AB 循环起点：{}", clock(t)));
                Loop::Start(t)
            }
            Loop::Start(a) if t - a >= 0.5 => {
                self.toast(format!("AB 循环：{} 至 {}", clock(a), clock(t)));
                Loop::Range(a, t)
            }
            Loop::Start(a) => {
                self.toast(format!("终点须在起点 {} 之后至少半秒", clock(a)));
                Loop::Start(a)
            }
            Loop::Range(..) => {
                self.toast("已取消 AB 循环");
                Loop::Off
            }
        };
    }
    pub(crate) fn change_rate(&mut self, rate: f64) {
        if self.lib.rate() == rate {
            return;
        }
        if let Some(s) = &mut self.session
            && s.ready
            && let Err(e) = s.seek(s.position, rate)
        {
            return self.toast(e.to_string());
        }
        self.lib.set_rate(rate);
        self.menu.rows_cache = None;
        self.toast(format!("播放速度  {}", rate_label(rate)))
    }
    pub(crate) fn step(&mut self, forward: bool) {
        if !self.has_video() {
            return self.toast("当前没有可逐帧查看的视频画面");
        }
        if let Some(s) = &mut self.session
            && let Err(e) = s.step(forward, self.lib.rate(), self.deferred_seek.is_some())
        {
            self.toast(e.to_string())
        }
    }
    pub(crate) fn chapter(&mut self, forward: bool) {
        let Some(s) = self.session.as_ref().filter(|s| !s.chapters.is_empty()) else {
            return self.toast("当前媒体没有章节");
        };
        let i = match s.chapter_at(s.position) {
            None => 0,
            Some(i) if forward => i + 1,
            Some(i) if s.position - s.chapters[i].0 > 3. => i,
            Some(i) => i.saturating_sub(1),
        };
        self.go_to_chapter(i)
    }
    pub(crate) fn go_to_chapter(&mut self, index: usize) {
        if let Some((start, title)) = self
            .session
            .as_ref()
            .and_then(|s| s.chapters.get(index))
            .cloned()
        {
            self.seek(start);
            self.toast(title)
        }
    }
    pub(crate) fn shift(&mut self, audio: bool, delta: i32) {
        let (name, value, limit) = if audio {
            if !self.session.as_ref().is_some_and(Session::can_shift_audio) {
                return self.toast("当前没有可与画面对齐的声音");
            }
            ("声音", &mut self.opts.audio_delay, 2000)
        } else {
            if !self.session.as_ref().is_some_and(Session::has_text) {
                return self.toast("当前没有字幕");
            }
            ("字幕", &mut self.opts.sub_delay, 600000)
        };
        *value = if delta == 0 {
            0
        } else {
            value.saturating_add(delta).clamp(-limit, limit)
        };
        let msg = if *value == 0 {
            format!("{name}时间已恢复")
        } else {
            let direction = if *value < 0 { "提前" } else { "推后" };
            format!("{name}{direction} {:.1} 秒", value.abs() as f64 / 1000.)
        };
        self.apply();
        self.toast(msg)
    }
    pub(crate) fn apply(&mut self) {
        if let Some(s) = &mut self.session {
            s.apply(&self.lib, &self.opts)
        }
    }
    fn set_volume(&mut self, value: u32) {
        let value = value.min(150);
        if self.lib.volume == value {
            return;
        }
        self.lib.volume = value;
        self.volume_changed = Some(Instant::now());
        if self.state.fullscreen && !self.state.controls {
            self.interaction.volume_hint = self.volume_changed;
            self.dirty = true;
        }
        self.apply();
    }

    pub(crate) fn step_volume(&mut self, step: f64) {
        let delta = if step > 0. { 5 } else { -5 };
        self.dispatch(Action::Volume(self.lib.volume.saturating_add_signed(delta)));
    }
    pub fn dispatch(&mut self, a: Action) {
        use Action::*;
        if self.menu.panel == Panel::Organize && !matches!(a, DropFiles(_)) {
            self.manager_action(a);
            self.sync();
            return;
        }
        if self.browser.is_some() {
            self.browser_action(a);
            self.sync();
            return;
        }
        if self.dialog.is_some()
            && !matches!(a, ControlsHover(_) | ControlsFocus(_) | Leave | CancelSeek)
        {
            return;
        }
        if self.menu.panel.is_popup()
            && matches!(
                a,
                OpenMenu
                    | Previous
                    | Back
                    | Toggle
                    | Forward
                    | Next
                    | Stop
                    | Mute
                    | Speed
                    | Playlist
                    | Menu
                    | Fullscreen
                    | Volume(_)
                    | Scrub(_)
                    | Seek(_)
            )
        {
            self.show(Panel::Closed);
            self.sync();
            return;
        }
        if matches!(self.menu.panel, Panel::Name(_))
            && !matches!(a, Key(_) | Text(_) | Pointer(..) | ActivateRow(..))
        {
            return;
        }
        if self.menu.help.has_native_window() && matches!(a, Surface(..) | Pointer(..) | Scroll(_))
        {
            return;
        }
        if self.menu.panel == Panel::Help
            && !matches!(
                a,
                Key(_)
                    | Text(_)
                    | Pointer(..)
                    | Surface(..)
                    | Scroll(_)
                    | Motion
                    | Leave
                    | ControlsHover(_)
                    | ControlsFocus(_)
                    | CancelSeek
                    | ExitFullscreen
                    | Help
            )
        {
            return;
        }
        self.handle_action(a)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn desktop_command(&mut self, action: Action) {
        if (self.browser.is_some()
            || self.dialog.is_some()
            || matches!(
                self.menu.panel,
                Panel::Help | Panel::Name(_) | Panel::Organize | Panel::Delete(_)
            ))
            && (matches!(
                action,
                Action::Stop | Action::Next | Action::Previous | Action::Fullscreen
            ) || self.session.is_none() && matches!(action, Action::Play | Action::Toggle))
        {
            return;
        }
        self.handle_action(action);
    }

    pub(crate) fn handle_action(&mut self, a: Action) {
        use Action::*;
        if let Scroll(n) | VolumeStep(n) = a {
            if !n.is_finite() || n == 0. {
                return;
            }
            #[cfg(target_os = "linux")]
            if !self.accept_scroll(n > 0.) {
                return;
            }
        }
        match (&a, &self.session) {
            (Play, Some(s)) if !s.paused => return,
            (Play, None) if self.play_target().is_none() => return,
            (Pause, Some(s)) if s.paused => return,
            (Pause, None) => return,
            _ => {}
        }
        let (t, d) = self.times();
        if matches!(
            a,
            Motion | Pointer(..) | Surface(..) | ControlsHover(_) | Hover(_) | Scrub(_)
        ) {
            self.last_motion = Instant::now();
        }
        if matches!(a, Pointer(..) | Seek(_) | Scrub(_) | Volume(_)) {
            self.state.focus = None;
        }
        if !matches!(
            a,
            Motion
                | Hint(_)
                | Hover(_)
                | Leave
                | Scroll(_)
                | Pointer(..)
                | ActivateRow(..)
                | Key(_)
                | Surface(..)
                | ControlsHover(_)
                | ControlsFocus(_)
                | Scrub(_)
                | CancelSeek
        ) {
            self.menu.rows_cache = None
        }
        match a {
            Hint(c) if self.menu.panel == Panel::Closed => self.toast(c.tooltip(&self.state)),
            Hint(_) => {}
            Motion => {}
            ControlsHover(over) => self.hover_controls(over),
            ControlsFocus(focused) => self.interaction.controls_focus = focused,
            Surface(event, x, y) => self.surface_event(event, x, y),
            Scrub(f) if f.is_finite() && d > 0. => {
                self.interaction.scrub = Some(f.clamp(0., 1.));
                self.preview_at(f, d);
            }
            Scrub(_) => {}
            CommitSeek | CancelSeek => {
                if let Some(f) = self.interaction.scrub.take()
                    && matches!(a, CommitSeek)
                    && d > 0.
                {
                    self.seek(f * d);
                }
                self.preview.clear();
                self.dirty = true;
            }
            Hover(frac) if frac.is_finite() && d > 0. => self.preview_at(frac, d),
            Leave if self.interaction.scrub.is_some() => {}
            Leave => {
                self.preview.clear();
                self.dirty = true
            }
            ActivateRow(index, label) => {
                if let Some(row) = self
                    .menu
                    .rows_cache
                    .as_ref()
                    .and_then(|rows| rows.get(index))
                    && row.enabled
                    && row.label == label
                {
                    self.pick(row.choice.clone());
                }
            }
            Pointer(x, y) => self.click(x, y),
            Scroll(n) if self.menu.panel != Panel::Closed => self.page(n < 0.),
            Scroll(_) => {}
            VolumeStep(n) => self.step_volume(n),
            History => self.show(Panel::History),
            Help => self.show(Panel::Help),
            CycleOrder => {
                let orders = Order::ALL;
                let index = orders
                    .iter()
                    .position(|o| *o == self.lib.order)
                    .unwrap_or_default();
                self.lib.set_order(orders[(index + 1) % orders.len()]);
                self.toast(format!("播放顺序：{}", self.lib.order.label()));
            }
            Chapter(next) => self.chapter(next),
            ExitFullscreen => self.set_fullscreen(false),
            SubtitleDelay(delta) => self.shift(false, delta),
            AudioDelay(delta) => self.shift(true, delta),
            Info => {
                self.info = !self.info;
                self.dirty = true;
            }
            Subtitles => {
                let Some(session) = self.session.as_ref().filter(|s| s.has_text()) else {
                    return self.toast("当前没有字幕");
                };
                if self.lib.hide_subs
                    && let Some(sub) = &session.sub
                    && session.external_index().is_none()
                {
                    return self.reload(Some(sub.original.clone()));
                }
                self.lib.hide_subs = !self.lib.hide_subs;
                self.apply();
                self.persist();
                self.toast(if self.lib.hide_subs {
                    "字幕已隐藏"
                } else {
                    "字幕已开启"
                });
            }
            OnTop => {
                self.state.on_top = !self.state.on_top;
                self.toast(if self.state.on_top {
                    "窗口已置顶"
                } else {
                    "已取消窗口置顶"
                });
            }
            Step(forward) => self.step(forward),
            LoopMark => self.mark(),
            Screenshot => self.screenshot(),
            OpenMenu | Open => self.choose(Picker::Media(self.lib.lists[self.browsed_index()].id)),
            Folder => self.choose(Picker::Append(self.lib.lists[self.browsed_index()].id)),
            Files(p) => self.open_files(p),
            DropFiles(p) => self.drop_files(p),
            Toggle | Play | Pause => {
                if let Some(s) = &mut self.session {
                    if let Err(e) = s.pause(!s.paused) {
                        self.toast(e.to_string())
                    } else if s.paused {
                        self.save()
                    }
                } else if let Some(list) = self.play_target() {
                    self.lib.active = list;
                    if let Some(file) = self.browsed_file(list) {
                        self.choose_file(file);
                    } else {
                        self.clear_cursor();
                        self.play_selected(list, StartFrom::Resume)
                    }
                }
            }
            Previous => self.advance(false, false),
            Next => self.advance(true, false),
            Stop => self.stop(),
            Forward => self.seek_relative(t + 15.),
            Back => self.seek_relative(t - 15.),
            Seek(f) if f.is_finite() && d > 0. => self.seek(f.clamp(0., 1.) * d),
            Seek(_) | Hover(_) => {}
            Volume(v) => self.set_volume(v),
            Mute if self.lib.volume == 0 => self.set_volume(self.volume_before_mute),
            Mute => {
                self.volume_before_mute = self.lib.volume;
                self.set_volume(0);
            }
            Slower => {
                if let Some(rate) = SPEEDS.into_iter().rfind(|&r| r < self.lib.rate()) {
                    self.change_rate(rate)
                }
            }
            Faster => {
                if let Some(rate) = SPEEDS.into_iter().find(|&r| r > self.lib.rate()) {
                    self.change_rate(rate)
                }
            }
            Speed => self.show(Panel::Speed),
            Playlist => self.show(Panel::List),
            Menu => {
                self.interaction.menu_origin = None;
                self.show(Panel::Main);
            }
            Fullscreen => {
                if self.state.fullscreen || self.has_video() {
                    self.set_fullscreen(!self.state.fullscreen)
                } else {
                    self.toast(if self.opts.audio_only {
                        "仅音频模式下不可全屏"
                    } else {
                        "当前媒体没有视频画面"
                    });
                }
            }
            Key(k) => self.key(&k),
            Text(s) => {
                if self.menu.panel == Panel::Help {
                    self.help_text(&s);
                } else if matches!(self.menu.panel, Panel::Name(_)) {
                    let mut input = s.chars().filter(|c| !c.is_control()).peekable();
                    if input.peek().is_some() && std::mem::take(&mut self.menu.select_name) {
                        self.menu.draft.clear();
                    }
                    let mut remaining =
                        32767usize.saturating_sub(self.menu.draft.encode_utf16().count());
                    self.menu.draft.extend(input.take_while(|c| {
                        if c.len_utf16() > remaining {
                            return false;
                        }
                        remaining -= c.len_utf16();
                        true
                    }));
                    self.menu.rows_cache = None;
                    self.dirty = true
                }
            }
        }
        self.sync();
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        self.track_window();
        self.save()
    }
}

#[cfg(test)]
#[path = "playback_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "ui_tests.rs"]
mod ui_tests;
