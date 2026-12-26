//! 通过 EWMH 为缺少窗口层级或全屏接口的工具包提供 X11 适配。
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask},
};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;

pub fn set_above(window: &impl HasWindowHandle, above: bool) -> Result {
    let xid = match window.window_handle()?.as_raw() {
        RawWindowHandle::Xcb(handle) => handle.window.get(),
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window)?,
        _ => return Err("当前窗口没有 X11 句柄".into()),
    };
    set_above_xid(xid, above)
}

pub fn set_above_xid(xid: u32, above: bool) -> Result {
    set_state(xid, b"_NET_WM_STATE_ABOVE", above)
}

pub fn set_fullscreen_xid(xid: u32, enabled: bool) -> Result {
    set_state(xid, b"_NET_WM_STATE_FULLSCREEN", enabled)
}

pub fn activate(xid: u32) -> Result {
    let (conn, screen) = x11rb::connect(None)?;
    let atom = conn
        .intern_atom(false, b"_NET_ACTIVE_WINDOW")?
        .reply()?
        .atom;
    let event = ClientMessageEvent::new(32, xid, atom, [1, 0, 0, 0, 0]);
    conn.send_event(
        false,
        conn.setup().roots[screen].root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    )?
    .check()?;
    Ok(())
}

fn set_state(xid: u32, name: &[u8], enabled: bool) -> Result {
    let (conn, screen) = x11rb::connect(None)?;
    let state = conn.intern_atom(false, b"_NET_WM_STATE")?.reply()?.atom;
    let property = conn.intern_atom(false, name)?.reply()?.atom;
    // EWMH 的首项 0 表示移除，1 表示添加。第四项 1 表示请求来自应用。
    let event = ClientMessageEvent::new(32, xid, state, [u32::from(enabled), property, 0, 1, 0]);
    conn.send_event(
        false,
        conn.setup().roots[screen].root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    )?
    .check()?;
    Ok(())
}
