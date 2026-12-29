#[path = "../../winit_input.rs"]
mod winit_input;
use std::{cell::RefCell, rc::Rc};
pub use winit_input::Viewport;
use winit_input::chrome::Drag;
use xilem::winit;

use masonry_winit::app::{AppDriver, DriverCtx, MasonryState, MasonryUserEvent, NewWindow};
use player_core::{Player, ui::layout};
use xilem::{
    EventLoop, WindowId,
    masonry::{
        core::{ErasedAction, WidgetId},
        theme::default_property_set,
    },
    winit::{
        application::ApplicationHandler,
        dpi::PhysicalSize,
        event::WindowEvent,
        event_loop::ActiveEventLoop,
        window::{Fullscreen, WindowLevel},
    },
};

// 同批按键可能先打开编辑器再输入文字，必须在分发时按顺序读取编辑状态。
#[derive(Default)]
pub struct WindowInput {
    pending: Vec<WindowEvent>,
    pub request: Option<player_core::WindowRequest>,
    pub viewport: Viewport,
    pub title: String,
    pub on_top: bool,
    pub(super) scale: f64,
    pub editing: bool,
    pub intercept_close: bool,
    pub wayland: bool,
    pub xid: Option<u32>,
    pub events: winit_input::Input,
}

impl WindowInput {
    pub fn compact(&self) -> bool {
        self.viewport.width < layout::COMPACT_WIDTH as f64
    }

    pub fn dispatch(&mut self, player: &mut Player) {
        for event in self.pending.drain(..) {
            if matches!(event, WindowEvent::CloseRequested) {
                player.handle_close_request();
            } else {
                self.events
                    .handle(&event, self.viewport, self.scale.max(1.), player);
            }
        }
        if let Some(action) = self.events.dropped.take() {
            player.dispatch(action);
        }
    }
}

struct Driver {
    input: Rc<RefCell<WindowInput>>,
    inner: Box<dyn AppDriver>,
    quit: bool,
    title: String,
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
        if let Some(drag) = action.downcast_ref::<Drag>() {
            drag.start(ctx.window(id).handle());
            return;
        }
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
        let editing = input.editing;
        let view = input.viewport;
        if input.events.sync(window, editing, view) {
            self.quit = true;
            return;
        }
        input.xid = player_core::x11_id(window);
        input.wayland = player_core::is_wayland(window);
        input.scale = window.scale_factor();
        let size = window.inner_size().to_logical::<f64>(input.scale);
        input.viewport.width = size.width;
        input.viewport.height = size.height;
        if self.title != input.title {
            window.set_title(&input.title);
            self.title.clone_from(&input.title);
        }
        if input.viewport.fullscreen != window.fullscreen().is_some() {
            window.set_fullscreen(
                input
                    .viewport
                    .fullscreen
                    .then_some(Fullscreen::Borderless(None)),
            );
        }
        if !input.wayland && self.on_top != input.on_top {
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
    root: (WindowId, WidgetId),
    presented: Option<PhysicalSize<u32>>,
    pending_size: Option<PhysicalSize<u32>>,
}

impl Desktop {
    pub fn new(
        input: Rc<RefCell<WindowInput>>,
        inner: impl AppDriver + 'static,
        events: &EventLoop,
        windows: Vec<NewWindow>,
    ) -> Self {
        #[cfg(target_os = "linux")]
        copypasta::ClipboardContext::prepare(events.owned_display_handle());
        Self {
            root: (windows[0].id, windows[0].root_widget.id()),
            presented: None,
            pending_size: None,
            masonry: MasonryState::new(events.create_proxy(), windows, default_property_set()),
            driver: Driver {
                input,
                inner: Box::new(inner),
                quit: false,
                title: String::new(),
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
        self.presented = None;
        self.pending_size = None;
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
        match event {
            WindowEvent::Resized(size) => {
                if let Some(previous) = self.pending_size.replace(size)
                    && previous != size
                    && self.presented == Some(size)
                    && self.driver.input.borrow().xid.is_some()
                {
                    // X11 连续缩放后回到原尺寸，Masonry 0.4 跳过重配，旧交换链已失效。
                    self.masonry.handle_suspended(events);
                    self.masonry.handle_resumed(events, &mut self.driver);
                }
            }
            WindowEvent::RedrawRequested => {
                self.presented = self.pending_size.take().or(self.presented);
            }
            _ => {}
        }
        let (captured, drag) = {
            let mut input = self.driver.input.borrow_mut();
            let view = input.viewport;
            let scale = input.scale.max(1.);
            let chrome = &mut input.events.chrome;
            (chrome.handle(&event, view, scale), chrome.take_drag())
        };
        if let Some(drag) = drag {
            let action = MasonryUserEvent::Action(self.root.0, Box::new(drag), self.root.1);
            self.masonry
                .handle_user_event(events, action, &mut self.driver);
        }
        match event {
            _ if captured => {}
            WindowEvent::CloseRequested if self.driver.input.borrow().intercept_close => {
                self.driver.input.borrow_mut().pending.push(event);
                return;
            }
            WindowEvent::KeyboardInput { .. } => {
                self.driver.input.borrow_mut().pending.push(event);
                return;
            }
            WindowEvent::DroppedFile(_)
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::Touch(_)
            | WindowEvent::ModifiersChanged(_)
            | WindowEvent::Ime(_)
            | WindowEvent::Focused(false) => {
                self.driver.input.borrow_mut().pending.push(event.clone());
            }
            _ => {}
        }
        self.masonry
            .handle_window_event(events, id, event, &mut self.driver);
    }
}
