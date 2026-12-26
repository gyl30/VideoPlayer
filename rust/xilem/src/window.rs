use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use masonry_winit::app::{AppDriver, DriverCtx, MasonryState, MasonryUserEvent, NewWindow};
use player_core::{Action, Control, ui::layout};
use xilem::{
    EventLoop, WindowId,
    masonry::{
        core::{ErasedAction, WidgetId},
        theme::default_property_set,
    },
    winit::{
        application::ApplicationHandler,
        event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent},
        event_loop::ActiveEventLoop,
        keyboard::{Key, ModifiersState, NamedKey},
        window::{Fullscreen, WindowLevel},
    },
};

// Xilem 0.4 在窗口层分发键盘与文件拖放事件。只传递动作，不在这里持有播放器。
#[derive(Default)]
pub struct WindowInput {
    pub actions: Vec<Action>,
    pub request: Option<player_core::WindowRequest>,
    pub controls: bool,
    pub fullscreen: bool,
    pub on_top: bool,
    width: f64,
    height: f64,
    scale: f64,
    cursor: (f64, f64),
    modifiers: ModifiersState,
    last_click: Option<(Instant, f64, f64)>,
    preview: bool,
    seeking: bool,
    hint: Option<Control>,
}

impl WindowInput {
    pub fn compact(&self) -> bool {
        self.width < self.scale * layout::COMPACT_WIDTH as f64
    }

    pub fn bar_height(&self) -> f64 {
        layout::BAR_HEIGHT as f64
    }

    pub fn picture_size(&self) -> (f64, f64) {
        let bar = if self.controls {
            self.bar_height() * self.scale
        } else {
            0.
        };
        (self.width.max(1.), (self.height - bar).max(1.))
    }

    fn handle(&mut self, event: &WindowEvent) {
        let (width, height) = self.picture_size();
        let seek_fraction = |x: f64| layout::seek_fraction(x / self.scale, width / self.scale);
        let action = match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
                let preview =
                    self.controls && position.y > height && position.y < height + self.scale * 38.;
                if preview {
                    self.actions.push(Action::Hover(seek_fraction(position.x)));
                } else if self.preview {
                    self.actions.push(Action::Leave);
                }
                self.preview = preview;
                let x = position.x / self.scale;
                let hint = if self.controls && position.y >= height + self.scale * 38. {
                    layout::positions((width / self.scale) as u32)
                        .find(|(c, start)| x >= *start as f64 && x < (*start + c.width()) as f64)
                        .map(|(c, _)| c)
                } else {
                    None
                };
                if hint != self.hint {
                    if let Some(c) = hint {
                        self.actions.push(Action::Hint(c));
                    }
                    self.hint = hint;
                }
                Action::Motion
            }
            WindowEvent::CursorLeft { .. } => Action::Leave,
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Left,
                ..
            } if self.seeking => {
                self.seeking = false;
                Action::Seek(seek_fraction(self.cursor.0))
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let (x, y) = self.cursor;
                if y >= height {
                    self.seeking = self.controls && y < height + self.scale * 38.;
                    return;
                }
                if self.last_click.take().is_some_and(|(time, px, py)| {
                    time.elapsed() < Duration::from_millis(350)
                        && (x - px).hypot(y - py) < 6. * self.scale
                }) {
                    Action::Fullscreen
                } else {
                    self.last_click = Some((Instant::now(), x, y));
                    Action::Pointer(x / width, y / height)
                }
            }
            WindowEvent::MouseWheel { delta, .. } => Action::Scroll(match delta {
                MouseScrollDelta::LineDelta(_, dy) => *dy as f64,
                MouseScrollDelta::PixelDelta(p) => p.y,
            }),
            WindowEvent::DroppedFile(path) => Action::Files(vec![path.clone()]),
            WindowEvent::ModifiersChanged(m) => {
                self.modifiers = m.state();
                return;
            }
            WindowEvent::KeyboardInput { event, .. } if event.state.is_pressed() => {
                let ctrl = self.modifiers.control_key() || self.modifiers.super_key();
                let key = match &event.logical_key {
                    Key::Character(s) => {
                        if !ctrl {
                            self.actions.push(Action::Text(s.to_string()));
                        }
                        s.to_uppercase()
                    }
                    Key::Named(NamedKey::Shift | NamedKey::Control | NamedKey::Alt) => return,
                    Key::Named(key) => format!("{key:?}").trim_start_matches("Arrow").to_owned(),
                    _ => return,
                };
                Action::Key(if ctrl {
                    format!(
                        "Ctrl+{}{key}",
                        if self.modifiers.shift_key() {
                            "Shift+"
                        } else {
                            ""
                        }
                    )
                } else if key == "Tab" && self.modifiers.shift_key() {
                    "Shift+Tab".into()
                } else {
                    key
                })
            }
            _ => return,
        };
        self.actions.push(action);
    }
}

struct Driver {
    input: Rc<RefCell<WindowInput>>,
    inner: Box<dyn AppDriver>,
    quit: bool,
    on_top: bool,
}

impl AppDriver for Driver {
    fn on_start(&mut self, state: &mut MasonryState<'_>) {
        self.inner.on_start(state);
    }

    fn on_action(
        &mut self,
        id: WindowId,
        ctx: &mut DriverCtx<'_, '_>,
        widget: WidgetId,
        action: ErasedAction,
    ) {
        self.inner.on_action(id, ctx, widget, action);
        let mut input = self.input.borrow_mut();
        match input.request.take() {
            Some(player_core::WindowRequest::Raise) => {
                let window = ctx.window(id).handle();
                window.set_minimized(false);
                window.focus_window();
            }
            Some(player_core::WindowRequest::Quit) => {
                self.quit = true;
                return;
            }
            None => {}
        }
        let window = ctx.window(id).handle();
        let size = window.inner_size();
        input.width = size.width as f64;
        input.height = size.height as f64;
        input.scale = window.scale_factor();
        if input.fullscreen != window.fullscreen().is_some() {
            window.set_fullscreen(input.fullscreen.then_some(Fullscreen::Borderless(None)));
        }
        if self.on_top != input.on_top {
            self.on_top = input.on_top;
            window.set_window_level(if self.on_top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            });
        }
    }

    fn on_close_requested(&mut self, id: WindowId, ctx: &mut DriverCtx<'_, '_>) {
        self.inner.on_close_requested(id, ctx);
    }
}

pub struct Desktop {
    masonry: MasonryState<'static>,
    driver: Driver,
}

impl Desktop {
    pub fn new(
        input: Rc<RefCell<WindowInput>>,
        inner: impl AppDriver + 'static,
        events: &EventLoop,
        windows: Vec<NewWindow>,
    ) -> Self {
        Self {
            masonry: MasonryState::new(events.create_proxy(), windows, default_property_set()),
            driver: Driver {
                input,
                inner: Box::new(inner),
                quit: false,
                on_top: false,
            },
        }
    }
}

impl ApplicationHandler<MasonryUserEvent> for Desktop {
    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        // Masonry 0.4 仅在处理窗口事件后检查 DriverCtx::exit。
        // 总线命令由定时任务触发，静止窗口可能一直没有下一次窗口事件。
        if self.driver.quit {
            events.exit();
        }
    }

    fn resumed(&mut self, events: &ActiveEventLoop) {
        self.masonry.handle_resumed(events, &mut self.driver);
    }

    fn suspended(&mut self, events: &ActiveEventLoop) {
        self.masonry.handle_suspended(events);
    }

    fn user_event(&mut self, events: &ActiveEventLoop, event: MasonryUserEvent) {
        self.masonry
            .handle_user_event(events, event, &mut self.driver);
    }

    fn window_event(
        &mut self,
        events: &ActiveEventLoop,
        id: xilem::winit::window::WindowId,
        event: WindowEvent,
    ) {
        self.driver.input.borrow_mut().handle(&event);
        if matches!(event, WindowEvent::KeyboardInput { .. }) {
            return;
        }
        self.masonry
            .handle_window_event(events, id, event, &mut self.driver);
    }
}
