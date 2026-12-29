//! Makepad 1.0 的 X11 后端在每次 Paint 后都会继续 Poll，空闲时也如此。
use makepad_widgets::makepad_platform::os::{
    cx_native::EventFlow,
    linux::x11::{
        x11_sys,
        xlib_app::{XlibApp, get_xlib_app_global},
        xlib_event::XlibEvent,
    },
};
use rustix::event::{PollFd, PollFlags, poll};
use std::{
    cell::Cell,
    os::fd::BorrowedFd,
    rc::Rc,
    time::{Duration, Instant},
};

// 与 Makepad 的 UI 信号检查间隔一致。其它线程的通知不会写入 X11 连接。
const SIGNAL_INTERVAL: Duration = Duration::from_millis(8);

#[derive(Default)]
pub struct IdleWait {
    refresh: Rc<Cell<Option<Instant>>>,
}

impl IdleWait {
    // Startup 时 Xlib 已完成初始化，尚未进入主循环。
    pub fn install(&self) {
        let app = get_xlib_app_global();
        let Some(mut dispatch) = app.event_callback.take() else {
            return;
        };
        let refresh = self.refresh.clone();
        app.event_callback = Some(Box::new(move |app, event| {
            let paint = matches!(event, XlibEvent::Paint);
            let flow = dispatch(app, event);
            if paint
                && flow == EventFlow::Poll
                && let Some(deadline) = refresh.get()
            {
                wait_for_input(app, deadline);
            }
            flow
        }));
    }

    pub fn refresh_at(&self, deadline: Instant) {
        self.refresh.set(Some(deadline));
    }
}

fn wait_for_input(app: &XlibApp, deadline: Instant) {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() || app.display.is_null() {
        return;
    }
    // Xlib 可能已把事件读到本地队列。显示连接由主线程持有，在回调返回前保持有效。
    if unsafe { x11_sys::XPending(app.display) } != 0 {
        return;
    }
    // Makepad 的 select 还监听 stdin，重定向到 /dev/null 时会一直就绪。
    let fd = unsafe { BorrowedFd::borrow_raw(app.display_fd) };
    let mut fds = [PollFd::new(&fd, PollFlags::IN)];
    let timeout = remaining.min(SIGNAL_INTERVAL).try_into().unwrap();
    let _ = poll(&mut fds, Some(&timeout));
}
