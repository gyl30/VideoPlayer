#[path = "../../desktop/drops.rs"]
mod drops;
mod title;
mod volume;
use iced::{
    ContentFit, Element, Event, Fill, Point, Size, Subscription, Task, Theme, event, keyboard,
    mouse, time,
    widget::{
        button, column, container, image, mouse_area, opaque, pin, row, slider, stack, text,
        tooltip,
    },
    window,
};
use player_accessibility::{Bridge, Command as Accessible};
use player_core::{
    Action, Control, Player,
    ui::{self, SurfaceEvent},
};

const WINDOW_SIZE: (u16, u16) = (1080, 680);
const INITIAL_SIZE: Size = Size::new(WINDOW_SIZE.0 as f32, WINDOW_SIZE.1 as f32);
const BAR: f32 = ui::layout::BAR_HEIGHT as f32;

fn rgb(color: u32) -> iced::Color {
    let [_, r, g, b] = color.to_be_bytes();
    iced::Color::from_rgb8(r, g, b)
}

fn track(theme: &Theme, status: slider::Status, colors: ui::Colors) -> slider::Style {
    let mut style = slider::default(theme, status).with_circular_handle(7.);
    style.rail.backgrounds = (rgb(colors.accent).into(), rgb(colors.slider_groove).into());
    style.handle.background = iced::Color::WHITE.into();
    style.handle.border_color = rgb(colors.accent);
    style.handle.border_width = 2.;
    style
}

struct Viewer {
    player: Player,
    dropped: drops::FileDrop,
    access: Bridge,
    caption: title::Caption,
    window: Option<window::Id>,
    icons: std::cell::RefCell<std::collections::HashMap<ui::Icon, image::Handle>>,
    frame: Option<image::Handle>,
    last_refresh: time::Instant,
    size: Size,
    cursor: Point,
    clicks: ui::Clicks,
    wayland: bool,
    mods: keyboard::Modifiers,
}

#[derive(Debug, Clone)]
enum Message {
    Tick(time::Instant),
    DroppedFile(std::path::PathBuf),
    Opened(window::Id, Size),
    CloseRequested(window::Id),
    Backend(bool, Option<u32>),
    Resize(Size),
    Maximized(bool),
    Title(ui::title::Button),
    Surface(SurfaceEvent, Option<Point>),
    Modifiers(keyboard::Modifiers),
    Focus(bool),
    Blur,
    Key(String, Option<String>),
    Send(Action),
}

fn events(event: Event, status: event::Status, id: window::Id) -> Option<Message> {
    match event {
        Event::Window(window::Event::CloseRequested) => Some(Message::CloseRequested(id)),
        Event::Window(window::Event::Opened { size, .. }) => Some(Message::Opened(id, size)),
        Event::Window(window::Event::Resized(size)) => Some(Message::Resize(size)),
        Event::Window(window::Event::FileDropped(path)) => Some(Message::DroppedFile(path)),
        Event::Window(window::Event::Focused) => Some(Message::Focus(true)),
        Event::Window(window::Event::Unfocused) => Some(Message::Focus(false)),
        Event::Mouse(mouse::Event::CursorLeft) => Some(Message::Surface(
            SurfaceEvent::Leave,
            Some(Point::new(-1., -1.)),
        )),
        // 同一批次内的修饰键、移动和按下/松开必须按顺序消费。MouseArea 使用批次末尾的坐标。
        Event::Mouse(mouse::Event::CursorMoved { position })
        | Event::Touch(iced::touch::Event::FingerMoved { position, .. }) => {
            Some(Message::Surface(SurfaceEvent::Move, Some(position)))
        }
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
            Some(Message::Surface(SurfaceEvent::Down, None))
        }
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
            Some(Message::Surface(SurfaceEvent::Context, None))
        }
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
            Some(Message::Surface(SurfaceEvent::Up, None))
        }
        Event::Touch(iced::touch::Event::FingerPressed { position, .. }) => {
            Some(Message::Surface(SurfaceEvent::Down, Some(position)))
        }
        Event::Touch(iced::touch::Event::FingerLifted { position, .. }) => {
            Some(Message::Surface(SurfaceEvent::Up, Some(position)))
        }
        Event::Touch(iced::touch::Event::FingerLost { .. }) => Some(Message::Blur),
        Event::Keyboard(keyboard::Event::ModifiersChanged(mods)) => Some(Message::Modifiers(mods)),
        Event::Mouse(mouse::Event::WheelScrolled { .. }) if status == event::Status::Captured => {
            None
        }
        Event::Keyboard(keyboard::Event::KeyPressed { .. })
            if status == event::Status::Captured =>
        {
            Some(Message::Send(Action::CommitSeek))
        }
        Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
            let (mouse::ScrollDelta::Lines { y, .. } | mouse::ScrollDelta::Pixels { y, .. }) =
                delta;
            Some(Message::Send(Action::Scroll(y.into())))
        }
        Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modifiers,
            text,
            ..
        }) => {
            use keyboard::{Key, key::Named};
            let name = match key {
                Key::Named(Named::ArrowLeft) => "Left".to_owned(),
                Key::Named(Named::ArrowRight) => "Right".to_owned(),
                Key::Named(Named::ArrowUp) => "Up".to_owned(),
                Key::Named(Named::ArrowDown) => "Down".to_owned(),
                Key::Named(named) => format!("{named:?}"),
                Key::Character(value) => value.to_string(),
                _ => return None,
            };
            let name = ui::shortcuts::chord(
                &name,
                modifiers.command(),
                modifiers.shift(),
                modifiers.alt(),
            );
            let typed = text.filter(|s| !modifiers.command() && !s.chars().any(char::is_control));
            Some(Message::Key(name, typed.map(|s| s.to_string())))
        }
        _ => None,
    }
}

impl Viewer {
    fn new() -> Self {
        Self {
            player: Player::new("iced"),
            dropped: Default::default(),
            access: Bridge::default(),
            caption: Default::default(),
            window: None,
            frame: None,
            last_refresh: time::Instant::now(),
            icons: Default::default(),
            size: INITIAL_SIZE,
            cursor: Point::ORIGIN,
            clicks: Default::default(),
            wayland: false,
            mods: keyboard::Modifiers::default(),
        }
    }

    fn window_action(&self, button: ui::title::Button) -> Task<Message> {
        use ui::title::Button::*;
        let Some(id) = self.window else {
            return Task::none();
        };
        match button {
            Minimize => window::minimize(id, true),
            Maximize => window::toggle_maximize(id),
            Close => window::close(id),
        }
    }

    fn window_frame(&self) -> ui::title::WindowFrame {
        let state = self.player.state();
        self.caption.window.frame(&state.theme, state.fullscreen)
    }

    fn content_width(&self) -> f32 {
        (self.size.width - 2. * self.window_frame().width as f32).max(1.)
    }

    fn video_height(&self) -> f32 {
        (self.size.height
            - self.window_frame().width as f32
            - self.header_height()
            - if self.player.state().controls && !self.player.state().fullscreen {
                BAR
            } else {
                0.
            })
        .max(1.)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let was_full = self.player.state().fullscreen;
        let was_top = self.player.state().on_top;
        match message {
            Message::CloseRequested(id) => {
                if !self.player.handle_close_request() {
                    return window::close(id);
                }
            }
            Message::DroppedFile(path) => self.dropped.push(path),
            // iced 在一批消息处理完后才绘制，上一轮刷新已覆盖当时到期的计时器。
            Message::Tick(due) if due <= self.last_refresh => return Task::none(),
            Message::Tick(_) => {
                self.last_refresh = time::Instant::now();
                if let Some(action) = self.dropped.take() {
                    self.player.dispatch(action);
                }
                self.player.resize_in_window(
                    self.content_width() as u32,
                    self.video_height() as u32,
                    self.size.width as u32,
                );
                let title = (!was_full).then_some(self.caption.window.maximized);
                match self.access.update(self.player.state(), title) {
                    Some(Accessible::Player(action)) => self.player.dispatch(action),
                    Some(Accessible::Window(button)) => return self.window_action(button),
                    None => {}
                }
                self.player.tick();
                self.refresh_header();
                match self.player.take_window_request() {
                    Some(player_core::WindowRequest::Raise) => {
                        return window::oldest().and_then(|id| {
                            Task::batch([window::minimize(id, false), window::gain_focus(id)])
                        });
                    }
                    Some(player_core::WindowRequest::Quit) => {
                        return window::oldest().and_then(window::close);
                    }
                    None => {}
                }
                if let Some(frame) = self.player.frame() {
                    self.frame = Some(image::Handle::from_rgba(
                        frame.width,
                        frame.height,
                        frame.rgba,
                    ));
                }
            }
            Message::Opened(id, size) => {
                self.size = size;
                self.window = Some(id);
                return Task::batch([
                    window::run(id, |w| {
                        Message::Backend(player_core::is_wayland(w), player_core::x11_id(w))
                    }),
                    window::is_maximized(id).map(Message::Maximized),
                ]);
            }
            Message::Backend(wayland, xid) => {
                self.wayland = wayland;
                self.player
                    .attach_x11_window_with_size(xid, Some(WINDOW_SIZE));
                #[cfg(target_os = "linux")]
                if let Some(id) = xid {
                    self.player.watch_winit_buttons(id);
                }
            }
            Message::Resize(size) => {
                self.size = size;
                if let Some(id) = self.window {
                    return window::is_maximized(id).map(Message::Maximized);
                }
            }
            Message::Maximized(value) => self.caption.window.maximized = value,
            Message::Title(button) => {
                if self.resize_edge().is_none() {
                    return self.window_action(button);
                }
            }
            Message::Modifiers(mods) => self.mods = mods,
            Message::Surface(kind, position) => {
                if let Some(position) = position {
                    self.cursor = position;
                }
                if kind == SurfaceEvent::Down
                    && let Some(id) = self.window
                    && let Some(task) = self.press_header(id)
                {
                    return task;
                }
                if kind == SurfaceEvent::Move
                    && let Some(id) = self.window
                    && self.caption.start_drag(self.cursor)
                {
                    return window::drag(id);
                }
                if matches!(kind, SurfaceEvent::Up | SurfaceEvent::Leave) {
                    self.caption.release();
                }
                let inset = self.window_frame().width as f32;
                let bar = if self.player.state().controls {
                    BAR
                } else {
                    0.
                };
                let in_video = (inset..self.size.width - inset).contains(&self.cursor.x)
                    && (self.header_height()..self.size.height - inset - bar)
                        .contains(&self.cursor.y);
                if in_video || matches!(kind, SurfaceEvent::Up | SurfaceEvent::Leave) {
                    self.surface(kind);
                }
            }
            Message::Focus(true) => {
                self.caption.window.active = true;
                self.access.focus(true);
            }
            Message::Focus(false) | Message::Blur => {
                if matches!(message, Message::Focus(false)) {
                    self.caption.window.active = false;
                    self.access.focus(false);
                }
                self.mods = keyboard::Modifiers::default();
                self.caption.release();
                self.player.dispatch(Action::CancelSeek);
                self.player.dispatch(Action::ControlsHover(false));
                self.surface(SurfaceEvent::Leave);
            }
            Message::Key(_, Some(text)) if self.player.text_input() => {
                self.player.dispatch(Action::Text(text));
            }
            Message::Key(key, _) => self.player.dispatch(Action::Key(key)),
            Message::Send(action) => self.player.dispatch(action),
        }
        if self.wayland && self.player.state().on_top {
            self.player.on_top_failed();
        }
        let state = self.player.state();
        if was_full != state.fullscreen || was_top != state.on_top {
            let mode = if state.fullscreen {
                window::Mode::Fullscreen
            } else {
                window::Mode::Windowed
            };
            let level = if state.on_top {
                window::Level::AlwaysOnTop
            } else {
                window::Level::Normal
            };
            return window::oldest().and_then(move |id| {
                Task::batch([window::set_mode(id, mode), window::set_level(id, level)])
            });
        }
        Task::none()
    }

    fn surface(&mut self, kind: SurfaceEvent) {
        let x = (f64::from(self.cursor.x) - f64::from(self.window_frame().width))
            / f64::from(self.content_width());
        let y = f64::from(self.cursor.y - self.header_height()) / f64::from(self.video_height());
        let pos = (f64::from(self.cursor.x), f64::from(self.cursor.y));
        match kind {
            SurfaceEvent::Down if !self.mods.command() && !self.mods.shift() => {
                if self
                    .clicks
                    .double_press(pos.0, pos.1, std::time::Instant::now())
                {
                    self.player
                        .dispatch(Action::Surface(SurfaceEvent::Double, x, y));
                    return;
                }
            }
            SurfaceEvent::Move | SurfaceEvent::Up => self.clicks.moved(pos.0, pos.1),
            _ => self.clicks.cancel(),
        }
        self.player.dispatch(Action::Surface(kind, x, y));
        if kind == SurfaceEvent::Down {
            self.player.dispatch(if self.mods.command() {
                Action::Surface(SurfaceEvent::Toggle, x, y)
            } else if self.mods.shift() {
                Action::Surface(SurfaceEvent::Range, x, y)
            } else {
                Action::Pointer(x, y)
            });
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let state = self.player.state();
        let picture: Element<_> = match &self.frame {
            Some(handle) => image(handle.clone())
                .width(Fill)
                .height(Fill)
                .content_fit(ContentFit::Fill)
                .into(),
            None => container("").width(Fill).height(Fill).into(),
        };
        let video = mouse_area(picture).on_exit(Message::Surface(SurfaceEvent::Leave, None));
        if !state.controls {
            return if state.cursor_visible {
                video.into()
            } else {
                video.interaction(mouse::Interaction::Hidden).into()
            };
        }

        let (elapsed, duration) = state.times();
        let track_width = (self.content_width() - 2. * ui::layout::TIME_GUTTER as f32).max(2.);
        let mut seek = stack![
            slider(0.0..=1.0, state.progress, |value| {
                Message::Send(Action::Scrub(value))
            })
            .style(move |theme, status| track(theme, status, state.colors()))
            .step(0.0001)
            .on_release(Message::Send(Action::CommitSeek))
            .height(22.)
        ];
        let position = |value: f64| (value as f32 * track_width).min(track_width - 2.);
        let mark = |x, y, width, height, chapter| {
            pin(container("")
                .width(width)
                .height(height)
                .style(move |theme: &Theme| {
                    container::background(if chapter {
                        theme.palette().text
                    } else {
                        theme.palette().primary
                    })
                }))
            .x(x)
            .y(y)
        };
        if let Some((a, b)) = state.timeline.a.zip(state.timeline.b) {
            seek = seek.push(mark(
                position(a),
                0.,
                (position(b) - position(a)).max(2.),
                2.,
                false,
            ));
        }
        for (value, label) in state.timeline.markers() {
            let chapter = label.is_empty();
            let height = if chapter { 3. } else { 22. };
            seek = seek.push(mark(position(value), 22. - height, 2., height, chapter));
        }
        let seek = mouse_area(seek)
            .on_move(move |point| {
                Message::Send(Action::Hover((point.x / track_width).clamp(0., 1.).into()))
            })
            .on_exit(Message::Send(Action::Leave));
        let control = |c: Control| {
            let size = c.icon_size();
            let icon = c.glyph(state);
            let handle = self
                .icons
                .borrow_mut()
                .entry(icon)
                .or_insert_with(|| image::Handle::from_rgba(size, size, icon.rgba(size)))
                .clone();
            let image = image(handle).width(size as f32).height(size as f32);
            let child: Element<_> = if c == Control::Speed {
                row![text(&state.rate).size(13), image]
                    .spacing(2)
                    .align_y(iced::Alignment::Center)
                    .into()
            } else {
                image.into()
            };
            let button = button(
                container(child)
                    .center_x(c.width() as f32)
                    .center_y(c.height() as f32),
            )
            .padding(0)
            .style(move |theme, status| {
                let mut style = button::text(theme, status);
                style.border = style.border.rounded(7.);
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    style.background = Some(rgb(state.controls_style().hover).into());
                } else if c == Control::Playlist && state.playlist_open {
                    style.background = Some(rgb(state.colors().selected).into());
                }
                if state.focus == Some(c) {
                    style.border = style.border.color(theme.palette().primary).width(2.);
                }
                style
            })
            .on_press_maybe(c.enabled(state).then_some(Message::Send(c.into())));
            tooltip(
                button,
                text(c.tooltip(state)).size(13),
                tooltip::Position::Top,
            )
            .style(container::rounded_box)
            .into()
        };
        let group = |items: &[Control]| {
            iced::widget::Row::with_children(items.iter().copied().map(control))
                .spacing(ui::layout::GAP as f32)
                .align_y(iced::Center)
        };
        let width = self.content_width() as u32;
        let mut tools = group(&ui::TOOLS);
        if !state.compact {
            tools = tools
                .push(
                    tooltip(
                        volume::meter(state, ui::layout::volume_width(width)),
                        text(format!("音量 {}%", state.volume)),
                        tooltip::Position::Top,
                    )
                    .style(container::rounded_box),
                )
                .push(
                    text(format!("{}%", state.volume))
                        .size(12)
                        .color(rgb(state.volume_text_color()))
                        .width(42)
                        .align_x(iced::Center),
                );
        }
        let mut transport = iced::widget::Row::new()
            .align_y(iced::Center)
            .push(iced::widget::Space::new().width(10));
        for (button, gap) in ui::TRANSPORT
            .into_iter()
            .zip(ui::layout::transport_gaps(width))
        {
            transport = transport
                .push(iced::widget::Space::new().width(gap as f32))
                .push(control(button));
        }
        let controls = row![
            container(tools).width(Fill),
            transport,
            container(group(&ui::WINDOW).spacing(6)).align_right(Fill)
        ]
        .align_y(iced::Center);
        let timeline = row![
            text(elapsed).size(12).width(72),
            seek,
            text(duration).size(12).width(72).align_x(iced::Right)
        ]
        .height(28)
        .align_y(iced::Center);
        let timeline = container(timeline).padding([0, ui::layout::PADDING as u16]);
        let style = state.controls_style();
        let background = iced::gradient::Linear::new(iced::Degrees(180.))
            .add_stop(0., rgb(style.edge))
            .add_stop(1. / BAR, rgb(style.top))
            .add_stop(1., rgb(style.bottom));
        let controls = container(controls).padding([0, ui::layout::TOOL_PADDING as u16]);
        let bar = mouse_area(
            container(column![timeline, controls].spacing(9).height(BAR))
                .style(move |_| container::background(background)),
        )
        .on_enter(Message::Send(Action::ControlsHover(true)))
        .on_exit(Message::Send(Action::ControlsHover(false)));
        if state.fullscreen {
            stack![video, container(opaque(bar)).align_bottom(Fill)].into()
        } else {
            let frame = self.window_frame();
            let inset = frame.width as f32;
            let body = container(column![video, bar])
                .width(Fill)
                .height(Fill)
                .padding(iced::Padding::default().horizontal(inset).bottom(inset))
                .style(move |_| container::background(rgb(frame.color)));
            let mut content = mouse_area(column![self.header(), body]);
            if let Some((_, cursor)) = self.resize_edge() {
                content = content.interaction(cursor);
            }
            content.into()
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            time::every(self.player.refresh_interval()).map(Message::Tick),
            event::listen_with(events),
        ])
    }
}

fn main() -> iced::Result {
    iced::application(Viewer::new, Viewer::update, Viewer::view)
        .title(|view: &Viewer| view.player.state().window_title())
        .theme(|view: &Viewer| {
            let name = &view.player.state().theme;
            let (bg, fg, accent, _) = player_core::palette(name);
            Theme::custom(
                name.clone(),
                iced::theme::Palette {
                    background: rgb(bg),
                    text: rgb(fg),
                    primary: rgb(accent),
                    success: rgb(accent),
                    ..iced::theme::Palette::DARK
                },
            )
        })
        .subscription(Viewer::subscription)
        .window(window::Settings {
            exit_on_close_request: false,
            decorations: false,
            size: INITIAL_SIZE,
            min_size: Some(Size::new(
                ui::layout::MIN_WIDTH as f32,
                ui::layout::MIN_HEIGHT as f32,
            )),
            ..window::Settings::default()
        })
        .run()
}
