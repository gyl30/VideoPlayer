use super::{Loop, Player};
use crate::{
    Action,
    library::ListId,
    menu::{Choice, Panel},
    view::Layout,
};
use player_ui::SurfaceEvent;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

struct TreeCursor {
    list: ListId,
    file: Option<PathBuf>,
}

#[derive(Default)]
pub(crate) struct Interaction {
    pub(super) controls_hover: bool,
    edge_leave: Option<Instant>,
    bar_exit: Option<Instant>,
    pub(crate) menu_origin: Option<(f64, f64)>,
    pub(crate) volume_hint: Option<Instant>,
    pub(crate) over_drawer: bool,
    pub(super) controls_focus: bool,
    pub(super) scrub: Option<f64>,
    restore_playlist: bool,
    pub(crate) hidden_list_scroll: Option<usize>,
    cursor: Option<TreeCursor>,
    slide: Option<Instant>,
    pub(crate) closing: Option<crate::menu::Menu>,
    split_grab: Option<f64>,
    pub(crate) split_hover: bool,
    pub(crate) split_click: bool,
    pub(crate) open_hover: Option<crate::view::OpenTarget>,
}

impl Interaction {
    const SLIDE: Duration = Duration::from_millis(160);
    pub(crate) fn offset(&self) -> f64 {
        let Some(start) = self.slide else {
            return 0.;
        };
        let remaining = (1. - start.elapsed().div_duration_f64(Self::SLIDE))
            .max(0.)
            .powi(3);
        if self.closing.is_some() {
            1. - remaining
        } else {
            remaining
        }
    }
}
impl Player {
    /// 用此间隔安排下一次刷新。
    pub fn refresh_interval(&self) -> Duration {
        if self
            .session
            .as_ref()
            .is_some_and(crate::engine::Session::awaiting_seek_frame)
        {
            return Duration::from_millis(6);
        }
        let moving = self.last_motion.elapsed() < Duration::from_millis(300);
        let active = self.interaction.scrub.is_some()
            || self.interaction.slide.is_some()
            || (self.preview.fraction.is_some() && moving)
            || self.deferred_seek.is_some();
        if active {
            return Duration::from_millis(13);
        }
        if self.state.video && !self.state.paused {
            if self.state.fullscreen
                && let Some(delay) = self
                    .session
                    .as_ref()
                    .and_then(crate::engine::Session::until_frame)
            {
                return delay;
            }
            let fps = self
                .session
                .as_ref()
                .and_then(|s| s.details.fps)
                .unwrap_or(30.);
            let ms = (800. / (fps * self.lib.rate())).clamp(12., 33.);
            return Duration::from_millis(ms as u64);
        }
        if self.state.menu_open || moving {
            return Duration::from_millis(25);
        }
        Duration::from_millis(50)
    }

    pub(crate) fn replace_panel(&mut self, target: Panel) {
        let was_open = self.menu.panel.is_playlist();
        if self.menu.panel == Panel::List && !target.is_playlist() {
            self.interaction.hidden_list_scroll = Some(self.menu.scroll);
        }
        let animate = self.state.fullscreen && (was_open != target.is_playlist());
        self.interaction.split_grab = None;
        self.interaction.split_hover = false;
        self.interaction.split_click = false;
        self.interaction.slide = animate.then(Instant::now);
        self.interaction.closing = if animate && target == Panel::Closed {
            self.cache_rows();
            Some(std::mem::take(&mut self.menu))
        } else {
            self.menu = Default::default();
            None
        };
    }
    pub fn handle_close_request(&mut self) -> bool {
        if self.state.modal && !self.state.help_open {
            self.dispatch(Action::Key("escape".into()));
        } else if self.menu.panel == Panel::Help {
            self.show(Panel::Closed);
            self.sync();
        } else if self.state.fullscreen {
            self.dispatch(Action::ExitFullscreen);
        } else {
            return false;
        }
        true
    }

    pub(crate) fn set_fullscreen(&mut self, fullscreen: bool) {
        if self.state.fullscreen == fullscreen {
            return;
        }
        if fullscreen {
            self.interaction.restore_playlist = self.menu.panel.is_playlist();
            self.show(Panel::Closed);
        }
        self.state.fullscreen = fullscreen;
        if !fullscreen {
            self.show(Panel::Closed);
            if std::mem::take(&mut self.interaction.restore_playlist) {
                self.show(Panel::List);
            }
        }
        self.interaction.controls_hover = false;
        self.interaction.bar_exit = None;
        self.interaction.edge_leave = None;
        self.interaction.volume_hint = None;
        self.interaction.over_drawer = false;
        self.state.focus = None;
        self.state.controls = !fullscreen;
        self.last_motion = Instant::now();
        self.interaction.controls_focus = false;
        self.dirty = true;
    }

    pub(super) fn controls_visible(&self) -> bool {
        !self.state.fullscreen
            || self.interaction.controls_hover
            || self.interaction.controls_focus
            || self.interaction.scrub.is_some()
            || self.state.focus.is_some()
            || self
                .interaction
                .edge_leave
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
            || self.state.controls && (self.menu.panel.is_popup() || self.state.modal)
    }

    pub(super) fn hover_controls(&mut self, over: bool) {
        if over {
            self.interaction.edge_leave = None;
            self.interaction.bar_exit = None;
        } else if self.interaction.controls_hover {
            // 窗口可能先收到控件离开事件，下一个画面事件才带有指针坐标。
            self.interaction.bar_exit = Some(Instant::now());
        }
        self.interaction.controls_hover = over;
    }

    pub(super) fn sync_surface(&mut self, duration: f64) {
        if let Some(start) = self.interaction.slide {
            self.dirty = true;
            if start.elapsed() >= Interaction::SLIDE
                || !self.state.fullscreen
                || self.session.is_none()
            {
                self.interaction.slide = None;
                self.interaction.closing = None;
            }
        }
        if self.menu.panel != Panel::Closed {
            self.cache_rows();
        }
        self.sync_accessible_rows();
        let state = &mut self.state;
        state.playlist_open = self.menu.panel.is_playlist();
        let timeline = &mut state.timeline;
        timeline.chapters.clear();
        if duration > 0.
            && let Some(session) = &self.session
        {
            timeline.chapters.extend(
                session
                    .chapters
                    .iter()
                    .map(|(t, _)| t / duration)
                    .filter(|&f| f > 0. && f < 1.),
            );
        }
        let ratio = |time: f64| (duration > 0.).then(|| (time / duration).clamp(0., 1.));
        (timeline.a, timeline.b) = match self.ab {
            Loop::Off => (None, None),
            Loop::Start(a) => (ratio(a), None),
            Loop::Range(a, b) => (ratio(a), ratio(b)),
        };
        let row = self
            .menu
            .rows_cache
            .as_ref()
            .and_then(|rows| rows.get(self.menu.hovered.or(self.menu.focus)?));
        let label = if let Some(row) = row {
            row.choice
                .path(&self.lib)
                .and_then(|path| path.to_str())
                .unwrap_or(&row.label)
        } else if state.title.is_empty() {
            self.interaction
                .open_hover
                .map_or("打开文件或文件夹", |target| target.label())
        } else {
            &state.title
        };
        if state.accessible_text != label {
            label.clone_into(&mut state.accessible_text);
        }
    }

    fn sync_accessible_rows(&mut self) {
        use player_ui::AccessibleRow;
        let Some(rows) = self
            .menu
            .rows_cache
            .as_deref()
            .filter(|_| self.menu.panel != Panel::Closed)
        else {
            self.state.accessible_rows.clear();
            return;
        };
        let first = self.menu.first_row();
        let end = if matches!(self.menu.panel, Panel::Help | Panel::Organize) {
            rows.len()
        } else {
            (first + Layout::new(self).capacity).min(rows.len())
        };
        let visible = &mut self.state.accessible_rows;
        let mut count = 0;
        for index in (0..self.menu.pinned().min(rows.len())).chain(first..end) {
            let row = &rows[index];
            let focused = self.menu.hovered.or(self.menu.focus) == Some(index);
            if let Some(item) = visible.get_mut(count) {
                item.index = index;
                if item.label != row.label {
                    item.label.clone_from(&row.label);
                }
                item.selected = row.selected;
                item.enabled = row.enabled;
                item.focused = focused;
            } else {
                visible.push(AccessibleRow {
                    index,
                    label: row.label.clone(),
                    selected: row.selected,
                    enabled: row.enabled,
                    focused,
                });
            }
            count += 1;
        }
        visible.truncate(count);
    }

    pub(super) fn preview_at(&mut self, fraction: f64, duration: f64) {
        let f = fraction.clamp(0., 1.);
        self.dirty |= self.preview.fraction != Some(f);
        self.preview.fraction = Some(f);
        if self.has_video()
            && let Some(session) = &self.session
        {
            self.preview.request(&session.path, f * duration);
        }
    }

    pub(super) fn surface_event(&mut self, event: SurfaceEvent, x: f64, y: f64) {
        use SurfaceEvent::*;
        if matches!(event, Up | Leave) && self.interaction.split_grab.take().is_some() {
            self.persist();
        }
        if self.menu.panel == Panel::Help {
            if x.is_finite() && y.is_finite() {
                self.cache_rows();
                self.dirty |= Layout::new(self).help_pointer(&mut self.menu, event, x, y);
            }
            return;
        }
        if self.menu.panel == Panel::List && self.interaction.split_grab.is_none() {
            self.cache_rows();
            if self.list_bar_event(event, x, y) {
                return;
            }
        }
        if event == Leave {
            self.menu.cancel_hover();
            self.dirty |= std::mem::take(&mut self.interaction.split_hover);
            self.dirty |= self.interaction.open_hover.take().is_some();
            self.dirty |= self.menu.hovered.take().is_some();
            return;
        }
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        if event == Move
            && self.state.fullscreen
            && matches!(self.menu.panel, Panel::Closed | Panel::List)
        {
            let distance =
                (1. - y) * f64::from(self.size.1) - f64::from(player_ui::layout::BAR_HEIGHT);
            let bottom = (0. ..=1.).contains(&x) && y <= 1. && distance <= 0.;
            self.hover_controls(bottom);
            if (0. ..=1.).contains(&x) && distance > 0. && distance <= 6. {
                if let Some(left) = self.interaction.bar_exit.take() {
                    self.interaction.edge_leave = Some(left);
                }
            } else {
                self.interaction.bar_exit = None;
                self.interaction.edge_leave = None;
            }
            let drawer = self.menu.panel == Panel::List
                && (self.state.controls || self.interaction.over_drawer)
                && (1. - x) * f64::from(self.size.0) < f64::from(self.lib.playlist_width);
            self.dirty |= self.interaction.over_drawer != drawer;
            self.interaction.over_drawer = drawer;
        }
        if event == Context
            && (self.menu.panel == Panel::Closed || Layout::new(self).in_viewport(self, x))
        {
            self.interaction.menu_origin = Some((x, y));
            self.show(Panel::Main);
            return;
        }
        if self.menu.panel == Panel::Closed {
            match event {
                Double => self.dispatch(Action::Fullscreen),
                Move if self.session.is_none() => {
                    let target = crate::view::OpenTarget::hit(self.size, x, y);
                    self.dirty |= target != self.interaction.open_hover;
                    self.interaction.open_hover = target;
                }
                _ => {}
            }
            return;
        }
        let layout = Layout::new(self);
        if event == Double && layout.in_viewport(self, x) {
            self.dispatch(Action::Fullscreen);
            return;
        }
        if event == Down {
            self.interaction.split_grab = layout.split_grab(x);
            self.interaction.split_click = self.interaction.split_grab.is_some();
            return;
        }
        if event == Move
            && let Some(grab) = self.interaction.split_grab
        {
            self.lib.playlist_width = layout.dragged_width(x, grab);
            self.dirty = true;
            return;
        }
        if matches!(event, Move | Up) {
            let hover = layout.split_grab(x).is_some();
            self.dirty |= self.interaction.split_hover != hover;
            self.interaction.split_hover = hover;
        }
        let index = layout
            .hit(x, y)
            .filter(|&i| i < layout.capacity)
            .map(|i| i + self.menu.first_row())
            .or_else(|| {
                (self.menu.panel == Panel::List)
                    .then(|| layout.playlist_header(x, y))
                    .flatten()
            });
        if event == Move {
            self.hover_menu(index, x, y);
            return;
        }
        self.cache_rows();
        if let Some(i) = index
            && let Some(row) = self.menu.rows_cache.as_ref().and_then(|rows| rows.get(i))
            && row.enabled
        {
            match (event, &row.choice) {
                (Context, _) => self.context_at(i, true),
                (Double, Choice::Branch(_) | Choice::Play { .. })
                    if self.menu.panel == Panel::List =>
                {
                    self.menu.focus = Some(i);
                    self.pick(row.choice.clone())
                }
                (Range | Toggle, Choice::Play { .. }) if self.menu.panel == Panel::List => {
                    self.menu.focus = Some(i);
                    self.select_tree_row(i, event);
                }
                _ => {}
            }
        }
    }

    pub(crate) fn fold_list(&mut self, list: usize, collapsed: bool) {
        self.browse_list(list);
        self.lib.lists[list].collapsed = collapsed;
        self.menu.rows_cache = None;
        self.menu.hovered = None;
        self.cache_rows();
        self.menu.focus = self
            .menu
            .rows_cache
            .as_ref()
            .unwrap()
            .iter()
            .position(|row| matches!(row.choice, Choice::Branch(i) if i == list));
        self.menu.reveal_focus(Layout::new(self).capacity);
        self.dirty = true;
        self.menu.list_keyboard_focus = true;
        self.persist();
    }

    pub(crate) fn browsed_index(&self) -> usize {
        self.interaction
            .cursor
            .as_ref()
            .and_then(|cursor| self.lib.index_of(cursor.list))
            .unwrap_or(self.lib.active)
    }

    pub(crate) fn browsed_file(&self, index: usize) -> Option<usize> {
        let cursor = self.interaction.cursor.as_ref()?;
        let entry = &self.lib.lists[index];
        let path = cursor.file.as_ref()?;
        if cursor.list != entry.id {
            return None;
        }
        entry.files.iter().position(|p| p == path)
    }

    pub(crate) fn clear_cursor(&mut self) {
        self.interaction.cursor = None;
        self.interaction.hidden_list_scroll = None;
        self.menu.marked.clear();
        self.menu.anchor = None;
    }

    fn browse_list(&mut self, list: usize) {
        self.interaction.cursor = Some(TreeCursor {
            list: self.lib.lists[list].id,
            file: None,
        });
        self.menu.marked.clear();
        self.menu.anchor = None;
    }

    pub(crate) fn select_tree_row(&mut self, index: usize, event: SurfaceEvent) {
        let Some(row) = self
            .menu
            .rows_cache
            .as_ref()
            .and_then(|rows| rows.get(index))
        else {
            return;
        };
        match row.choice {
            Choice::Branch(list) => self.browse_list(list),
            Choice::Play { list, file } => {
                let entry = &self.lib.lists[list];
                self.interaction.cursor = Some(TreeCursor {
                    list: entry.id,
                    file: Some(entry.files[file].clone()),
                });
                let m = &mut self.menu;
                if event == SurfaceEvent::Range {
                    let anchor = m.anchor.unwrap_or(index);
                    m.marked = (anchor.min(index)..=anchor.max(index))
                        .filter_map(|row| m.file_at(row))
                        .collect();
                } else {
                    m.anchor = Some(index);
                    if event != SurfaceEvent::Toggle {
                        m.marked.clear();
                    }
                    if !m.marked.remove(&(list, file)) {
                        m.marked.insert((list, file));
                    }
                }
            }
            _ => {}
        }
        self.dirty = true;
    }

    pub(crate) fn context_at(&mut self, i: usize, popup: bool) {
        let Some(row) = self.menu.rows_cache.as_ref().and_then(|rows| rows.get(i)) else {
            return;
        };
        if let Some(mut panel) = row.choice.context(self.menu.panel) {
            self.menu.focus = Some(i);
            match row.choice {
                Choice::Branch(list) => self.browse_list(list),
                Choice::Play { list, file } => {
                    if list != self.browsed_index() || !self.menu.marked.contains(&(list, file)) {
                        self.select_tree_row(i, SurfaceEvent::Down);
                    }
                    if popup {
                        panel = Panel::FileContext(file);
                    }
                }
                _ => {}
            }
            self.push_panel(panel);
        }
    }

    pub(crate) fn playlist_key(&mut self, key: &str) -> bool {
        if matches!(key, "menu" | "shift+f10")
            && let Some(i) = self.menu.focus
        {
            self.context_at(i, true);
            return true;
        }
        if self.menu.panel != Panel::List {
            return false;
        }
        let browsed = self.browsed_index();
        match key {
            "left" | "right" => {
                let Some(row) = self
                    .menu
                    .focus
                    .and_then(|i| self.menu.rows_cache.as_ref()?.get(i))
                else {
                    return false;
                };
                match row.choice {
                    Choice::Branch(list) if self.lib.lists[list].collapsed == (key == "right") => {
                        self.fold_list(list, key == "left")
                    }
                    Choice::Branch(_) => {}
                    Choice::Play { list, file } if key == "left" => {
                        self.menu.focus = self.menu.focus.map(|i| i.saturating_sub(file + 1));
                        self.menu.reveal_focus(Layout::new(self).capacity);
                        self.browse_list(list);
                    }
                    _ => return false,
                }
            }
            "ctrl+a" => {
                self.menu.marked = self
                    .menu
                    .rows_cache
                    .iter()
                    .flatten()
                    .filter_map(|row| match row.choice {
                        Choice::Play { list, file } => Some((list, file)),
                        _ => None,
                    })
                    .collect();
                if self
                    .menu
                    .focused_file()
                    .is_none_or(|(list, _)| list != browsed)
                    && let Some(rows) = &self.menu.rows_cache
                    && let Some(i) = rows.iter().position(
                        |r| matches!(r.choice, Choice::Play { list, .. } if list == browsed),
                    )
                {
                    self.menu.focus = Some(i);
                    self.menu.reveal_focus(Layout::new(self).capacity);
                }
            }
            "delete" => {
                if self
                    .menu
                    .focused_file()
                    .is_some_and(|(list, _)| list == browsed)
                    && !self.menu.marked.is_empty()
                {
                    self.pick(Choice::RemoveMarked)
                }
            }
            "shift+up" | "shift+down" => {
                let Some(i) = self.menu.focus else {
                    return true;
                };
                let j = if key == "shift+up" {
                    i.saturating_sub(1)
                } else {
                    i + 1
                };
                if self.menu.file_at(j).is_some() {
                    self.menu.anchor.get_or_insert(i);
                    self.select_tree_row(j, SurfaceEvent::Range);
                    self.menu.focus = Some(j);
                    self.menu.reveal_focus(Layout::new(self).capacity);
                }
            }
            _ => return false,
        }
        self.dirty = true;
        true
    }
}
