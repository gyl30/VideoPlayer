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
    drag: Option<(i16, i16)>,
}

impl Surface {
    pub fn dialog(parent: Window, title: &str, width: u16, height: u16) -> Result<Self> {
        Self::create(parent, Placement::Dialog(title), width, height)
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
        let (owner, x, y) = match placement {
            Placement::Dialog(_) => {
                let origin = conn.translate_coordinates(parent, root, 0, 0)?.reply()?;
                let center = |start: i16, span: u16, size: u16| {
                    (i32::from(start) + (i32::from(span) - i32::from(size)) / 2)
                        .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
                };
                let x = center(origin.dst_x, parent_rect.width, width);
                let y = center(origin.dst_y, parent_rect.height, height);
                (root, x, y)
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
            let size = (i32::from(width), i32::from(height));
            let mut hints = WmSizeHints::new();
            hints.min_size = Some(size);
            hints.max_size = Some(size);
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
            drag: None,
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

    pub fn poll(&mut self, title_height: i16, close: std::ops::Range<f64>) -> Result<Vec<Input>> {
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
                    inputs.push(Input::Key(match symbol {
                        key::Escape => "escape",
                        key::Home => "home",
                        key::End => "end",
                        key::Up => "up",
                        key::Down => "down",
                        key::Page_Up => "pageup",
                        key::Page_Down => "pagedown",
                        key::Tab if e.state.contains(KeyButMask::SHIFT) => "shift+tab",
                        key::Tab => "tab",
                        _ => continue,
                    }));
                }
                Event::ButtonPress(e) => match e.detail {
                    1 if e.event_y < title_height && !close.contains(&f64::from(e.event_x)) => {
                        self.drag = Some((e.event_x, e.event_y));
                    }
                    1 => inputs.push(Input::Press(e.event_x, e.event_y)),
                    4 => inputs.push(Input::Scroll(1.)),
                    5 => inputs.push(Input::Scroll(-1.)),
                    _ => {}
                },
                Event::MotionNotify(e) => {
                    if let Some((dx, dy)) = self.drag {
                        let bounds = ConfigureWindowAux::new()
                            .x(i32::from(e.root_x) - i32::from(dx))
                            .y(i32::from(e.root_y) - i32::from(dy));
                        self.conn.configure_window(self.id, &bounds)?;
                    } else {
                        inputs.push(Input::Move(e.event_x, e.event_y));
                    }
                }
                Event::ButtonRelease(e) if e.detail == 1 => {
                    self.drag = None;
                    inputs.push(Input::Release(e.event_x, e.event_y));
                }
                Event::LeaveNotify(_) if self.drag.is_none() => inputs.push(Input::Leave),
                Event::ClientMessage(e)
                    if e.format == 32
                        && self.close_message == Some((e.type_, e.data.as_data32()[0])) =>
                {
                    inputs.push(Input::Key("escape"))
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
