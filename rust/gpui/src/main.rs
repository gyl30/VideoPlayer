mod title;
use gpui::{
    AccessibleAction, App, Bounds, Context, ExternalPaths, FocusHandle, KeyDownEvent, MouseButton,
    MouseMoveEvent, ObjectFit, RenderImage, Window, WindowBounds, WindowOptions, div, img,
    prelude::*, px, relative, rgb, size,
};
use player_core::{
    Action, Control, Player,
    ui::{self, SurfaceEvent},
};
use std::{rc::Rc, sync::Arc};

const BAR: f32 = ui::layout::BAR_HEIGHT as f32;
fn track(value: f32, colors: ui::Colors, volume: Option<(u32, u32)>) -> impl IntoElement {
    let seek = volume.is_none();
    let (fill, handle) = volume.unwrap_or((colors.accent, 0xffffff));
    let radius = if seek { 7. } else { 5. };
    div()
        .w_full()
        .h(px(4.))
        .rounded_md()
        .bg(rgb(colors.slider_groove))
        .child(div().w(relative(value)).h_full().rounded_md().bg(rgb(fill)))
        .child(
            div()
                .absolute()
                .left(relative(value))
                .ml(px(-radius))
                .top(px(2. - radius))
                .size(px(2. * radius))
                .rounded_full()
                .bg(rgb(handle))
                .when(!seek, |d| {
                    d.group_hover("volume", |s| s.size(px(13.)).top(px(-4.5)).ml(px(-6.5)))
                })
                .when(seek, |d| d.border_2().border_color(rgb(colors.accent))),
        )
}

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

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Seek,
    Volume,
}

struct Viewer {
    player: Player,
    rendered: ui::State,
    pointer: Option<gpui::Point<gpui::Pixels>>,
    caption: player_core::TitleBar,
    caption_image: Option<Arc<RenderImage>>,
    frameless_x11: bool,
    pressed: Option<ui::title::Button>,
    platform: Rc<dyn gpui::Platform>,
    icons: std::collections::HashMap<ui::Icon, Arc<RenderImage>>,
    focus: FocusHandle,
    image: Option<Arc<RenderImage>>,
    fullscreen: bool,
    drag: Option<Drag>,
    title: gpui::SharedString,
    #[cfg(target_os = "linux")]
    on_top: bool,
}

fn replace_image(
    slot: &mut Option<Arc<RenderImage>>,
    mut frame: player_core::Frame,
    window: &mut Window,
) {
    // GPUI 的图集按 BGRA 顺序读取通道。
    for pixel in frame.rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    if let Some(image) = image::RgbaImage::from_raw(frame.width, frame.height, frame.rgba) {
        let next = Arc::new(RenderImage::new(vec![image::Frame::new(image)]));
        if let Some(previous) = slot.replace(next) {
            let _ = window.drop_image(previous);
        }
    }
}

impl Viewer {
    fn new(
        player: Player,
        platform: Rc<dyn gpui::Platform>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let viewer = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            viewer
                .update(cx, |this, _| !this.player.handle_close_request())
                .unwrap_or(true)
        });
        cx.observe_window_activation(window, |this, window, cx| {
            cx.notify();
            if !window.is_window_active() {
                this.pressed = None;
                this.drag = None;
                this.player.dispatch(Action::CancelSeek);
                this.player.dispatch(Action::ControlsHover(false));
                this.player
                    .dispatch(Action::Surface(SurfaceEvent::Leave, 0., 0.));
            }
        })
        .detach();
        cx.spawn_in(window, async move |view, cx| {
            while let Ok(interval) = view.update_in(cx, |view, window, cx| {
                view.tick(window, cx);
                view.player.refresh_interval()
            }) {
                cx.background_executor().timer(interval).await;
            }
        })
        .detach();
        Self {
            player,
            rendered: Default::default(),
            pointer: None,
            caption: Default::default(),
            caption_image: None,
            frameless_x11: title::hide_x11_frame(window),
            pressed: None,
            platform,
            icons: Default::default(),
            focus,
            image: None,
            fullscreen: false,
            drag: None,
            title: Default::default(),
            #[cfg(target_os = "linux")]
            on_top: false,
        }
    }

    fn content_width(&self, window: &Window) -> f32 {
        (f32::from(window.viewport_size().width) - 2. * self.window_frame(window).width as f32)
            .max(1.)
    }

    fn fraction(&self, x: gpui::Pixels, window: &Window) -> f64 {
        ui::layout::seek_fraction(
            f64::from(f32::from(x)) - f64::from(self.window_frame(window).width),
            self.content_width(window).into(),
        )
    }

    fn video_height(&self, window: &Window) -> f32 {
        let state = self.player.state();
        let inset = if state.controls && !state.fullscreen {
            BAR
        } else {
            0.
        };
        (f32::from(window.viewport_size().height)
            - inset
            - self.header_height(window)
            - self.window_frame(window).width as f32)
            .max(1.)
    }

    fn surface(
        &mut self,
        window: &Window,
        p: gpui::Point<gpui::Pixels>,
        kind: Option<SurfaceEvent>,
    ) {
        let x = (f64::from(f32::from(p.x)) - f64::from(self.window_frame(window).width))
            / f64::from(self.content_width(window));
        let y = f64::from(f32::from(p.y) - self.header_height(window))
            / f64::from(self.video_height(window));
        self.player.dispatch(match kind {
            Some(event) => Action::Surface(event, x, y),
            None => Action::Pointer(x, y),
        });
    }

    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.player.resize_in_window(
            self.content_width(window) as u32,
            self.video_height(window) as u32,
            f32::from(window.viewport_size().width) as u32,
        );
        if let Some(id) = player_core::x11_id(window) {
            self.player.attach_x11_window_with_minimum(id);
        }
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
        if state.fullscreen
            && !state.cursor_visible
            && window.is_window_active()
            && cx.is_cursor_visible()
        {
            self.platform.hide_cursor_until_mouse_moves();
        }
        let title = state.window_title();
        if self.title.as_str() != title {
            window.set_window_title(&title);
            self.title = title.into();
        }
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
        if let Some(frame) = self.player.frame() {
            replace_image(&mut self.image, frame, window);
        } else if self.player.state() == &self.rendered
            && self.pointer == Self::pointer(window)
            && !(self.caption.scrolling() && self.header_height(window) > 0.)
        {
            return;
        }
        cx.notify();
    }

    fn pointer(window: &Window) -> Option<gpui::Point<gpui::Pixels>> {
        window.is_window_hovered().then(|| window.mouse_position())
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
        let key = ui::shortcuts::chord(
            &stroke.key,
            mods.control || mods.platform,
            mods.shift,
            mods.alt,
        );
        self.player.dispatch(Action::Key(key));
    }

    fn controls(&mut self, width: u32, cx: &mut Context<Self>) -> impl IntoElement {
        let state = &self.rendered;
        let (_, fg, accent, hover) = player_core::palette(&state.theme);
        let style = state.controls_style();
        let timeline = state.timeline.clone();
        let marks = gpui::canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let x = |v: f64| (bounds.size.width * v as f32).min(bounds.size.width - px(2.));
                let mut mark = |left, width, top: gpui::Pixels, color| {
                    let rect = Bounds::new(
                        gpui::point(bounds.left() + left, bounds.top() + top),
                        size(width, bounds.size.height - top),
                    );
                    window.paint_quad(gpui::fill(rect, rgb(color)));
                };
                for (value, label) in timeline.markers() {
                    if label.is_empty() {
                        mark(x(value), px(2.), bounds.size.height - px(3.), fg);
                    } else {
                        mark(x(value), px(2.), px(0.), accent);
                    }
                }
                if let Some((a, b)) = timeline.a.zip(timeline.b) {
                    let rect = Bounds::new(
                        gpui::point(bounds.left() + x(a), bounds.top()),
                        size((x(b) - x(a)).max(px(2.)), px(2.)),
                    );
                    window.paint_quad(gpui::fill(rect, rgb(accent)));
                }
            },
        )
        .absolute()
        .size_full();
        let seek = div()
            .id("seek")
            .role(gpui::Role::Slider)
            .aria_label("播放进度")
            .aria_value(state.elapsed.clone())
            .aria_numeric_value(state.progress * 100.)
            .h(px(24.))
            .flex_1()
            .flex()
            .items_center()
            .when(state.can_seek, |el| el.cursor_pointer())
            .child(track(state.progress as f32, state.colors(), None))
            .child(marks)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, _| {
                    if this.player.state().can_seek {
                        this.drag = Some(Drag::Seek);
                        this.drag_to(event.position.x, window);
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, window, _| {
                if this.drag.is_none() {
                    this.player
                        .dispatch(Action::Hover(this.fraction(event.position.x, window)));
                }
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                if !hovered {
                    this.player.dispatch(Action::Leave);
                }
            }));
        let mut button = |c: Control| {
            let enabled = c.enabled(state);
            let tip = c.tooltip(state);
            let mut el = div()
                .id(("control", c as usize))
                .role(gpui::Role::Button)
                .aria_label(c.label(state))
                .when(c == Control::Playlist, |d| {
                    d.aria_expanded(state.playlist_open)
                })
                .flex()
                .items_center()
                .justify_center()
                .w(px(c.width() as f32))
                .h(px(c.height() as f32))
                .rounded_md()
                .when(c == Control::Playlist && state.playlist_open, |d| {
                    d.bg(rgb(hover))
                })
                .when(state.focus == Some(c), |d| {
                    d.border_2().border_color(rgb(fg))
                })
                .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone())).into())
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .hover(|d| d.bg(rgb(style.hover)))
                        .on_click(cx.listener(move |this, _, _, _| this.player.dispatch(c.into())))
                });
            if let Some(icon) = c.icon(state) {
                let size = c.icon_size();
                let image = self.icons.entry(icon).or_insert_with(|| {
                    let mut rgba = icon.rgba(size);
                    for pixel in rgba.as_chunks_mut::<4>().0 {
                        pixel.swap(0, 2);
                    }
                    let image = image::RgbaImage::from_raw(size, size, rgba).unwrap();
                    Arc::new(RenderImage::new(vec![image::Frame::new(image)]))
                });
                el = el.child(img(image.clone()).size(px(size as f32)));
            } else {
                el = el.child(state.rate_label());
            }
            el
        };
        let row = || div().flex().items_center().gap(px(ui::layout::GAP as f32));
        let vol = state.volume;
        let level = state.slider_volume() as f32 / 100.;
        let volume_width = ui::layout::volume_width(width);
        let mut volume = div()
            .id("volume")
            .group("volume")
            .role(gpui::Role::Slider)
            .aria_label("音量")
            .aria_numeric_value(vol.into())
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(150.)
            .aria_numeric_value_step(5.)
            .flex()
            .items_center()
            .w(px(volume_width as f32))
            .h(px(32.))
            .cursor_pointer()
            .tooltip(move |_, cx| cx.new(|_| Tip(format!("{vol}%"))).into())
            .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, _, cx| {
                cx.stop_propagation();
                let delta = event.delta.pixel_delta(px(30.)).y;
                this.player
                    .dispatch(Action::VolumeStep(f32::from(delta) as f64));
            }))
            .child(div().mx(px(7.)).flex_1().child(track(
                level,
                state.colors(),
                Some((state.volume_fill(), state.volume_handle())),
            )))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, window, _| {
                    this.drag = Some(Drag::Volume);
                    this.drag_to(e.position.x, window)
                }),
            );
        for action in [
            AccessibleAction::Increment,
            AccessibleAction::Decrement,
            AccessibleAction::SetValue,
        ] {
            let view = cx.weak_entity();
            volume = volume.on_a11y_action(action, move |data, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    let current = this.player.state().volume;
                    let value = match action {
                        AccessibleAction::Increment => current + 5,
                        AccessibleAction::Decrement => current.saturating_sub(5),
                        _ => {
                            let Some(gpui::accesskit::ActionData::NumericValue(v)) = data else {
                                return;
                            };
                            if !v.is_finite() {
                                return;
                            }
                            v.round() as u32
                        }
                    };
                    this.player.dispatch(Action::Volume(value));
                    cx.notify();
                });
            });
        }
        let (elapsed, total) = state.times();
        div()
            .flex()
            .flex_col()
            .id("controls")
            .w_full()
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, _| {
                this.drag_to(e.position.x, window);
            }))
            .when(state.fullscreen, |d| {
                d.absolute().bottom_0().block_mouse_except_scroll()
            })
            .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                this.player.dispatch(Action::ControlsHover(*hovered))
            }))
            .justify_between()
            .pb(px(11.))
            .h(px(BAR))
            .text_size(px(13.))
            .bg(gpui::linear_gradient(
                180.,
                gpui::linear_color_stop(rgb(style.top), 0.),
                gpui::linear_color_stop(rgb(style.bottom), 1.),
            ))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .w_full()
                    .h(px(1.))
                    .bg(rgb(style.edge)),
            )
            .text_color(rgb(fg))
            .child(
                div()
                    .flex()
                    .items_center()
                    .px(px(ui::layout::PADDING as f32))
                    .h(px(28.))
                    .child(div().w(px(72.)).child(elapsed.to_owned()))
                    .child(seek)
                    .child(div().w(px(72.)).text_right().child(total.to_owned())),
            )
            .child(
                row()
                    .px(px(ui::layout::TOOL_PADDING as f32))
                    .child(row().flex_1().children(ui::TOOLS.map(&mut button)).when(
                        !state.compact,
                        |d| {
                            d.child(volume).child(
                                div()
                                    .text_center()
                                    .text_color(rgb(state.volume_text_color()))
                                    .w(px(42.))
                                    .child(format!("{vol}%")),
                            )
                        },
                    ))
                    .child(
                        div().flex().items_center().pl(px(10.)).children(
                            ui::TRANSPORT
                                .into_iter()
                                .zip(ui::layout::transport_gaps(width))
                                .map(|(c, gap)| button(c).ml(px(gap as f32))),
                        ),
                    )
                    .child(
                        row()
                            .flex_1()
                            .justify_end()
                            .gap(px(6.))
                            .children(ui::WINDOW.map(&mut button)),
                    ),
            )
    }
    fn drag_to(&mut self, x: gpui::Pixels, window: &Window) {
        match self.drag {
            Some(Drag::Seek) => self
                .player
                .dispatch(Action::Scrub(self.fraction(x, window))),
            Some(Drag::Volume) => {
                self.set_volume(x - px(self.window_frame(window).width as f32), window)
            }
            None => {}
        }
    }

    fn release(&mut self, e: &gpui::MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.pressed.take().is_some() {
            cx.notify();
            return;
        }
        self.drag_to(e.position.x, window);
        match self.drag.take() {
            Some(Drag::Seek) => self.player.dispatch(Action::CommitSeek),
            Some(Drag::Volume) => {}
            None => self.surface(window, e.position, Some(SurfaceEvent::Up)),
        }
    }

    fn set_volume(&mut self, x: gpui::Pixels, window: &Window) {
        let width = ui::layout::volume_width(self.content_width(window) as u32);
        let value = ui::layout::volume_at(
            f64::from(f32::from(x) - ui::layout::VOLUME_LEFT as f32),
            width.into(),
        );
        self.player.dispatch(Action::Volume(value));
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.rendered.clone_from(self.player.state());
        self.pointer = Self::pointer(window);
        let header = self.header_height(window) > 0.;
        let frame = self.window_frame(window);
        let inset = px(frame.width as f32);
        let controls = self.player.state().controls;
        let video = div()
            .id("video")
            .role(gpui::Role::Image)
            .aria_label(self.player.state().accessible_text.clone())
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .children(
                self.image
                    .clone()
                    .map(|frame| img(frame).size_full().object_fit(ObjectFit::Fill)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, window, _| {
                    // GPUI 的 on_click 在拖动中会取消悬停，导致分隔条提前释放。
                    this.surface(window, e.position, Some(SurfaceEvent::Down));
                    let kind = if e.modifiers.control || e.modifiers.platform {
                        Some(SurfaceEvent::Toggle)
                    } else if e.modifiers.shift {
                        Some(SurfaceEvent::Range)
                    } else if e.click_count == 2 {
                        Some(SurfaceEvent::Double)
                    } else {
                        None
                    };
                    this.surface(window, e.position, kind);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, e: &gpui::MouseDownEvent, window, _| {
                    this.surface(window, e.position, Some(SurfaceEvent::Context))
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, _| {
                if this.drag.is_some() {
                    this.drag_to(e.position.x, window);
                } else {
                    this.surface(window, e.position, Some(SurfaceEvent::Move));
                }
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                if !hovered {
                    this.player
                        .dispatch(Action::Surface(SurfaceEvent::Leave, 0., 0.));
                }
            }));
        div()
            .id("viewer")
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x000000))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release))
            .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, _, _| {
                let delta = event.delta.pixel_delta(px(30.)).y;
                this.player
                    .dispatch(Action::Scroll(f32::from(delta) as f64));
            }))
            .on_drop(cx.listener(|this, files: &ExternalPaths, _, _| {
                this.player
                    .dispatch(Action::DropFiles(files.paths().to_vec()));
            }))
            .when(header, |root| {
                root.capture_any_mouse_down(|event, window, cx| {
                    if event.button == MouseButton::Left
                        && let Some((edge, _)) = title::resize(window, event.position)
                    {
                        cx.stop_propagation();
                        window.start_window_resize(edge);
                    }
                })
                .when_some(
                    title::resize(window, window.mouse_position()),
                    |root, (_, cursor)| root.cursor(cursor),
                )
                .child(self.header(window, cx))
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .bg(rgb(frame.color))
                    .px(inset)
                    .pb(inset)
                    .child(video)
                    .when(controls, |root| {
                        root.child(self.controls(self.content_width(window) as u32, cx))
                    }),
            )
    }
}

fn main() {
    let player = Player::new("gpui");
    let platform = gpui_platform::current_platform(false);
    gpui::Application::with_platform(platform.clone()).run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1000.), px(650.)), cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.open_window(
            WindowOptions {
                window_decorations: Some(gpui::WindowDecorations::Client),
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(
                    px(ui::layout::MIN_WIDTH as f32),
                    px(ui::layout::MIN_HEIGHT as f32),
                )),
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title("VideoPlayer · gpui");
                cx.new(|cx| Viewer::new(player, platform, window, cx))
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
