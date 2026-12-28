//! 通过 EWMH 为缺少窗口层级或全屏接口的工具包提供 X11 适配。
mod placement;
pub mod surface;
mod wheel;
pub use placement::{Placement, WindowTracker};
pub mod xdnd;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::{
    connection::Connection,
    protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, PropMode},
    wrapper::ConnectionExt as _,
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn xid(window: &impl HasWindowHandle) -> Result<u32> {
    Ok(match window.window_handle()?.as_raw() {
        RawWindowHandle::Xcb(handle) => handle.window.get(),
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window)?,
        _ => return Err("当前窗口没有 X11 句柄".into()),
    })
}

pub fn set_above(window: &impl HasWindowHandle, above: bool) -> Result {
    set_above_xid(xid(window)?, above)
}

pub fn hide_decorations(window: &impl HasWindowHandle) -> Result {
    set_decorated_xid(xid(window)?, false)
}

pub fn set_above_xid(xid: u32, above: bool) -> Result {
    set_state(xid, b"_NET_WM_STATE_ABOVE", above)
}

pub fn set_modal_xid(dialog: u32, parent: u32) -> Result {
    let (conn, _) = x11rb::connect(None)?;
    conn.change_property32(
        PropMode::REPLACE,
        dialog,
        AtomEnum::WM_TRANSIENT_FOR,
        AtomEnum::WINDOW,
        &[parent],
    )?
    .check()?;
    set_state(dialog, b"_NET_WM_STATE_MODAL", true)
}

pub fn set_fullscreen_xid(xid: u32, enabled: bool) -> Result {
    set_state(xid, b"_NET_WM_STATE_FULLSCREEN", enabled)
}

/// Makepad 1.0 在创建窗口后没有修改标题的接口。
pub fn set_title_xid(xid: u32, title: &str) -> Result {
    let (conn, _) = x11rb::connect(None)?;
    let name = conn.intern_atom(false, b"_NET_WM_NAME")?.reply()?.atom;
    let utf8 = conn.intern_atom(false, b"UTF8_STRING")?.reply()?.atom;
    for property in [name, AtomEnum::WM_NAME.into()] {
        conn.change_property8(PropMode::REPLACE, xid, property, utf8, title.as_bytes())?
            .check()?;
    }
    Ok(())
}

/// 透明遮罩仅应用于指定窗口，恢复时重新继承父窗口的指针。
pub fn set_cursor_visible_xid(xid: u32, visible: bool) -> Result {
    use x11rb::protocol::xproto::{
        ChangeWindowAttributesAux, CoordMode, CreateGCAux, CursorWrapper, GcontextWrapper,
        PixmapWrapper, Point,
    };

    let (conn, _) = x11rb::connect(None)?;
    let cursor = if visible {
        None
    } else {
        let (mask, created) = PixmapWrapper::create_pixmap_and_get_cookie(&conn, 1, xid, 1, 1)?;
        created.check()?;
        let (gc, created) = GcontextWrapper::create_gc_and_get_cookie(
            &conn,
            mask.pixmap(),
            &CreateGCAux::new().foreground(0),
        )?;
        created.check()?;
        conn.poly_point(
            CoordMode::ORIGIN,
            mask.pixmap(),
            gc.gcontext(),
            &[Point { x: 0, y: 0 }],
        )?
        .check()?;
        let (cursor, created) = CursorWrapper::create_cursor_and_get_cookie(
            &conn,
            mask.pixmap(),
            mask.pixmap(),
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        )?;
        created.check()?;
        Some(cursor)
    };
    let id = cursor.as_ref().map_or(x11rb::NONE, CursorWrapper::cursor);
    conn.change_window_attributes(xid, &ChangeWindowAttributesAux::new().cursor(id))?
        .check()?;
    Ok(())
}

pub fn activate(xid: u32) -> Result {
    request_window_state(xid, b"_NET_ACTIVE_WINDOW", 1)
}

pub fn minimize_xid(xid: u32) -> Result {
    // ICCCM 的 IconicState 是 3，floem-winit 0.29 直接发送枚举序号 1。
    request_window_state(xid, b"WM_CHANGE_STATE", 3)
}

fn request_window_state(xid: u32, name: &[u8], value: u32) -> Result {
    let (conn, screen) = x11rb::connect(None)?;
    let atom = conn.intern_atom(false, name)?.reply()?.atom;
    let event = ClientMessageEvent::new(32, xid, atom, [value, 0, 0, 0, 0]);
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

pub enum WindowEvent {
    Focus(bool),
    MediaKey(&'static str),
}

pub struct WindowEvents {
    connection: x11rb::rust_connection::RustConnection,
    initial: Option<bool>,
    keys: Vec<(u8, &'static str)>,
}

impl WindowEvents {
    pub fn watch(window: &impl HasWindowHandle) -> Result<Self> {
        Self::watch_xid(xid(window)?)
    }

    pub fn watch_xid(xid: u32) -> Result<Self> {
        use x11rb::protocol::xproto::ChangeWindowAttributesAux;
        let (connection, _) = x11rb::connect(None)?;
        let events = ChangeWindowAttributesAux::new()
            .event_mask(EventMask::FOCUS_CHANGE | EventMask::KEY_PRESS);
        connection.change_window_attributes(xid, &events)?.check()?;
        let active = connection.get_input_focus()?.reply()?.focus == xid;
        Ok(Self {
            keys: media_keys(&connection)?,
            connection,
            initial: Some(active),
        })
    }

    pub fn poll(&mut self) -> Result<Option<WindowEvent>> {
        use x11rb::protocol::{
            Event,
            xproto::{KeyButMask as Mask, Mapping, NotifyMode},
        };
        if let Some(initial) = self.initial.take() {
            return Ok(Some(WindowEvent::Focus(initial)));
        }
        while let Some(event) = self.connection.poll_for_event()? {
            let (active, mode) = match event {
                Event::MappingNotify(e) if e.request == Mapping::KEYBOARD => {
                    self.keys = media_keys(&self.connection)?;
                    continue;
                }
                Event::KeyPress(e) => {
                    let modifiers =
                        Mask::SHIFT | Mask::CONTROL | Mask::MOD1 | Mask::MOD4 | Mask::MOD5;
                    if !e.state.intersects(modifiers)
                        && let Some((_, name)) =
                            self.keys.iter().find(|(code, _)| *code == e.detail)
                    {
                        return Ok(Some(WindowEvent::MediaKey(name)));
                    }
                    continue;
                }
                Event::FocusIn(e) => (true, e.mode),
                Event::FocusOut(e) => (false, e.mode),
                _ => continue,
            };
            if matches!(mode, NotifyMode::NORMAL | NotifyMode::WHILE_GRABBED) {
                return Ok(Some(WindowEvent::Focus(active)));
            }
        }
        Ok(None)
    }
}

fn media_keys(
    connection: &x11rb::rust_connection::RustConnection,
) -> Result<Vec<(u8, &'static str)>> {
    use xkeysym::key;
    let setup = connection.setup();
    let first = setup.min_keycode;
    let last = setup.max_keycode;
    let map = connection
        .get_keyboard_mapping(first, last - first + 1)?
        .reply()?;
    let mut keys = Vec::new();
    for (code, row) in (first..=last).zip(
        map.keysyms
            .chunks(usize::from(map.keysyms_per_keycode).max(1)),
    ) {
        let name = match row[0] {
            key::XF86_AudioPlay => "MediaPlay",
            key::XF86_AudioPause => "MediaPause",
            key::XF86_AudioStop => "MediaStop",
            key::XF86_AudioNext => "MediaTrackNext",
            key::XF86_AudioPrev => "MediaTrackPrevious",
            _ => continue,
        };
        keys.push((code, name));
    }
    Ok(keys)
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

pub fn set_decorated_xid(xid: u32, decorated: bool) -> Result {
    use x11rb::properties::WmSizeHints;
    let (conn, _) = x11rb::connect(None)?;
    let motif = conn.intern_atom(false, b"_MOTIF_WM_HINTS")?.reply()?.atom;
    let hints = conn.get_property(false, xid, motif, motif, 0, 5)?.reply()?;
    let mut values = [0u32; 5];
    if let Some(words) = hints.value32() {
        for (slot, value) in values.iter_mut().zip(words) {
            *slot = value;
        }
    }
    values[0] |= 1 << 1;
    values[2] = decorated.into();
    let mut size = WmSizeHints::get_normal_hints(&conn, xid)?
        .reply()?
        .unwrap_or_default();
    size.min_size = Some((500, 320));
    size.set_normal_hints(&conn, xid)?.check()?;
    conn.change_property32(PropMode::REPLACE, xid, motif, motif, &values)?
        .check()?;
    Ok(())
}
