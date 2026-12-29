#[path = "../../desktop/track.rs"]
mod track;
mod volume;
mod window;

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use player_core::{Control, Frame, Player, ui};
use window::WindowInput;
use xilem::{
    Blob, Color, ImageFormat, WidgetView, WindowOptions, Xilem,
    core::{MessageResult, fork, map_message},
    dpi::LogicalSize,
    masonry::{
        peniko::{ImageAlphaType, ImageBrush, ImageData, ImageQuality},
        properties::{
            ActiveBackground, Background, BorderColor, BorderWidth, ContentColor,
            DisabledBackground, DisabledContentColor, Padding,
            types::{AsUnit, CrossAxisAlignment, MainAxisAlignment, UnitPoint},
        },
    },
    view::{FlexExt, button, flex_col, flex_row, image, label, sized_box, task, zstack},
};

fn rgb(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    Color::from_rgb8(r, g, b)
}

struct App {
    player: Player,
    icons: RefCell<std::collections::HashMap<ui::Icon, ImageData>>,
    frame: ImageData,
    caption: ImageData,
    title_bar: player_core::TitleBar,
    seek: ImageData,
    track: track::SeekTrack,
    input: Rc<RefCell<WindowInput>>,
    rendered: ui::State,
    geometry: (f64, f64, f64),
    tooltip: &'static str,
}

fn pixels(frame: Frame) -> ImageData {
    ImageData {
        data: Blob::new(Arc::new(frame.rgba)),
        format: ImageFormat::Rgba8,
        alpha_type: ImageAlphaType::Alpha,
        width: frame.width,
        height: frame.height,
    }
}

impl App {
    fn update(&mut self) -> bool {
        let mut input = self.input.borrow_mut();
        input.dispatch(&mut self.player);
        let visual = input.events.chrome.visual;
        let state = self.player.state();
        let view = window::Viewport::new(
            input.viewport.width,
            input.viewport.height,
            state,
            visual.window.frame(&state.theme, state.fullscreen),
        );
        self.player.resize(
            view.inner_width() as u32,
            view.content().picture_height() as u32,
        );
        self.player.attach_winit_window(input.xid);
        self.player.tick();
        if input.viewport.fullscreen != self.player.state().fullscreen {
            input.events.pointer.cancel(|a| self.player.dispatch(a));
        }
        input.request = self.player.take_window_request();
        input.editing = self.player.text_input();
        input.intercept_close = self.player.state().intercepts_close();
        if input.wayland && self.player.state().on_top {
            self.player.on_top_failed();
        }
        let mut changed = false;
        if let Some(frame) = self.player.frame() {
            changed = true;
            self.frame = pixels(frame);
        }
        let state = self.player.state();
        input.viewport = window::Viewport::new(
            view.width,
            view.height,
            state,
            visual.window.frame(&state.theme, state.fullscreen),
        );
        input.on_top = state.on_top;
        input.title = state.window_title();
        if !state.fullscreen
            && let Some(frame) =
                self.title_bar
                    .update(state, input.viewport.width as u32, visual.window)
        {
            self.caption = pixels(frame);
            changed = true;
        }
        let width =
            (input.viewport.inner_width() as u32).saturating_sub(2 * ui::layout::TIME_GUTTER);
        if state.controls
            && let Some(frame) = self.track.update(width, state)
        {
            self.seek = pixels(frame);
            changed = true;
        }
        changed
            || state != &self.rendered
            || self.geometry != (view.width, view.height, input.scale)
            || self.tooltip != visual.tooltip()
    }
}

// Masonry 0.4 的 Image 没有替代文本接口，Label 在 AccessKit 中提供同一控件的名称。
fn described_image(data: ImageBrush, description: String) -> impl WidgetView<App> + use<> {
    let hidden = ContentColor::new(Color::TRANSPARENT);
    zstack((
        label(description)
            .prop(hidden)
            .prop(DisabledContentColor(hidden)),
        image(data),
    ))
}

fn controls(app: &App) -> impl WidgetView<App> + use<> {
    let s = app.player.state();
    let (_, fg, accent, hover) = player_core::palette(&s.theme);
    let style = s.controls_style();
    let bg = Color::TRANSPARENT;
    let control = |c: Control| {
        let icon = c.icon(s).expect("倍速使用文字按钮");
        let size = c.icon_size();
        let data = app
            .icons
            .borrow_mut()
            .entry(icon)
            .or_insert_with(|| {
                pixels(Frame {
                    width: size,
                    height: size,
                    rgba: icon.rgba(size),
                })
            })
            .clone();
        let child = sized_box(described_image(data.into(), c.tooltip(s)))
            .width((size as f64).px())
            .height((size as f64).px());
        let color = if s.focus == Some(c) || (c == Control::Playlist && s.playlist_open) {
            rgb(hover)
        } else {
            bg
        };
        sized_box(
            button(child, move |app: &mut App| app.player.dispatch(c.into()))
                .disabled(!c.enabled(s))
                .prop(Background::Color(color))
                .prop(DisabledBackground(Background::Color(bg)))
                .prop(BorderColor {
                    color: if s.focus != Some(c) { bg } else { rgb(accent) },
                })
                .prop(BorderWidth { width: 1. })
                .prop(Padding::from_vh(0., 0.)),
        )
        .width((c.width() as f32).px())
        .height((c.height() as f32).px())
    };
    let seek = sized_box(described_image(app.seek.clone().into(), "播放进度".into()))
        .height(22.px())
        .expand_width();
    let speed = sized_box(
        button(
            label(s.rate_label())
                .text_size(13.)
                .prop(ContentColor { color: rgb(fg) }),
            |app: &mut App| app.player.dispatch(Control::Speed.into()),
        )
        .prop(BorderColor {
            color: if s.focus == Some(Control::Speed) {
                rgb(accent)
            } else {
                bg
            },
        })
        .prop(Background::Color(if s.focus == Some(Control::Speed) {
            rgb(hover)
        } else {
            bg
        }))
        .prop(Padding::from_vh(0., 0.)),
    )
    .width((Control::Speed.width() as f32).px())
    .height(38.px());
    let input = app.input.borrow();
    let width = input.viewport.inner_width() as u32;
    let volume = (!input.compact()).then(|| volume::Meter::new(s, width));
    let percent = (!input.compact()).then(|| {
        sized_box(
            label(format!("{}%", s.volume))
                .text_size(12.)
                .prop(ContentColor {
                    color: rgb(s.volume_text_color()),
                }),
        )
        .width(42.px())
    });
    let left = flex_row((control(Control::Mute), volume, percent))
        .gap((ui::layout::GAP as f32).px())
        .cross_axis_alignment(CrossAxisAlignment::Center)
        .main_axis_alignment(MainAxisAlignment::Start)
        .must_fill_major_axis(true)
        .flex(1.);
    let gaps = ui::layout::transport_gaps(width);
    let gap = |index: usize| xilem::view::FlexSpacer::Fixed((gaps[index] as f64).px());
    let center = flex_row((
        xilem::view::FlexSpacer::Fixed(10.px()),
        control(Control::Stop),
        gap(1),
        control(Control::Previous),
        gap(2),
        control(Control::Back),
        gap(3),
        control(Control::Toggle),
        gap(4),
        control(Control::Forward),
        gap(5),
        control(Control::Next),
        gap(6),
        speed,
    ))
    .gap(0.px())
    .cross_axis_alignment(CrossAxisAlignment::Center);
    let right = flex_row(ui::WINDOW.map(control).into_iter().collect::<Vec<_>>())
        .gap(6.px())
        .main_axis_alignment(MainAxisAlignment::End)
        .must_fill_major_axis(true)
        .flex(1.);
    let row = flex_row((left, center, right))
        .cross_axis_alignment(CrossAxisAlignment::Center)
        .gap(0.px())
        .must_fill_major_axis(true);
    let (start, end) = s.times();
    let time = |value: &str| {
        sized_box(
            label(value.to_owned())
                .text_size(12.)
                .prop(ContentColor { color: rgb(fg) }),
        )
        .width(72.px())
    };
    let timeline = flex_row((time(start), seek.flex(1.), time(end)))
        .gap(0.px())
        .cross_axis_alignment(CrossAxisAlignment::Center);
    let timeline = sized_box(timeline)
        .height(28.px())
        .expand_width()
        .prop(Padding::horizontal(ui::layout::PADDING as f64));
    let row = sized_box(row)
        .expand_width()
        .prop(Padding::horizontal(ui::layout::TOOL_PADDING as f64));
    sized_box(flex_col((timeline, row)).gap(9.px()))
        .expand_width()
        .height((ui::layout::BAR_HEIGHT as f32).px())
        .prop(Background::Gradient(
            xilem::masonry::properties::types::Gradient::new_linear(0.).with_stops([
                (0., rgb(style.edge)),
                (1. / 96., rgb(style.top)),
                (1., rgb(style.bottom)),
            ]),
        ))
}

fn caption(app: &App) -> impl WidgetView<App> + use<> {
    let input = app.input.borrow();
    let maximized = input.events.chrome.visual.window.maximized;
    let layout = input.viewport.title;
    let height = (layout.height as f32).px();
    let transparent = Background::Color(Color::TRANSPARENT);
    let buttons = layout
        .buttons
        .into_iter()
        .map(|key| {
            let text = label(key.label(maximized))
                .text_size(11.)
                .prop(ContentColor::new(Color::TRANSPARENT));
            sized_box(
                button(text, move |app: &mut App| {
                    app.input.borrow_mut().events.chrome.button = Some(key);
                })
                .prop(transparent.clone())
                .prop(ActiveBackground(transparent.clone()))
                .prop(BorderWidth { width: 0. })
                .prop(Padding::from_vh(0., 0.)),
            )
            .height(height)
            .width((layout.button_width(key) as f32).px())
        })
        .collect::<Vec<_>>();
    // 图标已按逻辑像素光栅化，避免 Vello 再次平滑 1px 的线条。
    let brush = ImageBrush::new(app.caption.clone()).with_quality(ImageQuality::Low);
    let strip = sized_box(described_image(brush, input.title.clone()))
        .expand_width()
        .height(height);
    let align = if layout.left {
        UnitPoint::LEFT
    } else {
        UnitPoint::RIGHT
    };
    let actions =
        sized_box(flex_row(buttons).gap(0.px())).prop(Padding::horizontal(layout.inset.into()));
    sized_box(zstack((strip, actions)).alignment(align))
        .expand_width()
        .height(height)
}

fn view(app: &mut App) -> impl WidgetView<App> + use<> {
    app.rendered.clone_from(app.player.state());
    let state = app.player.state();
    let bottom = if state.controls && !state.fullscreen {
        ui::layout::BAR_HEIGHT as f64
    } else {
        0.
    };
    let input = app.input.borrow();
    app.geometry = (input.viewport.width, input.viewport.height, input.scale);
    let mut brush = ImageBrush::new(app.frame.clone());
    if input.scale == 1.
        && input.viewport.inner_width() == f64::from(app.frame.width)
        && input.viewport.content().picture_height() == f64::from(app.frame.height)
    {
        brush = brush.with_quality(ImageQuality::Low);
    }
    let picture = sized_box(described_image(brush, state.accessible_text.clone()))
        .expand()
        .prop(Padding::bottom(bottom));
    let panel = state.controls.then(|| controls(app));
    let video = zstack((picture, panel)).alignment(UnitPoint::BOTTOM);
    let tip = input.events.chrome.visual.tooltip();
    app.tooltip = tip;
    let hint = (!state.fullscreen && !tip.is_empty()).then(|| {
        sized_box(
            label(tip)
                .text_size(12.)
                .prop(ContentColor::new(rgb(0xffffff))),
        )
        .prop(Padding::from_vh(5., 10.))
        .prop(Background::Color(rgb(0x2a2a2a)))
    });
    let corner = if input.viewport.title.left {
        UnitPoint::TOP_LEFT
    } else {
        UnitPoint::TOP_RIGHT
    };
    let frame = input.viewport.frame;
    let edge = f64::from(frame.width);
    let video = sized_box(zstack((video, hint)).alignment(corner))
        .expand()
        .prop(Padding {
            left: edge,
            right: edge,
            top: 0.,
            bottom: edge,
        })
        .prop(Background::Color(rgb(frame.color)));
    let bar = (!state.fullscreen).then(|| caption(app));
    let tick = task(
        |proxy| async move {
            loop {
                let (reply, interval) = xilem::tokio::sync::oneshot::channel();
                if proxy.message(reply).is_err() {
                    break;
                }
                let Ok(delay) = interval.await else { break };
                xilem::tokio::time::sleep(delay).await;
            }
        },
        |app: &mut App, reply: xilem::tokio::sync::oneshot::Sender<Duration>| {
            let changed = app.update();
            let _ = reply.send(app.player.refresh_interval());
            changed
        },
    );
    fork(
        flex_col((bar, video.flex(1.))).gap(0.px()),
        map_message(tick, |_, result| match result {
            MessageResult::Action(false) => MessageResult::Nop,
            other => other.map(|_| ()),
        }),
    )
}

fn main() -> Result<(), xilem::winit::error::EventLoopError> {
    let input = Rc::new(RefCell::new(WindowInput::default()));
    let blank = pixels(Frame {
        width: 1,
        height: 1,
        rgba: vec![0, 0, 0, 255],
    });
    let app = App {
        icons: Default::default(),
        player: Player::new("xilem"),
        frame: blank.clone(),
        caption: blank.clone(),
        title_bar: Default::default(),
        seek: blank,
        track: Default::default(),
        input: input.clone(),
        rendered: Default::default(),
        geometry: Default::default(),
        tooltip: "",
    };
    let options = WindowOptions::new(app.player.state().window_title())
        .with_decorations(false)
        .with_initial_inner_size(LogicalSize::new(1000., 650.))
        .with_min_inner_size(LogicalSize::new(
            player_core::ui::layout::MIN_WIDTH as f64,
            player_core::ui::layout::MIN_HEIGHT as f64,
        ));
    let builder = Xilem::new_simple(app, view, options);
    let events = xilem::EventLoop::with_user_event().build()?;
    let proxy = events.create_proxy();
    let (driver, windows) =
        builder.into_driver_and_windows(move |event| proxy.send_event(event).map_err(|e| e.0));
    let mut desktop = window::Desktop::new(input, driver, &events, windows);
    events.run_app(&mut desktop)
}
