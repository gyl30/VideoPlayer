use gpui::{
    App, Bounds, ClickEvent, Context, ExternalPaths, FocusHandle, KeyDownEvent, MouseButton,
    MouseMoveEvent, ObjectFit, RenderImage, Window, WindowBounds, WindowOptions, div, img,
    prelude::*, px, relative, rgb, size,
};
use player_core::{Action, Control, Player, ui};
use std::{sync::Arc, time::Duration};

const BAR: f32 = ui::layout::BAR_HEIGHT as f32;
struct Tip(String);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.))
            .py(px(5.))
            .rounded_md()
            .bg(rgb(0x303638))
            .text_color(rgb(0xffffff))
            .text_size(px(13.))
            .child(self.0.clone())
    }
}

struct Viewer {
    player: Player,
    icons: std::collections::HashMap<ui::Icon, Arc<RenderImage>>,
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
            icons: Default::default(),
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
                self.on_top = false;
                self.player.on_top_failed();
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

    fn controls(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.player.state().clone();
        let (bg, fg, accent, hover) = player_core::palette(&state.theme);
        let position = |x: gpui::Pixels, window: &Window| {
            ui::layout::seek_fraction(
                f32::from(x) as f64,
                f32::from(window.viewport_size().width) as f64,
            )
        };
        let seek = div()
            .id("seek")
            .h(px(24.))
            .flex_1()
            .flex()
            .items_center()
            .when(state.can_seek, |el| el.cursor_pointer())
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
        let mut button = |c: Control| {
            let enabled = c.enabled(&state);
            let tip = c.tooltip(&state);
            let mut el = div()
                .id(("control", c as usize))
                .flex()
                .items_center()
                .justify_center()
                .w(px(c.width() as f32))
                .h(px(36.))
                .rounded_md()
                .when(c == Control::Toggle, |d| {
                    d.bg(rgb(if enabled { accent } else { hover }))
                })
                .when(state.focus == Some(c), |d| {
                    d.border_2().border_color(rgb(fg))
                })
                .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone())).into())
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .when(c != Control::Toggle, |d| d.hover(|d| d.bg(rgb(hover))))
                        .on_click(cx.listener(move |this, _, _, _| this.player.dispatch(c.into())))
                });
            if let Some(icon) = c.icon(&state) {
                let image = self.icons.entry(icon).or_insert_with(|| {
                    let mut rgba = icon.rgba(44);
                    for pixel in rgba.as_chunks_mut::<4>().0 {
                        pixel.swap(0, 2);
                    }
                    let image = image::RgbaImage::from_raw(44, 44, rgba).unwrap();
                    Arc::new(RenderImage::new(vec![image::Frame::new(image)]))
                });
                el = el.child(img(image.clone()).size(px(22.)));
            } else {
                el = el.child(state.rate.clone());
            }
            el
        };
        let row = || div().flex().items_center().gap(px(ui::layout::GAP as f32));
        let vol = state.volume;
        let volume = div()
            .id("volume")
            .flex()
            .items_center()
            .w(px(ui::layout::VOLUME_WIDTH as f32))
            .h(px(24.))
            .cursor_pointer()
            .tooltip(move |_, cx| cx.new(|_| Tip(format!("{vol}%"))).into())
            .child(
                div()
                    .w_full()
                    .h(px(4.))
                    .bg(rgb(0x737981))
                    .rounded_md()
                    .child(
                        div()
                            .w(relative(vol as f32 / 150.))
                            .h_full()
                            .bg(rgb(accent))
                            .rounded_md(),
                    ),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, _, _| this.set_volume(e.position.x)),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, _| {
                if e.pressed_button == Some(MouseButton::Left) {
                    this.set_volume(e.position.x)
                }
            }));
        let (elapsed, total) = state.times();
        div()
            .flex()
            .flex_col()
            .justify_between()
            .px(px(12.))
            .py(px(8.))
            .h(px(BAR))
            .text_size(px(13.))
            .bg(rgb(bg))
            .text_color(rgb(fg))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(div().w(px(72.)).child(elapsed.to_owned()))
                    .child(seek)
                    .child(div().w(px(72.)).text_right().child(total.to_owned())),
            )
            .child(
                row()
                    .child(
                        row()
                            .flex_1()
                            .children(ui::TOOLS.map(&mut button))
                            .when(!state.compact, |d| d.child(volume)),
                    )
                    .child(row().children(ui::TRANSPORT.map(&mut button)))
                    .child(
                        row()
                            .flex_1()
                            .justify_end()
                            .children(ui::WINDOW.map(&mut button)),
                    ),
            )
    }
    fn set_volume(&mut self, x: gpui::Pixels) {
        let start =
            (ui::layout::PADDING + ui::layout::group_width(&ui::TOOLS) + ui::layout::GAP) as f32;
        let v = ((f32::from(x) - start) / ui::layout::VOLUME_WIDTH as f32).clamp(0., 1.);
        self.player
            .dispatch(Action::Volume((v * 150.).round() as u32));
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
                this.player.dispatch(
                    if event.click_count() == 2 && !this.player.state().menu_open {
                        Action::Fullscreen
                    } else {
                        Action::Pointer((point.x / size.width).into(), (point.y / height).into())
                    },
                );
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
                window_min_size: Some(size(px(ui::layout::MIN_WIDTH as f32), px(320.))),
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
