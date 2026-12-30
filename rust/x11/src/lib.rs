//! X11 窗口位置、输入事件与浮动面板。
mod placement;
pub mod surface;
mod wheel;
pub use placement::{Placement, WindowTracker};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask},
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn activate(xid: u32) -> Result {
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

pub fn query_pointer_xid(xid: u32) -> Result<(i16, i16)> {
    thread_local! {
        static POINTER: std::cell::OnceCell<x11rb::rust_connection::RustConnection> = const {std::cell::OnceCell::new()};
    }
    POINTER.with(|cache| {
        if cache.get().is_none() {
            let (conn, _) = x11rb::connect(None)?;
            let _ = cache.set(conn);
        }
        let pos = cache.get().unwrap().query_pointer(xid)?.reply()?;
        Ok((pos.win_x, pos.win_y))
    })
}
