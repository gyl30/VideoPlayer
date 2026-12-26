use std::{sync::Arc, time::Duration};

use floem::{
    Application, ViewId, WindowIdExt,
    action::exec_after,
    close_window,
    context::PaintCx,
    event::{Event, EventListener},
    keyboard::{Key, KeyEvent},
    kurbo::{Point, Size},
    new_window,
    peniko::{Blob, Format, Image},
    prelude::*,
    window::{Fullscreen, WindowConfig, WindowId, WindowLevel},
};
use floem_renderer::{Img, Renderer};
use player_core::{Action, Control, Player, State, ui};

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
    composing: RwSignal<bool>,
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
            // Floem 0.2 不暴露窗口句柄，按它使用的 floem-winit 0.29 的后端选择规则判断。
            #[cfg(target_os = "linux")]
            if self.player.state().on_top
                && std::env::var("WAYLAND_DISPLAY").is_ok_and(|name| !name.is_empty())
            {
                self.player.on_top_failed();
            }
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
            if panel
                .state
                .with_untracked(|old| old.editing != state.editing)
            {
                panel.composing.set(false);
                floem::action::set_ime_allowed(state.editing);
                if state.editing {
                    floem::action::set_ime_cursor_area(
                        Point::from(ui::layout::name_input_origin(size.width)),
                        Size::new(1., 32.),
                    );
                }
            }
            if panel.state.with_untracked(|old| old != state) {
                panel.state.set(state.clone());
            }
            self.schedule(window, panel);
        });
    }

    fn view(self, window: WindowId) -> impl IntoView {
        let panel = Panel {
            state: create_rw_signal(self.player.state().clone()),
            actions: create_rw_signal(Vec::new()),
            frame: create_rw_signal(self.frame.clone()),
            picture: ViewId::new(),
            composing: create_rw_signal(false),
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
            .on_event_stop(EventListener::ImePreedit, move |event| {
                if let Event::ImePreedit { text, .. } = event {
                    panel
                        .composing
                        .set(panel.state.with_untracked(|s| s.editing) && !text.is_empty());
                }
            })
            .on_event_stop(EventListener::ImeCommit, move |event| {
                panel.composing.set(false);
                if let Event::ImeCommit(text) = event {
                    dispatch(actions, Action::Text(text.clone()));
                }
            })
            .on_event_cont(EventListener::ImeDisabled, move |_| {
                panel.composing.set(false)
            })
            .on_event_cont(EventListener::WindowLostFocus, move |_| {
                panel.composing.set(false)
            })
            .on_event_stop(EventListener::KeyDown, move |event| {
                if let Event::KeyDown(key) = event
                    && !panel.composing.get_untracked()
                {
                    handle_key(actions, key, panel.state.with_untracked(|s| s.editing));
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

fn handle_key(actions: Actions, event: &KeyEvent, editing: bool) {
    let ctrl = event.modifiers.control() || event.modifiers.meta();
    if editing
        && !ctrl
        && let Some(text) = &event.key.text
        && !text.chars().any(char::is_control)
    {
        dispatch(actions, Action::Text(text.to_string()));
        return;
    }
    let name = match &event.key.logical_key {
        Key::Character(s) => {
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
    } else if event.modifiers.shift() && name == "Tab" {
        "Shift+Tab".into()
    } else {
        name
    };
    dispatch(actions, Action::Key(key));
}

fn controls(panel: Panel) -> impl IntoView {
    let Panel { state, actions, .. } = panel;
    let palette = move || state.with(|s| player_core::palette(&s.theme));
    let item = move |c: Control| {
        let icon = floem::reactive::create_memo(move |_| state.with(|s| c.icon(s)));
        let content = if c == Control::Speed {
            label(move || state.with(|s| s.rate.clone()))
                .style(|s| s.font_size(13.))
                .into_any()
        } else {
            floem::views::svg(icon.get_untracked().unwrap().svg())
                .update_value(move || icon.get().unwrap().svg())
                .style(move |s| s.size(22., 22.).color(rgb(icon.get().unwrap().color())))
                .into_any()
        };
        floem::views::tooltip(
            container(content)
                .style(move |style| {
                    state.with(|s| {
                        let colors = s.colors();
                        style
                            .width(c.width() as f64)
                            .height(36.)
                            .border_radius(6.)
                            .items_center()
                            .justify_center()
                            .apply_if(c.enabled(s), |s| {
                                s.cursor(floem::style::CursorStyle::Pointer)
                                    .hover(|s| s.background(rgb(colors.selected)))
                            })
                            .apply_if(c == Control::Toggle && c.enabled(s), |s| {
                                s.background(rgb(colors.accent))
                                    .hover(|s| s.background(rgb(colors.accent)))
                            })
                            .apply_if(s.focus == Some(c), |s| {
                                s.border(2.).border_color(rgb(colors.accent))
                            })
                    })
                })
                .on_click_stop(move |_| {
                    if state.with_untracked(|s| c.enabled(s)) {
                        dispatch(actions, c.into())
                    }
                }),
            move || label(move || state.with(|s| c.tooltip(s))).style(|s| s.padding(5.)),
        )
    };
    let seek = slider::slider(move || (state.with(|s| s.progress) * 100.).pct())
        .on_change_pct(move |v| {
            if state.with_untracked(|s| s.can_seek) {
                dispatch(actions, Action::Seek(v.0 / 100.))
            }
        })
        .slider_style(move |s| {
            s.accent_bar_color(rgb(palette().2))
                .handle_radius(6.)
                .bar_height(4.)
                .accent_bar_height(4.)
                .bar_color(Color::rgb8(86, 89, 92))
        })
        .style(|s| s.width(0.).flex_grow(1_f32).height(20.));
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
    let volume = slider::slider(move || (state.with(|s| s.volume) as f64 / 1.5).pct())
        .on_change_pct(move |v| dispatch(actions, Action::Volume((v.0 * 1.5).round() as u32)))
        .slider_style(move |s| {
            s.accent_bar_color(rgb(palette().2))
                .handle_radius(6.)
                .bar_height(4.)
                .accent_bar_height(4.)
        })
        .style(move |s| {
            s.width(88.)
                .height(20.)
                .apply_if(state.with(|s| s.compact), |s| s.hide())
        });
    let [stop, speed, mute] = ui::TOOLS.map(item);
    let [previous, back, play, forward, next] = ui::TRANSPORT.map(item);
    let [open, playlist, menu, fullscreen] = ui::WINDOW.map(item);
    let left = h_stack((stop, speed, mute, volume))
        .style(|s| s.items_center().gap(2.).width(0.).flex_grow(1_f32));
    let center = h_stack((previous, back, play, forward, next)).style(|s| s.gap(2.));
    let right = h_stack((open, playlist, menu, fullscreen))
        .style(|s| s.gap(2.).width(0.).flex_grow(1_f32).justify_end());
    let clock = move |end: bool| {
        label(move || {
            state.with(|s| {
                let (start, duration) = s.times();
                if end { duration } else { start }.to_string()
            })
        })
        .style(|s| s.width(72.).padding_left(10.).font_size(12.))
    };
    v_stack((
        h_stack((clock(false), seek, clock(true)))
            .style(|s| s.width_full().height(38.).items_center()),
        h_stack((left, center, right)).style(|s| s.width_full().items_center()),
    ))
    .style(move |s| {
        s.width_full()
            .height(ui::layout::BAR_HEIGHT as f64)
            .padding_horiz(12.)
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
