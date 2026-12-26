use player_core::{Action, Player};
use slint::{
    ComponentHandle, Image, SharedPixelBuffer, Timer, TimerMode,
    winit_030::{
        EventResult, WinitWindowAccessor,
        winit::{
            event::{MouseScrollDelta, WindowEvent},
            keyboard::{Key, ModifiersState},
        },
    },
};
use std::{cell::RefCell, rc::Rc, time::Duration};

slint::slint! {
    export global Palette {
        in property <color> bg;
        in property <color> fg;
        in property <color> accent;
        in property <color> hover;
    }
    component Control inherits Rectangle {
        in property <string> label;
        in property <bool> selected;
        callback clicked;
        min-width: caption.preferred-width + 18px;
        height: 34px;
        border-radius: 6px;
        background: selected ? Palette.accent : tap.has-hover ? Palette.hover : transparent;
        caption := Text {
            text: root.label;
            font-size: 15px;
            color: root.selected ? Palette.bg : Palette.fg;
            horizontal-alignment: center;
            vertical-alignment: center;
        }
        tap := TouchArea { mouse-cursor: pointer; clicked => { root.clicked(); } }
    }

    component Track inherits Rectangle {
        in property <float> value;
        callback seek(float);
        callback preview(float);
        callback leave;
        height: 22px;
        Rectangle {
            height: 5px;
            background: #67707c;
            border-radius: 3px;
            Rectangle {
                x: 0;
                width: root.value * parent.width;
                border-radius: 3px;
                background: Palette.accent;
            }
        }
        hit := TouchArea {
            mouse-cursor: pointer;
            private property <float> ratio: max(0, min(1, self.mouse-x / self.width));
            pointer-event(event) => {
                if event.kind == PointerEventKind.down && event.button == PointerEventButton.left {
                    root.seek(self.ratio);
                }
                if event.kind == PointerEventKind.move {
                    if self.pressed { root.seek(self.ratio); }
                    root.preview(self.ratio);
                }
            }
            changed has-hover => { if !self.has-hover { root.leave(); } }
        }
    }

    export enum Command { open, folder, previous, back, toggle, forward, next, stop, mute, speed, playlist, menu, fullscreen }
    export component Viewer inherits Window {
        title: "VideoPlayer · slint";
        preferred-width: 1000px;
        preferred-height: 650px;
        min-width: 850px;
        min-height: 350px;
        background: #101217;
        in property <image> picture;
        in property <string> name;
        in property <string> time-label;
        in property <string> speed;
        in property <int> volume;
        in property <float> progress;
        in property <bool> playing;
        in property <bool> controls;
        in property <bool> full;
        in property <bool> top;

        out property <float> video-width: screen.width / 1px;
        out property <float> video-height: screen.height / 1px;

        always-on-top: top;
        callback send(Command);
        callback pointer(float, float);
        callback seek(float);
        callback preview(float);
        callback leave;
        callback set-volume(int);

        screen := Image {
            width: parent.width;
            height: parent.height - bar.height;
            y: 0;
            source: root.picture;
            image-fit: fill;
            TouchArea {
                clicked => { root.pointer(self.mouse-x / self.width, self.mouse-y / self.height); }
                double-clicked => { root.send(Command.fullscreen); }
            }
        }
        bar := Rectangle {
            y: screen.height;
            width: parent.width;
            height: root.controls ? 94px : 0px;
            visible: root.controls;
            background: Palette.bg;
            VerticalLayout {
                padding-left: 14px;
                padding-right: 14px;
                padding-top: 5px;
                padding-bottom: 7px;
                HorizontalLayout {
                    spacing: 10px;
                    Text { text: root.name; color: Palette.fg; overflow: elide; horizontal-stretch: 1; font-size: 15px; }
                    Text { text: root.time-label; color: Palette.fg; font-size: 15px; }
                }
                Track {
                    value: root.progress;
                    seek(pos) => { root.seek(pos); }
                    preview(pos) => { root.preview(pos); }
                    leave => { root.leave(); }
                }
                HorizontalLayout {
                    spacing: 5px;
                    Control { label: "打开"; clicked => { root.send(Command.open); } }
                    Control { label: "目录"; clicked => { root.send(Command.folder); } }
                    Control { label: "上一个"; clicked => { root.send(Command.previous); } }
                    Control { label: "−15"; clicked => { root.send(Command.back); } }
                    Control { label: root.playing ? "暂停" : "播放"; selected: true; clicked => { root.send(Command.toggle); } }
                    Control { label: "+15"; clicked => { root.send(Command.forward); } }
                    Control { label: "下一个"; clicked => { root.send(Command.next); } }
                    Control { label: "停止"; clicked => { root.send(Command.stop); } }
                    Control { label: root.volume + "%"; clicked => { root.send(Command.mute); } }
                    Track { value: root.volume / 150; horizontal-stretch: 1; min-width: 70px; seek(pos) => { root.set-volume(round(pos * 150)); } }
                    Control { label: root.speed; clicked => { root.send(Command.speed); } }
                    Control { label: "列表"; clicked => { root.send(Command.playlist); } }
                    Control { label: "更多"; clicked => { root.send(Command.menu); } }
                    Control { label: root.full ? "退出全屏" : "全屏"; clicked => { root.send(Command.fullscreen); } }
                }
            }
        }
    }
}

impl From<Command> for Action {
    fn from(value: Command) -> Self {
        match value {
            Command::Open => Self::Open,
            Command::Folder => Self::Folder,
            Command::Previous => Self::Previous,
            Command::Back => Self::Back,
            Command::Toggle => Self::Toggle,
            Command::Forward => Self::Forward,
            Command::Next => Self::Next,
            Command::Stop => Self::Stop,
            Command::Mute => Self::Mute,
            Command::Speed => Self::Speed,
            Command::Playlist => Self::Playlist,
            Command::Menu => Self::Menu,
            Command::Fullscreen => Self::Fullscreen,
        }
    }
}

fn bind_input(viewer: &Viewer, player: Rc<RefCell<Player>>) {
    let send = |player: &Rc<RefCell<Player>>| {
        let player = player.clone();
        move |action| player.borrow_mut().dispatch(action)
    };
    let command = send(&player);
    viewer.on_send(move |cmd| command(cmd.into()));
    let pointer = send(&player);
    viewer.on_pointer(move |x, y| pointer(Action::Pointer(x.into(), y.into())));
    let volume = send(&player);
    viewer.on_set_volume(move |v| volume(Action::Volume(v as u32)));
    let seek = send(&player);
    viewer.on_seek(move |v| seek(Action::Seek(v.into())));
    let preview = send(&player);
    viewer.on_preview(move |v| preview(Action::Hover(v.into())));
    let leave = send(&player);
    viewer.on_leave(move || leave(Action::Leave));

    let mut mods = ModifiersState::empty();
    viewer.window().on_winit_window_event(move |_, event| {
        let action = match event {
            WindowEvent::DroppedFile(path) => Action::Files(vec![path.clone()]),
            WindowEvent::ModifiersChanged(m) => {
                mods = m.state();
                return EventResult::Propagate;
            }
            WindowEvent::CursorMoved { .. } => Action::Motion,
            WindowEvent::MouseWheel { delta, .. } => Action::Scroll(match delta {
                MouseScrollDelta::LineDelta(_, y) => (*y).into(),
                MouseScrollDelta::PixelDelta(p) => p.y,
            }),
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                let ctrl = mods.control_key() || mods.super_key();
                if player.borrow().text_input()
                    && !ctrl
                    && let Some(text) = &event.text
                    && !text.chars().any(char::is_control)
                {
                    Action::Text(text.to_string())
                } else {
                    let mut name = match &event.logical_key {
                        Key::Character(value) => value.to_string(),
                        Key::Named(named) => {
                            format!("{named:?}").trim_start_matches("Arrow").to_owned()
                        }
                        _ => return EventResult::Propagate,
                    };
                    if mods.shift_key() && name != "?" {
                        name.insert_str(0, "Shift+");
                    }
                    if ctrl {
                        name.insert_str(0, "Ctrl+");
                    }
                    Action::Key(name)
                }
            }
            _ => return EventResult::Propagate,
        };
        player.borrow_mut().dispatch(action);
        EventResult::Propagate
    });
}

fn main() -> Result<(), slint::PlatformError> {
    let player = Rc::new(RefCell::new(Player::new("slint")));
    let viewer = Viewer::new()?;
    bind_input(&viewer, player.clone());
    let timer = Timer::default();
    let weak = viewer.as_weak();
    timer.start(TimerMode::Repeated, Duration::from_millis(33), move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut player = player.borrow_mut();
        player.resize(ui.get_video_width() as u32, ui.get_video_height() as u32);
        player.tick();
        match player.take_window_request() {
            Some(player_core::WindowRequest::Raise) => {
                ui.window().with_winit_window(|w| {
                    w.set_minimized(false);
                    w.focus_window()
                });
            }
            Some(player_core::WindowRequest::Quit) => {
                let _ = slint::quit_event_loop();
                return;
            }
            None => {}
        }
        if let Some(frame) = player.frame() {
            ui.set_picture(Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
                &frame.rgba,
                frame.width,
                frame.height,
            )));
        }
        let state = player.state().clone();
        drop(player);
        ui.set_name(state.title.into());
        ui.set_time_label(state.time.into());
        ui.set_speed(state.rate.into());
        ui.set_volume(state.volume as i32);
        ui.set_progress(state.progress as f32);
        ui.set_playing(state.playing && !state.paused);
        ui.set_controls(state.controls);
        let (bg, fg, accent, hover) = player_core::palette(&state.theme);
        let palette = ui.global::<Palette>();
        let rgb = |color| slint::Color::from_argb_encoded(0xff000000 | color);
        palette.set_bg(rgb(bg));
        palette.set_fg(rgb(fg));
        palette.set_accent(rgb(accent));
        palette.set_hover(rgb(hover));
        ui.set_top(state.on_top);
        if ui.get_full() != state.fullscreen {
            ui.set_full(state.fullscreen);
            ui.window().set_fullscreen(state.fullscreen);
        }
    });
    viewer.run()
}
