use iced::{
    ContentFit, Element, Event, Fill, Point, Size, Subscription, Task, Theme, event, keyboard,
    mouse, time,
    widget::{button, column, container, image, mouse_area, row, slider, text},
    window,
};
use player_core::{Action, Player};
use std::time::Duration;

const BAR: f32 = 94.;

struct Viewer {
    player: Player,
    frame: Option<image::Handle>,
    size: Size,
    cursor: Point,
}

#[derive(Debug, Clone)]
enum Message {
    Tick,
    Resize(Size),
    Cursor(Point),
    Click,
    Key(String, Option<String>),
    Send(Action),
}

fn events(event: Event, _: event::Status, _: window::Id) -> Option<Message> {
    match event {
        Event::Window(window::Event::Opened { size, .. } | window::Event::Resized(size)) => {
            Some(Message::Resize(size))
        }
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
            size: Size::new(1000., 650.),
            cursor: Point::ORIGIN,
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
                (point.x / (self.size.width - 24.)).clamp(0., 1.).into(),
            ))
        })
        .on_exit(Message::Send(Action::Leave));
        let control = |label, action| {
            button(text(label).size(15))
                .style(button::subtle)
                .on_press(Message::Send(action))
        };
        let play = if state.playing && !state.paused {
            "暂停"
        } else {
            "播放"
        };
        let controls = row![
            control("打开", Action::Open),
            control("目录", Action::Folder),
            control("上一个", Action::Previous),
            control("−15", Action::Back),
            button(text(play).size(15))
                .style(button::success)
                .on_press(Message::Send(Action::Toggle)),
            control("+15", Action::Forward),
            control("下一个", Action::Next),
            control("停止", Action::Stop),
            button(text(format!("{}%", state.volume)).size(15))
                .style(button::subtle)
                .on_press(Message::Send(Action::Mute)),
            slider(0..=150, state.volume, |value| Message::Send(
                Action::Volume(value)
            ))
            .width(Fill),
            control(&state.rate, Action::Speed),
            control("列表", Action::Playlist),
            control("更多", Action::Menu),
            control(
                if state.fullscreen {
                    "退出全屏"
                } else {
                    "全屏"
                },
                Action::Fullscreen
            ),
        ]
        .align_y(iced::Center)
        .spacing(5);
        let bar = column![
            row![
                text(&state.title).size(15).width(Fill).height(20),
                text(&state.time).size(15)
            ],
            seek,
            controls,
        ]
        .padding([8, 12])
        .height(BAR);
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
            min_size: Some(Size::new(850., 350.)),
            ..window::Settings::default()
        })
        .run()
}
