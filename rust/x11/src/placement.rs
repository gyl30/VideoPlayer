use super::{Result, wheel::WheelButtons};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use x11rb::{
    connection::Connection,
    protocol::{
        Event, randr,
        xproto::{
            AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConfigureWindowAux,
            ConnectionExt, EventMask, MapState,
        },
    },
    rust_connection::RustConnection,
};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
struct Rect {
    x: i16,
    y: i16,
    width: u16,
    height: u16,
}

impl Rect {
    fn visible_on(self, screen: Self) -> bool {
        let overlap = |a: i16, w: u16, b: i16, h: u16| {
            let (a, b) = (i32::from(a), i32::from(b));
            (a + i32::from(w)).min(b + i32::from(h)) - a.max(b)
        };
        overlap(self.x, self.width, screen.x, screen.width) >= 200
            && overlap(self.y, self.height, screen.y, screen.height) >= 120
    }

    fn centered(self) -> Self {
        let width = self.width.min(1080);
        let height = self.height.min(680);
        Self {
            x: self
                .x
                .saturating_add(((self.width - width).saturating_sub(1) / 2) as i16),
            y: self
                .y
                .saturating_add(((self.height - height).saturating_sub(1) / 2) as i16),
            width,
            height,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Placement {
    normal: Rect,
    maximized: bool,
}

pub struct WindowTracker {
    conn: RustConnection,
    id: u32,
    root: u32,
    state: u32,
    fullscreen: u32,
    maximized: [u32; 2],
    wheel: WheelButtons,
    requested_size: Option<(u16, u16)>,
    minimum: (u16, u16),
    mapped: bool,
    changed: Option<Instant>,
}

impl WindowTracker {
    pub fn watch(id: u32) -> Result<Self> {
        let (conn, _) = x11rb::connect(None)?;
        let root = conn.get_geometry(id)?.reply()?.root;
        let atom = |name| -> Result<u32> { Ok(conn.intern_atom(false, name)?.reply()?.atom) };
        conn.change_window_attributes(
            id,
            &ChangeWindowAttributesAux::new()
                .event_mask(EventMask::STRUCTURE_NOTIFY | EventMask::PROPERTY_CHANGE),
        )?
        .check()?;
        Ok(Self {
            state: atom(b"_NET_WM_STATE")?,
            fullscreen: atom(b"_NET_WM_STATE_FULLSCREEN")?,
            maximized: [
                atom(b"_NET_WM_STATE_MAXIMIZED_HORZ")?,
                atom(b"_NET_WM_STATE_MAXIMIZED_VERT")?,
            ],
            conn,
            id,
            root,
            wheel: WheelButtons::default(),
            requested_size: None,
            minimum: (0, 0),
            mapped: false,
            changed: None,
        })
    }

    pub fn set_minimum_size(&mut self, width: u16, height: u16) -> Result<()> {
        use x11rb::properties::WmSizeHints;
        let mut hints = WmSizeHints::get_normal_hints(&self.conn, self.id)?
            .reply()?
            .unwrap_or_default();
        self.minimum = (width, height);
        hints.min_size = Some((width.into(), height.into()));
        hints.set_normal_hints(&self.conn, self.id)?.check()?;
        Ok(())
    }

    pub fn set_requested_size(&mut self, size: (u16, u16)) {
        self.requested_size = Some(size);
    }

    pub fn watch_winit_buttons(&self, window: u32) -> Result<()> {
        WheelButtons::watch(&self.conn, window)
    }

    pub fn accept_scroll(&mut self, up: bool) -> bool {
        self.wheel.accept(up)
    }

    fn geometry(&self) -> Result<Rect> {
        let size = self.conn.get_geometry(self.id)?.reply()?;
        let point = self
            .conn
            .translate_coordinates(self.id, self.root, 0, 0)?
            .reply()?;
        Ok(Rect {
            x: point.dst_x,
            y: point.dst_y,
            width: size.width,
            height: size.height,
        })
    }

    fn restore(&self, saved: Option<Placement>) -> Result<Placement> {
        let c = &self.conn;
        // WebView 启动时窗口可能已经可见，首次居中不能覆盖用户刚调整的尺寸。
        if saved.is_none()
            && let Some(requested) = self.requested_size
        {
            let current = self.geometry()?;
            if (current.width, current.height) != requested {
                return Ok(Placement {
                    normal: current,
                    maximized: false,
                });
            }
        }
        let monitors = randr::get_monitors(c, self.root, true)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map(|r| r.monitors)
            .unwrap_or_default();
        let mut screens: Vec<_> = monitors
            .iter()
            .map(|m| Rect {
                x: m.x,
                y: m.y,
                width: m.width,
                height: m.height,
            })
            .collect();
        if screens.is_empty() {
            let root = c.get_geometry(self.root)?.reply()?;
            screens.push(Rect {
                x: 0,
                y: 0,
                width: root.width,
                height: root.height,
            });
        }
        let primary = monitors.iter().position(|m| m.primary).unwrap_or(0);
        let normal = saved
            .map(|p| p.normal)
            .filter(|r| {
                screens.iter().any(|s| r.visible_on(*s)) && r.width <= 16384 && r.height <= 16384
            })
            .unwrap_or_else(|| screens[primary].centered());
        let maximized = saved.is_some_and(|p| p.maximized);
        c.configure_window(
            self.id,
            &ConfigureWindowAux::new()
                .x(i32::from(normal.x))
                .y(i32::from(normal.y))
                .width(u32::from(normal.width))
                .height(u32::from(normal.height)),
        )?
        .check()?;
        if maximized {
            let event = ClientMessageEvent::new(
                32,
                self.id,
                self.state,
                [1, self.maximized[0], self.maximized[1], 1, 0],
            );
            c.send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                event,
            )?
            .check()?;
        }
        Ok(Placement { normal, maximized })
    }

    pub fn poll(&mut self, placement: &mut Option<Placement>) -> Result<bool> {
        if !self.mapped {
            if self.conn.get_window_attributes(self.id)?.reply()?.map_state != MapState::VIEWABLE {
                return Ok(false);
            }
            *placement = Some(self.restore(*placement)?);
            self.mapped = true;
        }
        let mut refresh = false;
        while let Some(event) = self.conn.poll_for_event()? {
            match event {
                Event::XinputButtonPress(e) => self.wheel.push(e),
                Event::ConfigureNotify(_) => refresh = true,
                Event::PropertyNotify(e) if e.atom == self.state => refresh = true,
                _ => (),
            }
        }
        let settled = self
            .changed
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(120));
        if !refresh && !settled {
            return Ok(false);
        }
        if settled {
            self.changed = None;
        }
        let states = self
            .conn
            .get_property(false, self.id, self.state, AtomEnum::ATOM, 0, 64)?
            .reply()?;
        let has = |atom| {
            states
                .value32()
                .is_some_and(|mut values| values.any(|v| v == atom))
        };
        if has(self.fullscreen) {
            return Ok(false);
        }
        let Some(previous) = *placement else {
            return Ok(false);
        };
        let maximized = self.maximized.into_iter().all(has);
        let normal = if maximized {
            previous.normal
        } else {
            self.geometry()?
        };
        if !maximized && (normal.width < self.minimum.0 || normal.height < self.minimum.1) {
            self.conn
                .configure_window(
                    self.id,
                    &ConfigureWindowAux::new()
                        .width(u32::from(normal.width.max(self.minimum.0)))
                        .height(u32::from(normal.height.max(self.minimum.1))),
                )?
                .check()?;
            return Ok(false);
        }
        let new = Placement { normal, maximized };
        *placement = Some(new);
        if settled || previous.maximized != maximized {
            self.changed = None;
            return Ok(true);
        }
        if previous != new {
            self.changed = Some(Instant::now());
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_requires_enough_window_area_on_one_screen() {
        let screen = Rect {
            x: -1380,
            y: 0,
            width: 1380,
            height: 920,
        };
        assert_eq!(
            screen.centered(),
            Rect {
                x: -1231,
                y: 119,
                width: 1080,
                height: 680
            }
        );
        let edge = Rect {
            x: -200,
            y: 800,
            width: 1080,
            height: 680,
        };
        assert!(edge.visible_on(screen));
        assert!(!Rect { x: -199, ..edge }.visible_on(screen));
        assert!(!Rect { y: 801, ..edge }.visible_on(screen));
        assert!(
            !Rect {
                x: i16::MAX,
                width: u16::MAX,
                ..edge
            }
            .visible_on(screen)
        );
    }
}
