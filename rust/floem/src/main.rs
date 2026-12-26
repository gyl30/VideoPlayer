use std::{sync::Arc, time::Duration};

use floem::{
    Application, ViewId, WindowIdExt,
    action::exec_after,
    close_window,
    context::PaintCx,
    event::{Event, EventListener},
    keyboard::{Key, KeyEvent},
    kurbo::Size,
    new_window,
    peniko::{Blob, Format, Image},
    prelude::*,
    window::{Fullscreen, WindowConfig, WindowId, WindowLevel},
};
use floem_renderer::{Img, Renderer};
use player_core::{Action, Player, State};

fn rgb(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    Color::rgb8(r, g, b)
}
type Actions = RwSignal<Vec<Action>>;

fn dispatch(actions: Actions, action: Action) {
    actions.update(|list| list.push(action));
}

struct Picture {
    id: ViewId,
    frame: RwSignal<Option<Image>>,
}

impl View for Picture {
    fn id(&self) -> ViewId {
        self.id
    }

    fn paint(&mut self, cx: &mut PaintCx) {
        if let Some(img) = self.frame.get_untracked() {
            let hash = img.data.id().to_le_bytes();
            cx.draw_img(Img { img, hash: &hash }, self.id.get_content_rect());
        }
    }
}

struct Session {
    player: Player,
    frame: Option<Image>,
    size: Size,
}

#[derive(Clone, Copy)]
struct Panel {
    state: RwSignal<State>,
    actions: Actions,
    frame: RwSignal<Option<Image>>,
    picture: ViewId,
}

impl Session {
    fn config(&self) -> WindowConfig {
        let state = self.player.state();
        let mut config = WindowConfig::default()
            .title("VideoPlayer · floem")
            .size(self.size);
        if state.fullscreen {
            config = config.fullscreen(Fullscreen::Borderless(None));
        }
        if state.on_top {
            config = config.window_level(WindowLevel::AlwaysOnTop);
        }
        config
    }

    fn schedule(mut self, window: WindowId, panel: Panel) {
        exec_after(Duration::from_millis(33), move |_| {
            let old = self.player.state();
            let flags = (old.fullscreen, old.on_top);
            for action in panel.actions.try_update(std::mem::take).unwrap_or_default() {
                self.player.dispatch(action);
            }
            let size = panel.picture.layout_rect().size();
            if size.width > 0. && size.height > 0. {
                self.player.resize(size.width as u32, size.height as u32);
            }
            self.player.tick();
            match self.player.take_window_request() {
                Some(player_core::WindowRequest::Raise) => {
                    floem::action::focus_window();
                }
                Some(player_core::WindowRequest::Quit) => {
                    close_window(window);
                    return;
                }
                None => {}
            }
            if let Some(frame) = self.player.frame() {
                self.frame = Some(Image::new(
                    Blob::new(Arc::new(frame.rgba)),
                    Format::Rgba8,
                    frame.width,
                    frame.height,
                ));
                panel.frame.set(self.frame.clone());
                panel.picture.request_paint();
            }
            let state = self.player.state();
            // Floem 0.2 只允许在创建窗口时指定全屏与置顶，切换窗口时保留播放会话和最后一帧。
            if flags != (state.fullscreen, state.on_top) {
                if !flags.0
                    && let Some(bounds) = window.bounds_of_content_on_screen()
                {
                    self.size = bounds.size();
                }
                let config = self.config();
                new_window(move |id| self.view(id), Some(config));
                close_window(window);
                return;
            }
            panel.state.set(state.clone());
            self.schedule(window, panel);
        });
    }

    fn view(self, window: WindowId) -> impl IntoView {
        let panel = Panel {
            state: create_rw_signal(self.player.state().clone()),
            actions: create_rw_signal(Vec::new()),
            frame: create_rw_signal(self.frame.clone()),
            picture: ViewId::new(),
        };
        self.schedule(window, panel);
        let actions = panel.actions;
        let picture = Picture {
            id: panel.picture,
            frame: panel.frame,
        }
        .style(|s| {
            s.width_full()
                .flex_grow(1_f32)
                .height(0.)
                .background(Color::BLACK)
        })
        .on_click_stop(move |event| {
            if let Some(point) = event.point() {
                let rect = panel.picture.layout_rect();
                dispatch(
                    actions,
                    Action::Pointer(point.x / rect.width(), point.y / rect.height()),
                );
            }
        })
        .on_double_click_stop(move |_| dispatch(actions, Action::Fullscreen))
        .on_event_cont(EventListener::PointerMove, move |_| {
            dispatch(actions, Action::Motion)
        });
        v_stack((picture, controls(panel)))
            .style(|s| s.size_full().color(Color::WHITE).font_size(14.))
            .on_event_stop(EventListener::KeyDown, move |event| {
                if let Event::KeyDown(key) = event {
                    handle_key(actions, key);
                }
            })
            .on_event_stop(EventListener::DroppedFile, move |event| {
                if let Event::DroppedFile(drop) = event {
                    dispatch(actions, Action::Files(vec![drop.path.clone()]));
                }
            })
            .on_event_stop(EventListener::PointerWheel, move |event| {
                if let Event::PointerWheel(wheel) = event {
                    dispatch(actions, Action::Scroll(-wheel.delta.y));
                }
            })
    }
}

fn handle_key(actions: Actions, event: &KeyEvent) {
    let ctrl = event.modifiers.control() || event.modifiers.meta();
    let name = match &event.key.logical_key {
        Key::Character(s) => {
            if !ctrl {
                dispatch(actions, Action::Text(s.to_string()));
            }
            if s == " " {
                "Space".into()
            } else {
                s.to_uppercase()
            }
        }
        Key::Named(name) => format!("{name:?}").trim_start_matches("Arrow").to_owned(),
        _ => return,
    };
    let key = if ctrl {
        format!(
            "Ctrl+{}{name}",
            if event.modifiers.shift() {
                "Shift+"
            } else {
                ""
            }
        )
    } else {
        name
    };
    dispatch(actions, Action::Key(key));
}

fn controls(panel: Panel) -> impl IntoView {
    let Panel { state, actions, .. } = panel;
    let palette = move || state.with(|s| player_core::palette(&s.theme));
    let item = move |caption: &'static str, action: Action| {
        let primary = matches!(action, Action::Toggle);
        let label_action = action.clone();
        label(move || {
            state.with(|s| match label_action {
                Action::Toggle => if s.playing && !s.paused {
                    "暂停"
                } else {
                    "播放"
                }
                .to_string(),
                Action::Speed => s.rate.clone(),
                Action::Mute => format!("{}%", s.volume),
                Action::Fullscreen if s.fullscreen => "退出全屏".into(),
                _ => caption.to_string(),
            })
        })
        .style(move |s| {
            let (bg, fg, accent, hover) = palette();
            s.padding_horiz(9.)
                .padding_vert(7.)
                .border_radius(6.)
                .apply_if(primary, |s| s.background(rgb(accent)).color(rgb(bg)))
                .hover(|s| s.background(rgb(hover)).color(rgb(fg)))
        })
        .on_click_stop(move |_| dispatch(actions, action.clone()))
    };
    let seek = slider::slider(move || (state.with(|s| s.progress) * 100.).pct())
        .on_change_pct(move |v| dispatch(actions, Action::Seek(v.0 / 100.)))
        .slider_style(move |s| {
            s.accent_bar_color(rgb(palette().2))
                .handle_radius(6.)
                .bar_height(4.)
                .accent_bar_height(4.)
                .bar_color(Color::rgb8(86, 89, 92))
        })
        .style(|s| s.width_full().height(20.));
    let seek_id = seek.id();
    let seek = seek
        .on_event_cont(EventListener::PointerMove, move |event| {
            if let Some(point) = event.point() {
                dispatch(
                    actions,
                    Action::Hover(point.x / seek_id.layout_rect().width()),
                );
            }
        })
        .on_event_cont(EventListener::PointerLeave, move |_| {
            dispatch(actions, Action::Leave)
        });
    let transport = h_stack((
        item("打开", Action::Open),
        item("上一项", Action::Previous),
        item("−15", Action::Back),
        item("", Action::Toggle),
        item("+15", Action::Forward),
        item("下一项", Action::Next),
        item("停止", Action::Stop),
    ));
    let tools = h_stack((
        item("", Action::Mute),
        slider::slider(move || (state.with(|s| s.volume) as f64 / 1.5).pct())
            .on_change_pct(move |v| dispatch(actions, Action::Volume((v.0 * 1.5).round() as u32)))
            .slider_style(move |s| {
                s.accent_bar_color(rgb(palette().2))
                    .handle_radius(6.)
                    .bar_height(4.)
                    .accent_bar_height(4.)
            })
            .style(|s| s.width(85.).height(20.)),
        item("", Action::Speed),
        item("列表", Action::Playlist),
        item("更多", Action::Menu),
        item("全屏", Action::Fullscreen),
    ))
    .style(|s| s.items_center());
    let time = label(move || state.with(|s| s.time.clone())).style(|s| s.font_size(13.));
    let compact = create_rw_signal(false);
    v_stack((
        seek,
        h_stack((transport, time, tools)).style(move |s| {
            s.width_full()
                .items_center()
                .justify_between()
                .apply_if(compact.get(), |s| s.flex_col().gap(4.))
        }),
    ))
    .on_resize(move |rect| {
        let small = rect.width() < 900.;
        if compact.get_untracked() != small {
            compact.set(small);
        }
    })
    .style(move |s| {
        s.width_full()
            .padding_horiz(16.)
            .padding_vert(12.)
            .gap(8.)
            .background(rgb(palette().0))
            .color(rgb(palette().1))
            .apply_if(!state.with(|s| s.controls), |s| s.hide())
    })
}

fn main() {
    // Vger 将图片永久收入字形图集，视频的连续新帧很快会耗尽图集。
    // Tiny Skia 每次绘制后会释放过期图片。Floem 0.2 仅提供环境变量切换后端。
    // SAFETY: 此时仍处在单线程入口，尚未启动 GStreamer、桌面服务和 UI 线程。
    unsafe { std::env::set_var("FLOEM_FORCE_TINY_SKIA", "1") };

    let session = Session {
        player: Player::new("floem"),
        frame: None,
        size: Size::new(1000., 650.),
    };
    let config = session.config();
    Application::new()
        .window(move |window| session.view(window), Some(config))
        .run();
}
