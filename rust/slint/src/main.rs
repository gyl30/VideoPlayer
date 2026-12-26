#[path = "../../winit_input.rs"]
mod winit_input;
use player_core::{Action, Control, Player, ui};
use slint::winit_030::winit;
use slint::{
    ComponentHandle, Image, SharedPixelBuffer, Timer, TimerMode,
    winit_030::{
        EventResult, WinitWindowAccessor,
        winit::event::{MouseScrollDelta, WindowEvent},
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
    export struct ButtonData {
        label: string, icon: image, text: string, primary: bool, active: bool,
        focused: bool, left: int, size: int,
    }
    component Tool inherits Rectangle {
        in property <ButtonData> item;
        callback clicked;
        callback hint;
        width: item.size * 1px;
        height: 36px;
        border-radius: 6px;
        border-width: item.focused ? 2px : 0px;
        border-color: Palette.accent;
        background: item.primary && item.active ? Palette.accent : tap.has-hover && item.active ? Palette.hover : transparent;
        accessible-role: button;
        accessible-label: item.label;
        accessible-enabled: item.active;
        accessible-action-default => { if root.item.active { root.clicked(); } }
        if item.text == "": Image { source: root.item.icon; width:22px; height:22px; }
        if item.text != "": Text {
            text: root.item.text;
            font-size: 13px;
            color: Palette.fg;
            horizontal-alignment: center;
            vertical-alignment: center;
        }
        tap := TouchArea {
            enabled:root.item.active;
            mouse-cursor: pointer;
            clicked => { root.clicked(); }
            changed has-hover => { if self.has-hover {root.hint();} }
        }
    }

    component Track inherits Rectangle {
        in property<bool> enabled: true;
        in property <float> value;
        in property <float> maximum;
        accessible-role: slider;
        accessible-enabled: root.enabled;
        accessible-value-minimum: 0;
        accessible-value-maximum: root.maximum;
        accessible-value-step: 1;
        accessible-value: root.value * root.maximum;
        accessible-action-set-value(v) => {
            if root.enabled && v.is-float() { root.seek(clamp(v.to-float() / root.maximum, 0, 1)); }
        }
        accessible-action-increment => { if root.enabled { root.seek(min(1, root.value + 1 / root.maximum)); } }
        accessible-action-decrement => { if root.enabled { root.seek(max(0, root.value - 1 / root.maximum)); } }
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
            enabled:root.enabled;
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

    export component Viewer inherits Window {
        title: "VideoPlayer · slint";
        preferred-width: 1000px;
        preferred-height: 650px;
        min-width: 500px;
        min-height: 320px;
        background: #101217;
        in property <image> picture;
        in property <string> elapsed;
        in property <string> duration;
        in property <[ButtonData]> buttons;
        in property <int> volume-left;
        in property <int> volume;
        in property <float> progress;
        in property <bool> can-seek;
        in property <bool> controls;
        in property <bool> full;
        in property <bool> top;

        out property <float> video-width: screen.width / 1px;
        out property <float> video-height: screen.height / 1px;

        always-on-top: top;
        callback send(int);
        callback fullscreen;
        callback hint(int);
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
                double-clicked => { root.fullscreen(); }
            }
        }
        bar := Rectangle {
            y: screen.height;
            width: parent.width;
            height: root.controls ? 82px : 0px;
            visible: root.controls;
            background: Palette.bg;
            HorizontalLayout {
                height:22px; y:8px; padding-left:12px; padding-right:12px;
                Text {text:root.elapsed; width:72px; color:Palette.fg; font-size:12px; vertical-alignment:center;}
                Track {
                    accessible-label: "播放进度（百分比）";
                    maximum:100;
                    enabled:root.can-seek;
                    horizontal-stretch:1;
                    value:root.progress;
                    seek(pos) => {root.seek(pos);}
                    preview(pos) => {root.preview(pos);}
                    leave => {root.leave();}
                }
                Text {text:root.duration; width:72px; color:Palette.fg; font-size:12px; horizontal-alignment:right; vertical-alignment:center;}
            }
            for b[i] in root.buttons: Tool {
                item:b; x:b.left * 1px; y:38px;
                clicked => {root.send(i);}
                hint => {root.hint(i);}
            }
            if root.width >= 680px: Track {
                x:root.volume-left * 1px; y:45px; width:88px;
                accessible-label: "音量";
                maximum:150;
                value:root.volume / 150;
                seek(pos) => {root.set-volume(round(pos * 150));}
                preview(pos) => {root.hint(2);}
            }
        }
    }
}

fn bind_input(viewer: &Viewer, player: Rc<RefCell<Player>>) -> Rc<RefCell<winit_input::Keyboard>> {
    let send = |player: &Rc<RefCell<Player>>| {
        let player = player.clone();
        move |action| player.borrow_mut().dispatch(action)
    };
    let command = send(&player);
    viewer.on_send(move |i| {
        if let Some(c) = ui::controls().nth(i as usize) {
            command(c.into())
        }
    });
    let hint = send(&player);
    viewer.on_hint(move |i| {
        if let Some(c) = ui::controls().nth(i as usize) {
            hint(Action::Hint(c))
        }
    });
    let full = send(&player);
    viewer.on_fullscreen(move || full(Action::Fullscreen));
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

    let keyboard = Rc::new(RefCell::new(winit_input::Keyboard::default()));
    let input = keyboard.clone();
    viewer.window().on_winit_window_event(move |_, event| {
        let action = match event {
            WindowEvent::DroppedFile(path) => Action::Files(vec![path.clone()]),
            WindowEvent::CursorMoved { .. } => Action::Motion,
            WindowEvent::MouseWheel { delta, .. } => Action::Scroll(match delta {
                MouseScrollDelta::LineDelta(_, y) => (*y).into(),
                MouseScrollDelta::PixelDelta(p) => p.y,
            }),
            _ => match input.borrow_mut().handle(event) {
                Some(action) => action,
                None => return EventResult::Propagate,
            },
        };
        player.borrow_mut().dispatch(action);
        EventResult::Propagate
    });
    keyboard
}

fn main() -> Result<(), slint::PlatformError> {
    let player = Rc::new(RefCell::new(Player::new("slint")));
    let viewer = Viewer::new()?;
    let keyboard = bind_input(&viewer, player.clone());
    let timer = Timer::default();
    let weak = viewer.as_weak();
    let mut previous = player_core::State::default();
    let mut width = 0;
    let mut images = std::collections::HashMap::new();
    viewer.set_volume_left(
        (ui::layout::PADDING + ui::layout::group_width(&ui::TOOLS) + ui::layout::GAP) as i32,
    );
    timer.start(TimerMode::Repeated, Duration::from_millis(33), move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut player = player.borrow_mut();
        player.resize(ui.get_video_width() as u32, ui.get_video_height() as u32);
        player.tick();
        ui.window().with_winit_window(|w| {
            keyboard.borrow_mut().sync(w, player.text_input());
            if player.state().on_top && player_core::is_wayland(w) {
                player.on_top_failed();
            }
        });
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
        let (start, end) = state.times();
        ui.set_elapsed(start.into());
        ui.set_duration(end.into());
        ui.set_can_seek(state.can_seek);
        if state.toolbar_changed(&previous) || width != ui.get_video_width() as u32 {
            width = ui.get_video_width() as u32;
            let buttons = ui::layout::positions(width)
                .map(|(c, x)| ButtonData {
                    active: c.enabled(&state),
                    focused: state.focus == Some(c),
                    primary: c == Control::Toggle,
                    left: x as i32,
                    size: c.width() as i32,
                    label: c.tooltip(&state).into(),
                    icon: c
                        .icon(&state)
                        .map(|icon| {
                            images
                                .entry(icon)
                                .or_insert_with(|| {
                                    Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
                                        &icon.rgba(44),
                                        44,
                                        44,
                                    ))
                                })
                                .clone()
                        })
                        .unwrap_or_default(),
                    text: if c == Control::Speed {
                        state.rate.as_str().into()
                    } else {
                        Default::default()
                    },
                })
                .collect::<Vec<_>>();
            ui.set_buttons(Rc::new(slint::VecModel::from(buttons)).into());
            previous.clone_from(&state);
        }
        ui.set_volume(state.volume as i32);
        ui.set_progress(state.progress as f32);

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
