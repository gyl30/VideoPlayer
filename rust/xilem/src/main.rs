mod window;

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use player_core::{Action, Control, Frame, Player, ui};
use window::WindowInput;
use xilem::{
    Blob, Color, ImageFormat, WidgetView, WindowOptions, Xilem,
    core::fork,
    dpi::LogicalSize,
    masonry::{
        peniko::{ImageAlphaType, ImageData},
        properties::{
            Background, BarColor, BorderColor, BorderWidth, ContentColor, DisabledBackground,
            Padding, ThumbColor,
            types::{AsUnit, CrossAxisAlignment, MainAxisAlignment},
        },
    },
    view::{FlexExt, button, flex_col, flex_row, image, label, sized_box, slider, task},
};

fn rgb(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    Color::from_rgb8(r, g, b)
}

struct App {
    player: Player,
    icons: RefCell<std::collections::HashMap<ui::Icon, ImageData>>,
    frame: ImageData,
    input: Rc<RefCell<WindowInput>>,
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
    fn update(&mut self) {
        let mut input = self.input.borrow_mut();
        for action in input.actions.drain(..) {
            self.player.dispatch(action);
        }
        input.controls = self.player.state().controls;
        let (width, height) = input.picture_size();
        self.player.resize(width as u32, height as u32);
        self.player.tick();
        input.request = self.player.take_window_request();
        input.editing = self.player.text_input();
        if input.wayland && self.player.state().on_top {
            self.player.on_top_failed();
        }
        if let Some(frame) = self.player.frame() {
            self.frame = pixels(frame);
        }
        let state = self.player.state();
        input.fullscreen = state.fullscreen;
        input.on_top = state.on_top;
    }
}

fn controls(app: &App) -> impl WidgetView<App> + use<> {
    let s = app.player.state();
    let (bg, fg, accent, hover) = player_core::palette(&s.theme);
    let control = |c: Control| {
        let icon = c.icon(s).expect("倍速使用文字按钮");
        let data = app
            .icons
            .borrow_mut()
            .entry(icon)
            .or_insert_with(|| {
                pixels(Frame {
                    width: 44,
                    height: 44,
                    rgba: icon.rgba(44),
                })
            })
            .clone();
        let child = sized_box(image(data)).width(22.px()).height(22.px());
        let color = if c == Control::Toggle && c.enabled(s) {
            accent
        } else if s.focus == Some(c) {
            hover
        } else {
            bg
        };
        sized_box(
            button(child, move |app: &mut App| app.player.dispatch(c.into()))
                .disabled(!c.enabled(s))
                .prop(Background::Color(rgb(color)))
                .prop(DisabledBackground(Background::Color(rgb(bg))))
                .prop(BorderColor {
                    color: rgb(if s.focus == Some(c) { accent } else { bg }),
                })
                .prop(BorderWidth { width: 1. })
                .prop(Padding::from_vh(0., 0.)),
        )
        .width((c.width() as f32).px())
        .height(36.px())
    };
    // Masonry 0.4 的 Slider 最宽 200 像素，时间轴需要占满窗口。
    let segment = |color, weight: f64| {
        sized_box(label(""))
            .height(5.px())
            .expand_width()
            .prop(Background::Color(color))
            .flex(weight.max(0.0001))
    };
    let seek = flex_row((
        segment(rgb(accent), s.progress),
        sized_box(label(""))
            .height(12.px())
            .width(10.px())
            .prop(Background::Color(rgb(accent))),
        segment(rgb(s.colors().disabled), 1. - s.progress),
    ))
    .gap(0.px())
    .cross_axis_alignment(CrossAxisAlignment::Center);
    let speed = sized_box(
        button(
            label(s.rate.clone())
                .text_size(13.)
                .prop(ContentColor { color: rgb(fg) }),
            |app: &mut App| app.player.dispatch(Control::Speed.into()),
        )
        .prop(BorderColor {
            color: rgb(if s.focus == Some(Control::Speed) {
                accent
            } else {
                bg
            }),
        })
        .prop(Background::Color(rgb(if s.focus == Some(Control::Speed) {
            hover
        } else {
            bg
        })))
        .prop(Padding::from_vh(0., 0.)),
    )
    .width(54.px())
    .height(36.px());
    let input = app.input.borrow();
    let volume = (!input.compact()).then(|| {
        sized_box(
            slider(0., 150., s.volume as f64, |app: &mut App, value| {
                app.player.dispatch(Action::Volume(value.round() as u32))
            })
            .prop(Background::Color(rgb(s.colors().disabled)))
            .prop(BarColor(rgb(accent)))
            .prop(ThumbColor(rgb(accent))),
        )
        .width(88.px())
    });
    let left = flex_row((
        control(Control::Stop),
        speed,
        control(Control::Mute),
        volume,
    ))
    .gap(2.px())
    .cross_axis_alignment(CrossAxisAlignment::Center)
    .main_axis_alignment(MainAxisAlignment::Start)
    .must_fill_major_axis(true)
    .flex(1.);
    let center = flex_row(ui::TRANSPORT.map(control).into_iter().collect::<Vec<_>>()).gap(2.px());
    let right = flex_row(ui::WINDOW.map(control).into_iter().collect::<Vec<_>>())
        .gap(2.px())
        .main_axis_alignment(MainAxisAlignment::End)
        .must_fill_major_axis(true)
        .flex(1.);
    let row = flex_row((left, center, right))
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
    sized_box(flex_col((sized_box(timeline).height(38.px()).expand_width(), row)).gap(0.px()))
        .expand_width()
        .height((input.bar_height() as f32).px())
        .prop(Padding::from_vh(0., 12.))
        .prop(Background::Color(rgb(bg)))
}

fn view(app: &mut App) -> impl WidgetView<App> + use<> {
    let picture = sized_box(image(app.frame.clone())).expand().flex(1_f64);
    let panel = app.player.state().controls.then(|| controls(app));
    fork(
        flex_col((picture, panel))
            .gap(0.px())
            .must_fill_major_axis(true),
        task(
            |proxy| async move {
                while proxy.message(()).is_ok() {
                    xilem::tokio::time::sleep(Duration::from_millis(33)).await;
                }
            },
            |app: &mut App, ()| app.update(),
        ),
    )
}

fn main() -> Result<(), xilem::winit::error::EventLoopError> {
    let input = Rc::new(RefCell::new(WindowInput::default()));
    let app = App {
        icons: Default::default(),
        player: Player::new("xilem"),
        frame: pixels(Frame {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 255],
        }),
        input: input.clone(),
    };
    let options = WindowOptions::new("VideoPlayer · xilem")
        .with_initial_inner_size(LogicalSize::new(1000., 650.))
        .with_min_inner_size(LogicalSize::new(500., 320.));
    let builder = Xilem::new_simple(app, view, options);
    let events = xilem::EventLoop::with_user_event().build()?;
    let proxy = events.create_proxy();
    let (driver, windows) =
        builder.into_driver_and_windows(move |event| proxy.send_event(event).map_err(|e| e.0));
    let mut desktop = window::Desktop::new(input, driver, &events, windows);
    events.run_app(&mut desktop)
}
