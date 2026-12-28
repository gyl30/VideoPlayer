use super::Result;
use x11rb::{
    connection::Connection,
    image::{BitsPerPixel, Image, ImageOrder, ScanlinePad},
    properties::{WmSizeHints, WmSizeHintsSpecification},
    protocol::{Event, xproto::*},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};
use xkeysym::key;

pub enum Input {
    Key(&'static str),
    Text(String),
    Scroll(f64),
    Move(i16, i16),
    Press(i16, i16),
    Release(i16, i16),
    Leave,
}

enum Placement<'a> {
    Dialog(&'a str),
    Toolbar {
        left: u16,
        bottom: u16,
        viewport: u16,
    },
}

pub struct Surface {
    conn: RustConnection,
    id: Window,
    pixmap: Pixmap,
    gc: Gcontext,
    size: (u16, u16),
    close_message: Option<(Atom, Atom)>,
    parent: Window,
    origin: (i16, i16),
    parent_size: (u16, u16),
    position: (i16, i16),
    cursor: u16,
}

impl Surface {
    pub fn dialog(parent: Window, title: &str) -> Result<Self> {
        Self::create(parent, Placement::Dialog(title), 1, 1)
    }

    pub fn toolbar_popup(
        parent: Window,
        left: u16,
        bottom: u16,
        viewport: u16,
        width: u16,
        height: u16,
    ) -> Result<Self> {
        Self::create(
            parent,
            Placement::Toolbar {
                left,
                bottom,
                viewport,
            },
            width,
            height,
        )
    }

    fn create(parent: Window, placement: Placement<'_>, width: u16, height: u16) -> Result<Self> {
        let (conn, _) = x11rb::connect(None)?;
        let parent_rect = conn.get_geometry(parent)?.reply()?;
        let root = parent_rect.root;
        let screen = conn
            .setup()
            .roots
            .iter()
            .find(|s| s.root == root)
            .ok_or("找不到父窗口所在屏幕")?;
        if screen.root_depth != 24 {
            return Err("独立窗口需要 24 位真彩色屏幕".into());
        }
        let mut origin = (0, 0);
        let (owner, x, y) = match placement {
            Placement::Dialog(_) => {
                let pos = conn.translate_coordinates(parent, root, 0, 0)?.reply()?;
                origin = (pos.dst_x, pos.dst_y);
                // 有些窗口管理器移动外框时不向客户窗口发送 ConfigureNotify。
                let mut ancestor = parent;
                while ancestor != root {
                    conn.change_window_attributes(
                        ancestor,
                        &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
                    )?
                    .check()?;
                    ancestor = conn.query_tree(ancestor)?.reply()?.parent;
                }
                (root, pos.dst_x, pos.dst_y)
            }
            Placement::Toolbar {
                left,
                bottom,
                viewport,
            } => {
                let margin = parent_rect
                    .width
                    .checked_sub(viewport)
                    .ok_or("画面宽度超出窗口")?
                    / 2;
                if margin > 8 {
                    return Err("缩放后的窗口使用画面内菜单".into());
                }
                let x = left.checked_add(margin).ok_or("无效位置")?.try_into()?;
                let y = i32::from(parent_rect.height)
                    - i32::from(bottom)
                    - i32::from(margin)
                    - i32::from(height);
                if y >= 0 {
                    (parent, x, y.try_into()?)
                } else {
                    let origin = conn.translate_coordinates(parent, root, x, 0)?.reply()?;
                    let bounds = conn.get_geometry(root)?.reply()?;
                    let top = i32::from(origin.dst_y) + y;
                    let limit = bounds
                        .height
                        .checked_sub(height)
                        .ok_or("菜单高度超出屏幕")?;
                    conn.change_window_attributes(
                        parent,
                        &ChangeWindowAttributesAux::new()
                            .event_mask(EventMask::STRUCTURE_NOTIFY | EventMask::FOCUS_CHANGE),
                    )?
                    .check()?;
                    (root, origin.dst_x, top.clamp(0, limit.into()).try_into()?)
                }
            }
        };
        let id = conn.generate_id()?;
        let gc = conn.generate_id()?;
        let pixmap = conn.generate_id()?;
        conn.create_pixmap(24, pixmap, root, width, height)?
            .check()?;
        conn.create_gc(gc, pixmap, &CreateGCAux::new())?.check()?;
        let events = EventMask::KEY_PRESS
            | EventMask::POINTER_MOTION
            | EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::LEAVE_WINDOW
            | EventMask::STRUCTURE_NOTIFY;
        conn.create_window(
            24,
            id,
            owner,
            x,
            y,
            width,
            height,
            0,
            WindowClass::INPUT_OUTPUT,
            screen.root_visual,
            &CreateWindowAux::new()
                .override_redirect(u32::from(
                    owner == root && matches!(placement, Placement::Toolbar { .. }),
                ))
                .colormap(screen.default_colormap)
                .border_pixel(0)
                .background_pixmap(pixmap)
                .event_mask(events),
        )?
        .check()?;
        let close_message = if let Placement::Dialog(title) = placement {
            let atom =
                |name: &[u8]| -> Result<Atom> { Ok(conn.intern_atom(false, name)?.reply()?.atom) };
            let protocols = atom(b"WM_PROTOCOLS")?;
            let delete = atom(b"WM_DELETE_WINDOW")?;
            let motif = atom(b"_MOTIF_WM_HINTS")?;
            let set = |prop: Atom, ty: Atom, data: &[u32]| -> Result<()> {
                conn.change_property32(PropMode::REPLACE, id, prop, ty, data)?
                    .check()?;
                Ok(())
            };
            set(motif, motif, &[2, 0, 0, 0, 0])?;
            set(protocols, AtomEnum::ATOM.into(), &[delete])?;
            set(
                AtomEnum::WM_TRANSIENT_FOR.into(),
                AtomEnum::WINDOW.into(),
                &[parent],
            )?;
            set(
                atom(b"_NET_WM_WINDOW_TYPE")?,
                AtomEnum::ATOM.into(),
                &[atom(b"_NET_WM_WINDOW_TYPE_DIALOG")?],
            )?;
            set(
                atom(b"_NET_WM_STATE")?,
                AtomEnum::ATOM.into(),
                &[atom(b"_NET_WM_STATE_MODAL")?],
            )?;
            let utf8 = atom(b"UTF8_STRING")?;
            for name in [AtomEnum::WM_NAME.into(), atom(b"_NET_WM_NAME")?] {
                conn.change_property8(PropMode::REPLACE, id, name, utf8, title.as_bytes())?
                    .check()?;
            }
            set(
                atom(b"_NET_WM_PID")?,
                AtomEnum::CARDINAL.into(),
                &[std::process::id()],
            )?;
            let mut hints = WmSizeHints::new();
            hints.position = Some((
                WmSizeHintsSpecification::ProgramSpecified,
                x.into(),
                y.into(),
            ));
            hints.set_normal_hints(&conn, id)?.check()?;
            Some((protocols, delete))
        } else {
            None
        };
        Ok(Self {
            conn,
            id,
            pixmap,
            gc,
            size: (width, height),
            close_message,
            parent,
            origin,
            parent_size: (parent_rect.width, parent_rect.height),
            position: (x, y),
            cursor: 0,
        })
    }

    pub fn paint(&self, bgra: &[u8]) -> Result<()> {
        let (width, height) = self.size;
        let image = Image::new(
            width,
            height,
            ScanlinePad::Pad32,
            24,
            BitsPerPixel::B32,
            ImageOrder::LsbFirst,
            bgra.into(),
        )?;
        image.put(&self.conn, self.pixmap, self.gc, 0, 0)?;
        self.conn.clear_area(false, self.id, 0, 0, 0, 0)?;
        self.conn.flush()?;
        Ok(())
    }

    pub fn show(&self) -> Result<()> {
        self.conn.map_window(self.id)?.check()?;
        if self.close_message.is_some() {
            super::activate(self.id)?;
        }
        Ok(())
    }

    pub fn parent_size(&self) -> (u16, u16) {
        self.parent_size
    }

    /// 所有位置都相对播放器客户区。仅改变大小时重建后备图像。
    pub fn place(&mut self, x: i16, y: i16, width: u16, height: u16) -> Result<()> {
        let left = self.origin.0.saturating_add(x);
        let top = self.origin.1.saturating_add(y);
        if self.position == (left, top) && self.size == (width, height) {
            return Ok(());
        }
        if self.size != (width, height) {
            let pixmap = self.conn.generate_id()?;
            self.conn
                .create_pixmap(24, pixmap, self.id, width, height)?
                .check()?;
            self.conn
                .change_window_attributes(
                    self.id,
                    &ChangeWindowAttributesAux::new().background_pixmap(pixmap),
                )?
                .check()?;
            self.conn.free_pixmap(self.pixmap)?;
            self.pixmap = pixmap;
            self.size = (width, height);
        }
        self.conn.configure_window(
            self.id,
            &ConfigureWindowAux::new()
                .x(i32::from(left))
                .y(i32::from(top))
                .width(u32::from(width))
                .height(u32::from(height)),
        )?;
        self.position = (left, top);
        self.conn.flush()?;
        Ok(())
    }

    pub fn dialog_cursor(&mut self, edges: (i8, i8), text: bool) -> Result<()> {
        // X11 cursorfont.h 的双向箭头、角与文字光标。系统缺少字体时保留原光标。
        let glyph = match edges {
            (0, 0) if text => 152,
            (0, 0) => 0,
            (0, _) => 116,
            (_, 0) => 108,
            (-1, -1) => 134,
            (1, -1) => 136,
            (-1, 1) => 12,
            _ => 14,
        };
        if self.cursor == glyph {
            return Ok(());
        }
        self.cursor = glyph;
        let cursor = if glyph == 0 {
            x11rb::NONE
        } else {
            let id = self.conn.generate_id()?;
            let font = self.conn.generate_id()?;
            if self.conn.open_font(font, b"cursor")?.check().is_err() {
                return Ok(());
            }
            self.conn.create_glyph_cursor(
                id,
                font,
                font,
                glyph,
                glyph + 1,
                0,
                0,
                0,
                65535,
                65535,
                65535,
            )?;
            self.conn.close_font(font)?;
            id
        };
        self.conn
            .change_window_attributes(self.id, &ChangeWindowAttributesAux::new().cursor(cursor))?;
        if cursor != x11rb::NONE {
            self.conn.free_cursor(cursor)?;
        }
        self.conn.flush()?;
        Ok(())
    }

    pub fn poll(&mut self) -> Result<Vec<Input>> {
        let mut inputs = Vec::new();
        for _ in 0..256 {
            let Some(event) = self.conn.poll_for_event()? else {
                break;
            };
            match event {
                Event::KeyPress(e) => {
                    let keys = self.conn.get_keyboard_mapping(e.detail, 1)?.reply()?;
                    let Some(&symbol) = keys.keysyms.first() else {
                        continue;
                    };
                    if e.state.contains(KeyButMask::CONTROL) {
                        inputs.push(Input::Key(match symbol {
                            key::a => "ctrl+a",
                            key::f => "ctrl+f",
                            key::minus | key::KP_Subtract => "ctrl+-",
                            key::equal | key::plus | key::KP_Add => "ctrl++",
                            key::_0 | key::KP_0 => "ctrl+0",
                            key::v => {
                                let atom = |name: &[u8]| {
                                    Ok::<_, Box<dyn std::error::Error>>(
                                        self.conn.intern_atom(false, name)?.reply()?.atom,
                                    )
                                };
                                self.conn.convert_selection(
                                    self.id,
                                    atom(b"CLIPBOARD")?,
                                    atom(b"UTF8_STRING")?,
                                    AtomEnum::PRIMARY,
                                    e.time,
                                )?;
                                continue;
                            }
                            _ => continue,
                        }));
                        continue;
                    }
                    inputs.push(Input::Key(match symbol {
                        key::BackSpace => "backspace",
                        key::Delete => "delete",
                        key::Left => "left",
                        key::Right => "right",
                        key::Escape => "escape",
                        key::Home => "home",
                        key::End => "end",
                        key::Up => "up",
                        key::Down => "down",
                        key::Page_Up => "pageup",
                        key::Page_Down => "pagedown",
                        key::Tab if e.state.contains(KeyButMask::SHIFT) => "shift+tab",
                        key::Tab => "tab",
                        _ => {
                            let shift = e.state.contains(KeyButMask::SHIFT);
                            let shifted = keys.keysyms.get(1).copied().filter(|s| *s != 0);
                            let symbol = if shift {
                                shifted.unwrap_or(symbol)
                            } else {
                                symbol
                            };
                            if let Some(c) = xkeysym::Keysym::new(symbol)
                                .key_char()
                                .filter(|c| !c.is_control())
                            {
                                inputs.push(Input::Text(c.to_string()));
                            }
                            continue;
                        }
                    }));
                }
                Event::SelectionNotify(e) if e.property == AtomEnum::PRIMARY.into() => {
                    let reply = self
                        .conn
                        .get_property(true, self.id, e.property, e.target, 0, 32768)?
                        .reply()?;
                    if let Ok(text) = String::from_utf8(reply.value) {
                        inputs.push(Input::Text(text));
                    }
                }
                Event::ButtonPress(e) => match e.detail {
                    1 => inputs.push(Input::Press(e.event_x, e.event_y)),
                    4 => inputs.push(Input::Scroll(1.)),
                    5 => inputs.push(Input::Scroll(-1.)),
                    _ => {}
                },
                Event::MotionNotify(e) => inputs.push(Input::Move(e.event_x, e.event_y)),
                Event::ButtonRelease(e) if e.detail == 1 => {
                    inputs.push(Input::Release(e.event_x, e.event_y));
                }
                Event::LeaveNotify(e) if !e.state.contains(KeyButMask::BUTTON1) => {
                    inputs.push(Input::Leave)
                }
                Event::ClientMessage(e)
                    if e.format == 32
                        && self.close_message == Some((e.type_, e.data.as_data32()[0])) =>
                {
                    inputs.push(Input::Key("escape"))
                }
                Event::ConfigureNotify(e)
                    if e.window != self.id && self.close_message.is_some() =>
                {
                    let geometry = self.conn.get_geometry(self.parent)?.reply()?;
                    let pos = self
                        .conn
                        .translate_coordinates(self.parent, geometry.root, 0, 0)?
                        .reply()?;
                    self.origin = (pos.dst_x, pos.dst_y);
                    self.parent_size = (geometry.width, geometry.height);
                }
                Event::ConfigureNotify(e) if e.window != self.id => {
                    inputs.push(Input::Key("escape"))
                }
                Event::FocusOut(_) | Event::UnmapNotify(_) => inputs.push(Input::Key("escape")),
                Event::DestroyNotify(_) => inputs.push(Input::Key("escape")),
                Event::Error(e) => return Err(format!("浮动窗口错误 {e:?}").into()),
                _ => {}
            }
        }
        self.conn.flush()?;
        Ok(inputs)
    }
}
