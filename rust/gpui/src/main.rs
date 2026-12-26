use gpui::{
    App, Bounds, ClickEvent, Context, ExternalPaths, FocusHandle, KeyDownEvent, MouseButton,
    MouseMoveEvent, ObjectFit, RenderImage, Window, WindowBounds, WindowOptions, div, img,
    prelude::*, px, relative, rgb, size,
};
use player_core::{Action, Player};
use std::{sync::Arc, time::Duration};

const BAR: f32 = 94.0;

struct Viewer {
    player: Player,
    focus: FocusHandle,
    image: Option<Arc<RenderImage>>,
    fullscreen: bool,
    #[cfg(target_os = "linux")]
    on_top: bool,
}

impl Viewer {
    fn new(player: Player, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.spawn_in(window, async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
                    .await;
                if view
                    .update_in(cx, |view, window, cx| view.tick(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            player,
            focus,
            image: None,
            fullscreen: false,
            #[cfg(target_os = "linux")]
            on_top: false,
        }
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let size = window.viewport_size();
        let height = f32::from(size.height)
            - if self.player.state().controls {
                BAR
            } else {
                0.0
            };
        self.player
            .resize(f32::from(size.width) as u32, height.max(1.0) as u32);
        self.player.tick();
        match self.player.take_window_request() {
            Some(player_core::WindowRequest::Raise) => {
                window.activate_window();
            }
            Some(player_core::WindowRequest::Quit) => {
                window.remove_window();
                return;
            }
            None => {}
        }
        let state = self.player.state();
        if state.fullscreen != self.fullscreen {
            window.toggle_fullscreen();
            self.fullscreen = state.fullscreen;
        }
        #[cfg(target_os = "linux")]
        if state.on_top != self.on_top {
            self.on_top = state.on_top;
            if let Err(error) = player_x11::set_above(window, self.on_top) {
                eprintln!("置顶失败 {error}");
            }
        }
        if let Some(mut frame) = self.player.frame() {
            // GPUI 的图集按 BGRA 顺序读取通道。
            for pixel in frame.rgba.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            if let Some(image) = image::RgbaImage::from_raw(frame.width, frame.height, frame.rgba) {
                let next = Arc::new(RenderImage::new(vec![image::Frame::new(image)]));
                if let Some(previous) = self.image.replace(next) {
                    let _ = window.drop_image(previous);
                }
            }
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, _: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let mods = stroke.modifiers;
        if self.player.text_input()
            && !mods.control
            && !mods.platform
            && let Some(text) = &stroke.key_char
            && !text.chars().any(char::is_control)
        {
            self.player.dispatch(Action::Text(text.clone()));
            return;
        }
        let mut key = String::new();
        if mods.control || mods.platform {
            key.push_str("Ctrl+");
        }
        if mods.shift && stroke.key != "?" {
            key.push_str("Shift+");
        }
        key.push_str(&stroke.key);
        self.player.dispatch(Action::Key(key));
    }

    fn controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.player.state();
        let (bg, fg, accent, hover) = player_core::palette(&state.theme);
        let position = |x: gpui::Pixels, window: &Window| {
            ((x - px(14.0)) / (window.viewport_size().width - px(28.0))).clamp(0., 1.) as f64
        };
        let seek = div()
            .id("seek")
            .h(px(22.))
            .w_full()
            .flex()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .w_full()
                    .h(px(5.))
                    .rounded_md()
                    .bg(rgb(0x6c747e))
                    .child(
                        div()
                            .w(relative(state.progress as f32))
                            .h_full()
                            .rounded_md()
                            .bg(rgb(accent)),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, _| {
                    this.player
                        .dispatch(Action::Seek(position(event.position.x, window)));
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, window, _| {
                let value = position(event.position.x, window);
                this.player
                    .dispatch(if event.pressed_button == Some(MouseButton::Left) {
                        Action::Seek(value)
                    } else {
                        Action::Hover(value)
                    });
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                if !hovered {
                    this.player.dispatch(Action::Leave);
                }
            }));
        let play = if state.playing && !state.paused {
            "暂停"
        } else {
            "播放"
        };
        let buttons = [
            ("打开", Action::Open),
            ("目录", Action::Folder),
            ("上一个", Action::Previous),
            ("−15", Action::Back),
            (play, Action::Toggle),
            ("+15", Action::Forward),
            ("下一个", Action::Next),
            ("停止", Action::Stop),
            ("−", Action::Volume(state.volume.saturating_sub(5))),
            (&format!("{}%", state.volume), Action::Mute),
            ("+", Action::Volume((state.volume + 5).min(150))),
            (state.rate.as_str(), Action::Speed),
            ("列表", Action::Playlist),
            ("更多", Action::Menu),
            (
                if state.fullscreen { "退出" } else { "全屏" },
                Action::Fullscreen,
            ),
        ];
        div()
            .flex()
            .flex_col()
            .px(px(14.))
            .py(px(5.))
            .h(px(BAR))
            .text_size(px(15.))
            .bg(rgb(bg))
            .text_color(rgb(fg))
            .child(
                div()
                    .h(px(21.))
                    .flex()
                    .justify_between()
                    .child(div().flex_1().truncate().child(state.title.clone()))
                    .child(state.time.clone()),
            )
            .child(seek)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_between()
                    .children(
                        buttons
                            .into_iter()
                            .enumerate()
                            .map(|(id, (label, action))| {
                                div()
                                    .id(("control", id))
                                    .px(px(9.))
                                    .py(px(5.))
                                    .rounded_md()
                                    .when(matches!(action, Action::Toggle), |d| {
                                        d.bg(rgb(accent)).text_color(rgb(bg))
                                    })
                                    .hover(|d| d.bg(rgb(hover)).text_color(rgb(fg)))
                                    .cursor_pointer()
                                    .child(label.to_owned())
                                    .on_click(cx.listener(move |this, _, _, _| {
                                        this.player.dispatch(action.clone())
                                    }))
                            }),
                    ),
            )
    }
}

impl Render for Viewer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let controls = self.player.state().controls;
        let video = div()
            .id("video")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .children(
                self.image
                    .clone()
                    .map(|frame| img(frame).size_full().object_fit(ObjectFit::Fill)),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, _| {
                let point = event.position();
                let size = window.viewport_size();
                let height = size.height - px(if controls { BAR } else { 0. });
                this.player.dispatch(if event.click_count() == 2 {
                    Action::Fullscreen
                } else {
                    Action::Pointer((point.x / size.width).into(), (point.y / height).into())
                });
            }));
        div()
            .id("viewer")
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x000000))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_move(cx.listener(|this, _, _, _| this.player.dispatch(Action::Motion)))
            .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, _, _| {
                let delta = event.delta.pixel_delta(px(30.)).y;
                this.player
                    .dispatch(Action::Scroll(f32::from(delta) as f64));
            }))
            .on_drop(cx.listener(|this, files: &ExternalPaths, _, _| {
                this.player.dispatch(Action::Files(files.paths().to_vec()));
            }))
            .child(video)
            .when(controls, |root| root.child(self.controls(cx)))
    }
}

fn main() {
    let player = Player::new("gpui");
    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1000.), px(650.)), cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(832.), px(360.))),
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title("VideoPlayer · gpui");
                cx.new(|cx| Viewer::new(player, window, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
