use iced::{
    ContentFit, Element, Event, Fill, Point, Size, Subscription, Task, Theme, event, keyboard,
    mouse, time,
    widget::{button, column, container, image, mouse_area, row, slider, text, tooltip},
    window,
};
use player_core::{Action, Control, Player, ui};
use std::time::Duration;

const BAR: f32 = ui::layout::BAR_HEIGHT as f32;

struct Viewer {
    player: Player,
    icons: std::cell::RefCell<std::collections::HashMap<ui::Icon, image::Handle>>,
    frame: Option<image::Handle>,
    size: Size,
    cursor: Point,
    wayland: bool,
}

#[derive(Debug, Clone)]
enum Message {
    Tick,
    Opened(window::Id, Size),
    Wayland(bool),
    Resize(Size),
    Cursor(Point),
    Click,
    Key(String, Option<String>),
    Send(Action),
}

fn events(event: Event, _: event::Status, id: window::Id) -> Option<Message> {
    match event {
        Event::Window(window::Event::Opened { size, .. }) => Some(Message::Opened(id, size)),
        Event::Window(window::Event::Resized(size)) => Some(Message::Resize(size)),
        Event::Window(window::Event::FileDropped(path)) => {
            Some(Message::Send(Action::Files(vec![path])))
        }
        Event::Mouse(mouse::Event::CursorMoved { position }) => Some(Message::Cursor(position)),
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
            let mut name = match key {
                Key::Named(Named::ArrowLeft) => "Left".to_owned(),
                Key::Named(Named::ArrowRight) => "Right".to_owned(),
                Key::Named(Named::ArrowUp) => "Up".to_owned(),
                Key::Named(Named::ArrowDown) => "Down".to_owned(),
                Key::Named(named) => format!("{named:?}"),
                Key::Character(value) => value.to_string(),
                _ => return None,
            };
            if modifiers.shift() && name != "?" {
                name.insert_str(0, "Shift+");
            }
            if modifiers.command() {
                name.insert_str(0, "Ctrl+");
            }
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
            frame: None,
            icons: Default::default(),
            size: Size::new(1000., 650.),
            cursor: Point::ORIGIN,
            wayland: false,
        }
    }

    fn video_height(&self) -> f32 {
        (self.size.height
            - if self.player.state().controls {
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
            Message::Tick => {
                self.player
                    .resize(self.size.width as u32, self.video_height() as u32);
                self.player.tick();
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
                return window::run(id, |w| Message::Wayland(player_core::is_wayland(w)));
            }
            Message::Wayland(wayland) => self.wayland = wayland,
            Message::Resize(size) => self.size = size,
            Message::Cursor(pos) => {
                self.cursor = pos;
                self.player.dispatch(Action::Motion);
            }
            Message::Click => {
                self.player.dispatch(Action::Pointer(
                    (self.cursor.x / self.size.width).into(),
                    (self.cursor.y / self.video_height()).into(),
                ));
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
        let video = mouse_area(picture)
            .on_press(Message::Click)
            .on_double_click(Message::Send(Action::Fullscreen));
        if !state.controls {
            return video.into();
        }

        let seek = mouse_area(
            slider(0.0..=1.0, state.progress, |value| {
                Message::Send(Action::Seek(value))
            })
            .step(0.0001)
            .height(22.),
        )
        .on_move(move |point| {
            Message::Send(Action::Hover(
                (point.x / (self.size.width - 2. * ui::layout::TIME_GUTTER as f32))
                    .clamp(0., 1.)
                    .into(),
            ))
        })
        .on_exit(Message::Send(Action::Leave));
        let control = |c: Control| {
            let child: Element<_> = match c.icon(state) {
                Some(icon) => {
                    let handle = self
                        .icons
                        .borrow_mut()
                        .entry(icon)
                        .or_insert_with(|| image::Handle::from_rgba(44, 44, icon.rgba(44)))
                        .clone();
                    image(handle).width(22).height(22).into()
                }
                None => text(&state.rate).size(13).into(),
            };
            let button = button(container(child).center_x(c.width() as f32).center_y(36))
                .padding(0)
                .style(move |theme, status| {
                    let mut style = if c == Control::Toggle && c.enabled(state) {
                        button::primary(theme, status)
                    } else {
                        button::subtle(theme, status)
                    };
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
                .spacing(2)
                .align_y(iced::Center)
        };
        let mut tools = group(&ui::TOOLS);
        if !state.compact {
            tools = tools.push(
                tooltip(
                    slider(0..=150, state.volume, |v| Message::Send(Action::Volume(v))).width(88),
                    text(format!("音量 {}%", state.volume)),
                    tooltip::Position::Top,
                )
                .style(container::rounded_box),
            );
        }
        let controls = row![
            container(tools).width(Fill),
            group(&ui::TRANSPORT),
            container(group(&ui::WINDOW)).align_right(Fill)
        ];
        let (elapsed, duration) = state.times();
        let timeline = row![
            text(elapsed).size(12).width(72),
            seek,
            text(duration).size(12).width(72).align_x(iced::Right)
        ]
        .height(38)
        .align_y(iced::Center);
        let bar = column![timeline, controls].padding([0, 12]).height(BAR);
        column![video, bar].into()
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            time::every(Duration::from_millis(33)).map(|_| Message::Tick),
            event::listen_with(events),
        ])
    }
}

fn main() -> iced::Result {
    iced::application(Viewer::new, Viewer::update, Viewer::view)
        .title("VideoPlayer · iced")
        .theme(|view: &Viewer| {
            let name = &view.player.state().theme;
            let (bg, fg, accent, _) = player_core::palette(name);
            let rgb = |color: u32| {
                let [_, r, g, b] = color.to_be_bytes();
                iced::Color::from_rgb8(r, g, b)
            };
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
            size: Size::new(1000., 650.),
            min_size: Some(Size::new(ui::layout::MIN_WIDTH as f32, 320.)),
            ..window::Settings::default()
        })
        .run()
}
