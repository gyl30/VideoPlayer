mod window;

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use player_core::{Action, Frame, Player};
use window::WindowInput;
use xilem::{
    Blob, Color, ImageFormat, WidgetView, WindowOptions, Xilem,
    core::fork,
    dpi::LogicalSize,
    masonry::{
        peniko::{ImageAlphaType, ImageData},
        properties::{
            Background, ContentColor, Padding, ThumbColor,
            types::{AsUnit, CrossAxisAlignment, MainAxisAlignment},
        },
    },
    view::{
        Axis, FlexExt, button, flex, flex_col, flex_row, image, label, sized_box, slider, task,
    },
};

fn rgb(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    Color::from_rgb8(r, g, b)
}

struct App {
    player: Player,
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
    let control = move |text: &str, action: Action| {
        let primary = matches!(action, Action::Toggle);
        let caption = label(text.to_owned()).text_size(14.).prop(ContentColor {
            color: rgb(if primary { bg } else { fg }),
        });
        button(caption, move |app: &mut App| {
            app.player.dispatch(action.clone())
        })
        .prop(Background::Color(rgb(if primary { accent } else { hover })))
        .prop(Padding::from_vh(6., 6.))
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
        segment(rgb(hover), 1. - s.progress),
    ))
    .gap(0.px())
    .cross_axis_alignment(CrossAxisAlignment::Center);
    let transport = flex_row((
        control("打开", Action::Open),
        control("上一项", Action::Previous),
        control("−15", Action::Back),
        control(
            if s.playing && !s.paused {
                "暂停"
            } else {
                "播放"
            },
            Action::Toggle,
        ),
        control("+15", Action::Forward),
        control("下一项", Action::Next),
        control("停止", Action::Stop),
    ))
    .gap(6.px());
    let tools = flex_row((
        control(&format!("{}%", s.volume), Action::Mute),
        sized_box(
            slider(0., 150., s.volume as f64, |app: &mut App, value| {
                app.player.dispatch(Action::Volume(value.round() as u32));
            })
            .prop(ThumbColor(rgb(accent))),
        )
        .width(100.px()),
        control(&s.rate, Action::Speed),
        control("列表", Action::Playlist),
        control("更多", Action::Menu),
        control(
            if s.fullscreen {
                "退出全屏"
            } else {
                "全屏"
            },
            Action::Fullscreen,
        ),
    ))
    .gap(6.px());
    let input = app.input.borrow();
    let axis = if input.compact() {
        Axis::Vertical
    } else {
        Axis::Horizontal
    };
    let row = flex(
        axis,
        (
            transport,
            label(s.time.clone())
                .text_size(13.)
                .prop(ContentColor { color: rgb(fg) }),
            tools,
        ),
    )
    .cross_axis_alignment(CrossAxisAlignment::Center)
    .main_axis_alignment(MainAxisAlignment::SpaceEvenly)
    .gap(if input.compact() { 4.px() } else { 8.px() })
    .must_fill_major_axis(!input.compact());
    sized_box(
        flex_col((
            sized_box(seek)
                .expand_width()
                .prop(Padding::from_vh(3., 16.)),
            row,
        ))
        .main_axis_alignment(MainAxisAlignment::Center)
        .gap(8.px()),
    )
    .expand_width()
    .height((input.bar_height() as f32).px())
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
