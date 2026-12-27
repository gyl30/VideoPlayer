use super::{
    Actions, Cell, Event, EventListener, Input, Picture, Point, Rc, Size, SurfaceEvent, ViewId,
    WindowConfig, WindowId, WindowIdExt, close_window, enqueue, image, new_window,
};
use floem::reactive::Scope;
use floem::{action, peniko::Image, prelude::*};
use player_core::{Action, Frame};

pub(super) struct Dialog {
    scope: Scope,
    id: Rc<Cell<Option<WindowId>>>,
    picture: ViewId,
    frame: RwSignal<Option<Image>>,
}

impl Dialog {
    pub(super) fn open(parent: WindowId, actions: Actions, first: Frame, title: u32) -> Self {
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
        let id = Rc::new(Cell::new(None));
        let current = id.clone();
        let scope = Scope::current().create_child();
        let frame = scope.create_rw_signal(Some(image(first)));
        let picture = ViewId::new();
        new_window(
            move |window| {
                current.set(Some(window));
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
                            if e.pos.y < f64::from(title) && e.pos.x < size.width - 44. {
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
                        if current.take().is_some() {
                            send(Action::Key("Escape".into()));
                        }
                    })
            },
            Some(config),
        );
        Self {
            scope,
            id,
            frame,
            picture,
        }
    }

    #[cfg(target_os = "linux")]
    pub(super) fn window(&self) -> Option<WindowId> {
        self.id.get()
    }

    pub(super) fn refresh(&self, frame: Frame) {
        self.frame.set(Some(image(frame)));
        self.picture.request_paint();
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            close_window(id);
        }
        self.scope.dispose();
    }
}
