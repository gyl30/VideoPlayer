// Makepad 1.0 收到 WM_PROTOCOLS 就销毁窗口，不发送 WindowCloseRequested。
// 在它唯一的 Xlib 连接上保留原转换器，只在帮助或全屏打开时拦截主窗口的关闭请求。
use makepad_widgets::makepad_platform::os::linux::x11::xlib_app::get_xlib_app_global;
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, AtomicU32, Ordering},
};
use x11::xlib::{self, Atom, Bool, Display, XEvent, xEvent};

struct Protocols {
    convert: unsafe extern "C" fn(*mut Display, *mut XEvent, *mut xEvent) -> Bool,
    protocols: Atom,
    delete: Atom,
}

static PROTOCOLS: OnceLock<Option<Protocols>> = OnceLock::new();
static TARGET: AtomicU32 = AtomicU32::new(0);
static REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn intercept(enabled: bool) {
    if (TARGET.load(Ordering::Acquire) != 0) == enabled {
        return;
    }
    if enabled {
        let Some(window) = super::main_xid() else {
            return;
        };
        PROTOCOLS.get_or_init(|| {
            let app = get_xlib_app_global();
            let display = app.display.cast();
            // 此时窗口已经创建。连接由 Makepad 管理，回调不持有应用对象或显示指针。
            let previous =
                unsafe { xlib::XESetWireToEvent(display, xlib::ClientMessage, Some(convert)) };
            let Some(convert) = previous else {
                unsafe { xlib::XESetWireToEvent(display, xlib::ClientMessage, None) };
                eprintln!("Xlib 未提供窗口消息转换器");
                return None;
            };
            Some(Protocols {
                convert,
                protocols: app.atoms.wm_protocols,
                delete: app.atoms.wm_delete_window,
            })
        });
        TARGET.store(window, Ordering::Release);
    } else {
        TARGET.store(0, Ordering::Release);
    }
}

pub fn take_request() -> bool {
    REQUESTED.swap(false, Ordering::AcqRel)
}

unsafe extern "C" fn convert(display: *mut Display, event: *mut XEvent, wire: *mut xEvent) -> Bool {
    let Some(Some(handler)) = PROTOCOLS.get() else {
        return xlib::False;
    };
    // Xlib 在调用期间提供有效缓冲区。原转换器成功后才读取 ClientMessage。
    let ok = unsafe { (handler.convert)(display, event, wire) };
    let window = TARGET.load(Ordering::Acquire);
    if ok == xlib::False || window == 0 {
        return ok;
    }
    let message = unsafe { &(*event).client_message };
    if message.window == xlib::Window::from(window)
        && message.message_type == handler.protocols
        && message.format == 32
        && message.data.get_long(0) as Atom == handler.delete
    {
        REQUESTED.store(true, Ordering::Release);
        return xlib::False;
    }
    ok
}
