mod dialog;
#[path = "../../desktop/drops.rs"]
mod drops;
mod title;
mod volume;
use std::{cell::Cell, rc::Rc, sync::Arc, time::Duration};

use floem::{
    Application, ViewId, WindowIdExt,
    action::exec_after,
    close_window,
    context::PaintCx,
    event::{Event, EventListener},
    ext_event::create_ext_action,
    keyboard::{Key, KeyEvent},
    kurbo::{Point, Rect, Size},
    new_window,
    peniko::{Blob, Format, Image},
    prelude::*,
    reactive::Scope,
    window::{Fullscreen, WindowConfig, WindowId, WindowLevel},
};
use floem_renderer::{Img, Renderer};
use player_accessibility::{Bridge, Command as Accessible};
use player_core::{
    Action, Control, Player, State,
    ui::{self, SurfaceEvent},
};

fn rgb(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    Color::rgb8(r, g, b)
}
// Wayland 不支持隐藏窗口，暂停普通窗口的输入队列，避免积压鼠标事件。
type Actions = RwSignal<Option<Vec<Input>>>;

enum Input {
    Command(Action),
    Dialog(Action),
    #[cfg(target_os = "linux")]
    DialogOpened(u32),
    Key(KeyEvent),
}

fn dispatch(actions: Actions, action: Action) {
    enqueue(actions, Input::Command(action));
}

fn enqueue(actions: Actions, action: Input) {
    actions.update(|queue| {
        if let Some(list) = queue {
            list.push(action);
        }
    });
}

fn image(frame: player_core::Frame) -> Image {
    Image::new(
        Blob::new(Arc::new(frame.rgba)),
        Format::Rgba8,
        frame.width,
        frame.height,
    )
}

#[cfg(target_os = "linux")]
fn using_wayland() -> bool {
    std::env::var("WAYLAND_DISPLAY").is_ok_and(|name| !name.is_empty())
}

#[cfg(target_os = "linux")]
fn xid(window: WindowId) -> Option<u32> {
    if using_wayland() {
        None
    } else {
        u32::try_from(u64::from(window)).ok()
    }
}

struct Picture {
    id: ViewId,
    frame: RwSignal<Option<Image>>,
}

impl View for Picture {
    fn id(&self) -> ViewId {
        self.id
    }

    fn paint(&mut self, cx: &mut PaintCx) {
        if let Some(img) = self.frame.get_untracked() {
            let hash = img.data.id().to_le_bytes();
            cx.draw_img(Img { img, hash: &hash }, self.id.get_content_rect());
        }
    }
}

struct Marks {
    id: ViewId,
    state: RwSignal<State>,
}

impl View for Marks {
    fn id(&self) -> ViewId {
        self.id
    }

    fn paint(&mut self, cx: &mut PaintCx) {
        let rect = self.id.get_content_rect();
        let x = |v: f64| (rect.width() * v).min((rect.width() - 2.).max(0.));
        self.state.with_untracked(|state| {
            let colors = state.colors();
            let accent = rgb(colors.accent);
            if let Some((a, b)) = state.timeline.a.zip(state.timeline.b) {
                cx.fill(&Rect::new(x(a), 0., x(b).max(x(a) + 2.), 2.), accent, 0.);
            }
            for (value, label) in state.timeline.markers() {
                let (top, color) = if label.is_empty() {
                    (rect.height() - 3., rgb(colors.text))
                } else {
                    (0., accent)
                };
                cx.fill(
                    &Rect::new(x(value), top, x(value) + 2., rect.height()),
                    color,
                    0.,
                );
            }
        });
    }
}

struct Session {
    player: Player,
    #[cfg(target_os = "linux")]
    drop_target: Option<player_x11::xdnd::Target>,
    access: Bridge,
    frame: Option<Image>,
    size: Size,
    normal: Option<SuspendedWindow>,
    dialog: Option<dialog::Dialog>,
}

struct SuspendedWindow {
    window: WindowId,
    resume: Box<dyn FnOnce(Session)>,
}

impl SuspendedWindow {
    fn hide(window: WindowId, panel: Panel) -> Self {
        // exec_after 会捕获当前窗口。恢复时先回到普通窗口的上下文，
        // 保证焦点和输入法操作仍发给正确窗口。播放会话只在 UI 线程交接。
        let slot = Rc::new(Cell::new(None::<Session>));
        let receiver = slot.clone();
        let wake = create_ext_action(panel.scope, move |()| {
            let Some(mut session) = receiver.take() else {
                return;
            };
            panel.actions.set(Some(Vec::new()));
            panel.frame.set(session.frame.clone());
            panel.picture.request_paint();
            window.set_visible(true);
            floem::action::focus_window();
            #[cfg(target_os = "linux")]
            session.attach_drop_target(window);
            session.schedule(window, panel);
        });
        panel.actions.set(None);
        window.set_visible(false);
        Self {
            window,
            resume: Box::new(move |session| {
                slot.set(Some(session));
                wake(());
            }),
        }
    }
}

#[derive(Clone, Copy)]
struct Panel {
    scope: Scope,
    state: RwSignal<State>,
    actions: Actions,
    dropped: RwSignal<drops::FileDrop>,
    frame: RwSignal<Option<Image>>,
    picture: ViewId,
    composing: RwSignal<bool>,
    focused: RwSignal<bool>,
    maximized: RwSignal<bool>,
    scrolling: RwSignal<bool>,
    title_tick: RwSignal<()>,
}

impl Session {
    fn config(&self) -> WindowConfig {
        let state = self.player.state();
        let mut config = WindowConfig::default()
            .title(state.window_title())
            .show_titlebar(cfg!(target_os = "macos"))
            .size(self.size);
        if state.fullscreen {
            config = config.fullscreen(Fullscreen::Borderless(None));
        }
        if state.on_top {
            config = config.window_level(WindowLevel::AlwaysOnTop);
        }
        config
    }

    fn restore(mut self) {
        if let Some(normal) = self.normal.take() {
            self.player.dispatch(Action::ExitFullscreen);
            (normal.resume)(self);
        }
    }

    fn raise(&self, window: WindowId) {
        #[cfg(target_os = "linux")]
        if let Some(id) = xid(self
            .dialog
            .as_ref()
            .and_then(dialog::Dialog::window)
            .unwrap_or(window))
        {
            match player_x11::activate(id) {
                Ok(()) => return,
                Err(error) => eprintln!("激活播放器窗口失败 {error}"),
            }
        }
        window.minimized(false);
        floem::action::focus_window();
    }

    fn schedule(mut self, window: WindowId, panel: Panel) {
        exec_after(Duration::from_millis(33), move |_| {
            if self
                .normal
                .as_ref()
                .is_some_and(|normal| normal.window.root_view().is_none())
            {
                close_window(window);
                return;
            }
            let Some(Some(actions)) = panel
                .actions
                .try_update(|queue| queue.as_mut().map(std::mem::take))
            else {
                // 系统关闭全屏窗口时 Floem 在 WindowClosed 后释放其信号。
                self.restore();
                return;
            };
            let flags = panel
                .state
                .with_untracked(|state| (state.fullscreen, state.on_top));
            #[cfg(target_os = "linux")]
            let cursor_visible = panel.state.with_untracked(|state| state.controls);
            #[cfg(target_os = "linux")]
            if let Some(target) = &mut self.drop_target {
                match target.poll(player_core::accepts_drop) {
                    Ok(Some(paths)) => self.player.dispatch(Action::DropFiles(paths)),
                    Ok(None) => {}
                    Err(error) => eprintln!("读取拖放文件失败 {error}"),
                }
            }
            if let Some(action) = panel.dropped.try_update(drops::FileDrop::take).flatten() {
                self.player.dispatch(action);
            }
            let redraw_dialog = !actions.is_empty();
            for input in actions {
                match input {
                    #[cfg(target_os = "linux")]
                    Input::DialogOpened(id) => self.player.watch_winit_buttons(id),
                    Input::Command(_) if self.dialog.is_some() => {}
                    Input::Dialog(_) if !self.player.state().help_open => {}
                    Input::Dialog(action) | Input::Command(action) => self.player.dispatch(action),
                    Input::Key(key) => handle_key(&mut self.player, key),
                }
            }
            let picture = panel.picture.layout_rect();
            let size = picture.size();
            if size.width > 0. && size.height > 0. {
                let window_width = size.width + 2. * picture.x0;
                self.player.resize_in_window(
                    size.width as u32,
                    size.height as u32,
                    window_width as u32,
                );
            }
            self.access.focus(panel.focused.get_untracked());
            let title =
                (!flags.0 && !cfg!(target_os = "macos")).then(|| panel.maximized.get_untracked());
            match self.access.update(self.player.state(), title) {
                Some(Accessible::Player(Action::Help)) if self.dialog.is_some() => {
                    self.player.dispatch(Action::Help)
                }
                Some(_) if self.dialog.is_some() => {}
                Some(Accessible::Player(action)) => self.player.dispatch(action),
                Some(Accessible::Window(button)) => title::activate(window, button),
                None => {}
            }
            #[cfg(target_os = "linux")]
            self.player.attach_winit_window(xid(window));
            self.player.tick();
            // Floem 0.2 不暴露窗口句柄，按它使用的 floem-winit 0.29 的后端选择规则判断。
            #[cfg(target_os = "linux")]
            if self.player.state().on_top && using_wayland() {
                self.player.on_top_failed();
            }
            match self.player.take_window_request() {
                Some(player_core::WindowRequest::Raise) => self.raise(window),
                Some(player_core::WindowRequest::Quit) => {
                    if let Some(normal) = self.normal.take() {
                        close_window(normal.window);
                    }
                    close_window(window);
                    return;
                }
                None => {}
            }
            if !self.player.state().help_open {
                if self.dialog.take().is_some() {
                    floem::action::focus_window();
                }
            } else if self.dialog.is_none() || redraw_dialog {
                match self.player.detached_help_frame() {
                    Ok(first) => {
                        if let Some(dialog) = &self.dialog {
                            dialog.refresh(first);
                        } else {
                            let title = ui::title::Layout::for_theme(&self.player.state().theme);
                            self.dialog =
                                Some(dialog::Dialog::open(window, panel.actions, first, title));
                        }
                    }
                    Err(error) => {
                        eprintln!("绘制快捷键说明失败 {error}");
                        self.player.handle_close_request();
                    }
                }
            }
            if let Some(frame) = self.player.frame() {
                self.frame = Some(image(frame));
                panel.frame.set(self.frame.clone());
                panel.picture.request_paint();
            }
            let state = self.player.state();
            // Floem 0.2 只允许在创建窗口时指定全屏与置顶，切换窗口时保留播放会话和最后一帧。
            if flags != (state.fullscreen, state.on_top) {
                if !flags.0
                    && let Some(size) = window.root_view().and_then(|root| root.get_size())
                    && size.width > 0.
                    && size.height > 0.
                {
                    self.size = size;
                }
                if flags.0 && !state.fullscreen && self.normal.is_some() {
                    close_window(window);
                    self.restore();
                    return;
                }
                let entering = !flags.0 && state.fullscreen;
                if entering {
                    self.normal = Some(SuspendedWindow::hide(window, panel));
                }
                let config = self.config();
                new_window(move |id| self.view(id), Some(config));
                if !entering {
                    close_window(window);
                }
                return;
            }
            #[cfg(target_os = "linux")]
            if cursor_visible != state.controls {
                floem_winit::window::set_cursor_visible(window, state.controls);
            }
            if panel
                .state
                .with_untracked(|old| old.editing != state.editing)
            {
                panel.composing.set(false);
                floem::action::set_ime_allowed(state.editing);
                if state.editing {
                    let (x, y) = ui::layout::name_input_origin(size.width);
                    let top = if state.fullscreen || cfg!(target_os = "macos") {
                        0.
                    } else {
                        f64::from(ui::title::Layout::for_theme(&state.theme).height)
                    };
                    let inset = picture.x0;
                    floem::action::set_ime_cursor_area(
                        Point::new(x + inset, y + top),
                        Size::new(1., 32.),
                    );
                }
            }
            if panel.state.with_untracked(|old| old != state) {
                panel.state.set(state.clone());
            } else if panel.scrolling.get_untracked() {
                panel.title_tick.set(());
            }
            self.schedule(window, panel);
        });
    }

    #[cfg(target_os = "linux")]
    fn attach_drop_target(&mut self, window: WindowId) {
        if let Some(id) = xid(window) {
            self.drop_target = player_x11::xdnd::Target::new(id)
                .map_err(|e| eprintln!("初始化拖放失败 {e}"))
                .ok();
        }
    }

    fn view(mut self, window: WindowId) -> impl IntoView {
        #[cfg(target_os = "linux")]
        floem_winit::window::set_minimum_size(
            window,
            floem_winit::dpi::LogicalSize::new(ui::layout::MIN_WIDTH, ui::layout::MIN_HEIGHT),
        );
        #[cfg(target_os = "linux")]
        self.attach_drop_target(window);
        let panel = Panel {
            scope: Scope::current(),
            state: create_rw_signal(self.player.state().clone()),
            actions: create_rw_signal(Some(Vec::new())),
            dropped: create_rw_signal(Default::default()),
            frame: create_rw_signal(self.frame.clone()),
            picture: ViewId::new(),
            composing: create_rw_signal(false),
            focused: create_rw_signal(false),
            maximized: create_rw_signal(window.is_maximized()),
            scrolling: create_rw_signal(false),
            title_tick: create_rw_signal(()),
        };
        self.schedule(window, panel);
        let actions = panel.actions;
        let picture = Picture {
            id: panel.picture,
            frame: panel.frame,
        }
        .style(|s| {
            s.width_full()
                .flex_grow(1_f32)
                .height(0.)
                .background(Color::BLACK)
        })
        .on_event_stop(EventListener::PointerDown, move |event| {
            if let Event::PointerDown(e) = event {
                let rect = panel.picture.layout_rect();
                let (x, y) = (e.pos.x / rect.width(), e.pos.y / rect.height());
                if e.button.is_secondary() {
                    dispatch(actions, Action::Surface(SurfaceEvent::Context, x, y));
                } else if e.button.is_primary() {
                    panel.picture.request_active();
                    dispatch(actions, Action::Surface(SurfaceEvent::Down, x, y));
                    dispatch(
                        actions,
                        if e.modifiers.control() || e.modifiers.meta() {
                            Action::Surface(SurfaceEvent::Toggle, x, y)
                        } else if e.modifiers.shift() {
                            Action::Surface(SurfaceEvent::Range, x, y)
                        } else if e.count == 2 {
                            Action::Surface(SurfaceEvent::Double, x, y)
                        } else {
                            Action::Pointer(x, y)
                        },
                    );
                }
            }
        })
        .on_event_stop(EventListener::PointerUp, move |event| {
            if let Event::PointerUp(e) = event
                && e.button.is_primary()
            {
                let rect = panel.picture.layout_rect();
                dispatch(
                    actions,
                    Action::Surface(
                        SurfaceEvent::Up,
                        e.pos.x / rect.width(),
                        e.pos.y / rect.height(),
                    ),
                );
            }
        })
        .on_event_stop(EventListener::PointerMove, move |event| {
            if let Some(p) = event.point() {
                let rect = panel.picture.layout_rect();
                dispatch(
                    actions,
                    Action::Surface(SurfaceEvent::Move, p.x / rect.width(), p.y / rect.height()),
                );
            }
        })
        .on_event_cont(EventListener::PointerLeave, move |_| {
            dispatch(actions, Action::Surface(SurfaceEvent::Leave, 0., 0.))
        });
        let content = v_stack((picture, controls(panel))).style(move |s| {
            let window = ui::title::WindowState {
                active: panel.focused.get(),
                maximized: panel.maximized.get(),
                ..Default::default()
            };
            let frame = panel.state.with(|state| {
                window.frame(&state.theme, state.fullscreen || cfg!(target_os = "macos"))
            });
            let inset = f64::from(frame.width);
            s.width_full()
                .background(rgb(frame.color))
                .padding_horiz(inset)
                .padding_bottom(inset)
                .height(0.)
                .flex_grow(1_f32)
                .color(Color::WHITE)
                .font_size(14.)
        });
        title::decorate(window, panel, content)
            .style(|s| s.size_full())
            .window_title(move || panel.state.with(State::window_title))
            .on_event_stop(EventListener::ImePreedit, move |event| {
                if let Event::ImePreedit { text, .. } = event {
                    panel
                        .composing
                        .set(panel.state.with_untracked(|s| s.editing) && !text.is_empty());
                }
            })
            .on_event_stop(EventListener::ImeCommit, move |event| {
                panel.composing.set(false);
                if let Event::ImeCommit(text) = event {
                    dispatch(actions, Action::Text(text.clone()));
                }
            })
            .on_event_cont(EventListener::ImeDisabled, move |_| {
                panel.composing.set(false)
            })
            .on_event_cont(EventListener::WindowGotFocus, move |_| {
                panel.focused.set(true)
            })
            .on_event_cont(EventListener::WindowLostFocus, move |_| {
                panel.focused.set(false);
                panel.composing.set(false);
                dispatch(actions, Action::CancelSeek);
                dispatch(actions, Action::ControlsHover(false));
                dispatch(actions, Action::ControlsFocus(false));
                dispatch(actions, Action::Surface(SurfaceEvent::Leave, 0., 0.));
            })
            .on_event_stop(EventListener::KeyDown, move |event| {
                if let Event::KeyDown(key) = event
                    && !panel.composing.get_untracked()
                {
                    enqueue(actions, Input::Key(key.clone()));
                }
            })
            .on_event_stop(EventListener::DroppedFile, move |event| {
                if let Event::DroppedFile(drop) = event
                    && actions.with_untracked(Option::is_some)
                {
                    panel.dropped.update(|files| files.push(drop.path.clone()));
                }
            })
            .on_event_stop(EventListener::PointerWheel, move |event| {
                if let Event::PointerWheel(wheel) = event {
                    dispatch(actions, Action::Scroll(-wheel.delta.y));
                }
            })
    }
}

fn handle_key(player: &mut Player, event: KeyEvent) {
    let ctrl = event.modifiers.control() || event.modifiers.meta();
    if player.text_input()
        && !ctrl
        && let Some(text) = &event.key.text
        && !text.chars().any(char::is_control)
    {
        player.dispatch(Action::Text(text.to_string()));
        return;
    }
    let name = match &event.key.logical_key {
        Key::Character(s) => {
            if s == " " {
                "Space".into()
            } else {
                s.to_uppercase()
            }
        }
        Key::Named(name) => format!("{name:?}").trim_start_matches("Arrow").to_owned(),
        _ => return,
    };
    let key = ui::shortcuts::chord(&name, ctrl, event.modifiers.shift(), event.modifiers.alt());
    player.dispatch(Action::Key(key));
}

fn controls(panel: Panel) -> impl IntoView {
    let Panel { state, actions, .. } = panel;
    let palette = move || state.with(|s| player_core::palette(&s.theme));
    let item = move |c: Control| {
        let icon = floem::reactive::create_memo(move |_| state.with(|s| c.icon(s)));
        let content = if c == Control::Speed {
            label(move || state.with(|s| s.rate.clone()))
                .style(|s| s.font_size(13.))
                .into_any()
        } else {
            floem::views::svg(icon.get_untracked().unwrap().svg())
                .update_value(move || icon.get().unwrap().svg())
                .style(move |s| {
                    s.size(f64::from(c.icon_size()), f64::from(c.icon_size()))
                        .color(rgb(icon.get().unwrap().color()))
                })
                .into_any()
        };
        floem::views::tooltip(
            container(content)
                .style(move |style| {
                    state.with(|s| {
                        let colors = s.colors();
                        style
                            .width(c.width() as f64)
                            .height(36.)
                            .border_radius(6.)
                            .items_center()
                            .justify_center()
                            .apply_if(c.enabled(s), |s| {
                                s.cursor(floem::style::CursorStyle::Pointer)
                                    .hover(|s| s.background(rgb(colors.selected)))
                            })
                            .apply_if(c == Control::Toggle && c.enabled(s), |s| {
                                s.background(rgb(colors.accent))
                                    .hover(|s| s.background(rgb(colors.accent)))
                            })
                            .apply_if(c == Control::Playlist && s.playlist_open, |s| {
                                s.background(rgb(colors.selected))
                            })
                            .apply_if(s.focus == Some(c), |s| {
                                s.border(2.).border_color(rgb(colors.accent))
                            })
                    })
                })
                .on_click_stop(move |_| {
                    if state.with_untracked(|s| c.enabled(s)) {
                        dispatch(actions, c.into())
                    }
                }),
            move || label(move || state.with(|s| c.tooltip(s))).style(|s| s.padding(5.)),
        )
    };
    let seek = slider::slider(move || (state.with(|s| s.progress) * 100.).pct())
        .on_change_pct(move |v| {
            if state.with_untracked(|s| s.can_seek) {
                dispatch(actions, Action::Scrub(v.0 / 100.))
            }
        })
        .slider_style(move |s| {
            s.accent_bar_color(rgb(palette().2))
                .handle_radius(7.)
                .handle_color(floem::peniko::Brush::Solid(rgb(palette().2)))
                .bar_height(4.)
                .accent_bar_height(4.)
                .bar_color(rgb(state.with(|s| s.colors().slider_groove)))
        })
        .style(|s| s.size_full())
        .on_event_stop(EventListener::PointerUp, move |_| {
            dispatch(actions, Action::CommitSeek)
        })
        .on_event_cont(EventListener::KeyDown, move |_| {
            dispatch(actions, Action::CommitSeek)
        })
        .on_event_cont(EventListener::FocusGained, move |_| {
            dispatch(actions, Action::ControlsFocus(true))
        })
        .on_event_cont(EventListener::FocusLost, move |_| {
            dispatch(actions, Action::ControlsFocus(false))
        });
    let seek_id = seek.id();
    let seek = seek
        .on_event_cont(EventListener::PointerMove, move |event| {
            if let Some(point) = event.point() {
                dispatch(
                    actions,
                    Action::Hover(point.x / seek_id.layout_rect().width()),
                );
            }
        })
        .on_event_cont(EventListener::PointerLeave, move |_| {
            dispatch(actions, Action::Leave)
        });
    let marks = Marks {
        id: ViewId::new(),
        state,
    };
    let id = marks.id;
    floem::reactive::create_effect(move |_| {
        state.track();
        id.request_paint();
    });
    let seek = floem::views::stack((
        seek,
        marks
            .style(|s| s.absolute().size_full())
            .pointer_events(|| false),
    ))
    .style(|s| s.width(0.).flex_grow(1_f32).height(22.));
    let volume = volume::meter(panel);
    let [stop, speed, mute] = ui::TOOLS.map(item);
    let [previous, back, play, forward, next] = ui::TRANSPORT.map(item);
    let [open, playlist, menu, fullscreen] = ui::WINDOW.map(item);
    let left = h_stack((stop, speed, mute, volume)).style(|s| {
        s.items_center()
            .gap(ui::layout::GAP as f64)
            .width(0.)
            .flex_grow(1_f32)
    });
    let center =
        h_stack((previous, back, play, forward, next)).style(|s| s.gap(ui::layout::GAP as f64));
    let right = h_stack((open, playlist, menu, fullscreen)).style(|s| {
        s.gap(ui::layout::GAP as f64)
            .width(0.)
            .flex_grow(1_f32)
            .justify_end()
    });
    let clock = move |end: bool| {
        label(move || {
            state.with(|s| {
                let (start, duration) = s.times();
                if end { duration } else { start }.to_string()
            })
        })
        .style(|s| s.width(72.).padding_left(10.).font_size(12.))
    };
    v_stack((
        h_stack((clock(false), seek, clock(true))).style(move |s| {
            s.width_full()
                .padding_horiz(ui::layout::PADDING as f64)
                .height(28.)
                .items_center()
                .background(rgb(state.with(|s| s.colors().seek_row)))
        }),
        h_stack((left, center, right)).style(|s| {
            s.width_full()
                .padding_horiz(ui::layout::TOOL_PADDING as f64)
                .items_center()
                .margin_top(15.)
        }),
    ))
    .style(move |s| {
        s.width_full()
            .height(ui::layout::BAR_HEIGHT as f64)
            .background(rgb(palette().0))
            .color(rgb(palette().1))
            .apply_if(state.with(|s| s.fullscreen), |s| {
                s.absolute().inset_bottom(0.)
            })
            .apply_if(!state.with(|s| s.controls), |s| s.hide())
    })
    .on_event_cont(EventListener::PointerEnter, move |_| {
        dispatch(actions, Action::ControlsHover(true))
    })
    .on_event_cont(EventListener::PointerLeave, move |_| {
        dispatch(actions, Action::ControlsHover(false))
    })
    .on_event_stop(EventListener::PointerMove, |_| {})
    .on_event_stop(EventListener::PointerDown, |_| {})
    .on_event_stop(EventListener::PointerUp, |_| {})
}

fn main() {
    // Vger 将图片永久收入字形图集，视频的连续新帧很快会耗尽图集。
    // Tiny Skia 每次绘制后会释放过期图片。Floem 0.2 仅提供环境变量切换后端。
    // SAFETY: 此时仍处在单线程入口，尚未启动 GStreamer、桌面服务和 UI 线程。
    unsafe { std::env::set_var("FLOEM_FORCE_TINY_SKIA", "1") };

    let mut player = Player::new("floem");
    player.use_frontend_help();
    let session = Session {
        player,
        #[cfg(target_os = "linux")]
        drop_target: None,
        access: Bridge::default(),
        frame: None,
        size: Size::new(1000., 650.),
        normal: None,
        dialog: None,
    };
    let config = session.config();
    Application::new()
        .window(move |window| session.view(window), Some(config))
        .run();
}
