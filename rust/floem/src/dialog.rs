use super::{
    Actions, Cell, Event, EventListener, Input, Picture, Point, Rc, Size, SurfaceEvent, ViewId,
    WindowConfig, WindowId, WindowIdExt, close_window, enqueue, image, new_window,
};
use floem::{action, peniko::Image, prelude::*};
use player_core::{Action, Frame};

#[derive(Clone, Copy)]
struct OpenWindow {
    id: WindowId,
    picture: ViewId,
    frame: RwSignal<Option<Image>>,
}

pub(super) struct Dialog {
    window: Rc<Cell<Option<OpenWindow>>>,
}

impl Dialog {
    pub(super) fn open(
        parent: WindowId,
        actions: Actions,
        first: Frame,
        title: super::ui::title::Layout,
    ) -> Self {
        let size = Size::new(first.width.into(), first.height.into());
        let mut config = WindowConfig::default()
            .title("快捷键说明")
            .show_titlebar(false)
            .resizable(false)
            .size(size);
        if let Some(rect) = parent.bounds_of_content_on_screen() {
            let center = rect.center();
            config = config.position(Point::new(
                center.x - size.width / 2.,
                center.y - size.height / 2.,
            ));
        }
        let handle = Rc::new(Cell::new(None));
        let current = Rc::downgrade(&handle);
        new_window(
            move |window| {
                // close_window 异步执行。让子窗口持有帧信号，直至最后一次重绘完成。
                let frame = create_rw_signal(Some(image(first)));
                let picture = ViewId::new();
                if let Some(handle) = current.upgrade() {
                    handle.set(Some(OpenWindow {
                        id: window,
                        picture,
                        frame,
                    }));
                } else {
                    close_window(window);
                }
                #[cfg(target_os = "linux")]
                if let (Some(child), Some(owner)) = (super::xid(window), super::xid(parent)) {
                    enqueue(actions, Input::DialogOpened(child));
                    if let Err(error) = player_x11::set_modal_xid(child, owner) {
                        eprintln!("设置帮助窗口所属窗口失败 {error}");
                    }
                }
                let send = move |a| enqueue(actions, Input::Dialog(a));
                let pos = move |p: Point| (p.x / size.width, p.y / size.height);
                Picture { id: picture, frame }
                    .style(|s| s.size_full())
                    .on_event_stop(EventListener::PointerDown, move |event| {
                        if let Event::PointerDown(e) = event
                            && e.button.is_primary()
                        {
                            if e.pos.y < f64::from(title.height)
                                && !title.dialog_close(size.width).contains(&e.pos.x)
                            {
                                action::drag_window();
                            } else {
                                let (x, y) = pos(e.pos);
                                send(Action::Surface(SurfaceEvent::Down, x, y));
                                send(Action::Pointer(x, y));
                            }
                        }
                    })
                    .on_event_stop(EventListener::PointerMove, move |event| {
                        if let Some(p) = event.point() {
                            let (x, y) = pos(p);
                            send(Action::Surface(SurfaceEvent::Move, x, y));
                        }
                    })
                    .on_event_stop(EventListener::PointerUp, move |_| {
                        send(Action::Surface(SurfaceEvent::Up, 0., 0.))
                    })
                    .on_event_stop(EventListener::PointerWheel, move |event| {
                        if let Event::PointerWheel(wheel) = event {
                            send(Action::Scroll(-wheel.delta.y));
                        }
                    })
                    .on_event_stop(EventListener::KeyDown, move |event| {
                        if let Event::KeyDown(key) = event {
                            enqueue(actions, Input::Key(key.clone()));
                        }
                    })
                    .on_event_cont(EventListener::WindowClosed, move |_| {
                        if current
                            .upgrade()
                            .is_some_and(|handle| handle.take().is_some())
                        {
                            send(Action::Key("Escape".into()));
                        }
                    })
            },
            Some(config),
        );
        Self { window: handle }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn window(&self) -> Option<WindowId> {
        self.window.get().map(|window| window.id)
    }

    pub(super) fn refresh(&self, frame: Frame) {
        if let Some(window) = self.window.get() {
            window.frame.set(Some(image(frame)));
            window.picture.request_paint();
        }
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        if let Some(window) = self.window.take() {
            close_window(window.id);
        }
    }
}
