//! Makepad 1.0 不分发 XdndSelection，Floem 0.2 只在下次鼠标移动时分发最后一个路径。
//! 使用 XdndProxy 接管整个拖放会话，避免重复消费原生事件。
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{Event, xproto::*},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use super::Result;
const MAX_BYTES: u32 = 1024 * 1024;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        XdndProxy, XdndAware, XdndEnter, XdndTypeList, XdndPosition, XdndStatus,
        XdndLeave, XdndDrop, XdndFinished, XdndActionCopy, XdndSelection,
        UriList: b"text/uri-list",
    }
}

#[derive(Clone, Copy)]
enum Drag {
    Idle,
    Hover {
        source: Window,
        supported: bool,
        positioned: bool,
    },
    Receiving {
        source: Window,
        owner: Window,
        time: Timestamp,
        start: Instant,
    },
}

pub struct Target {
    conn: RustConnection,
    atoms: Atoms,
    window: Window,
    proxy: Window,
    drag: Drag,
}

impl Target {
    pub fn new(window: Window) -> Result<Self> {
        let (conn, _) = x11rb::connect(None)?;
        let atoms = Atoms::new(&conn)?.reply()?;
        let proxy = conn.generate_id()?;
        conn.create_window(
            0,
            proxy,
            window,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &Default::default(),
        )?
        .check()?;
        conn.change_property32(
            PropMode::REPLACE,
            proxy,
            atoms.XdndAware,
            AtomEnum::ATOM,
            &[5],
        )?
        .check()?;
        for id in [proxy, window] {
            conn.change_property32(
                PropMode::REPLACE,
                id,
                atoms.XdndProxy,
                AtomEnum::WINDOW,
                &[proxy],
            )?
            .check()?;
        }
        Ok(Self {
            conn,
            atoms,
            window,
            proxy,
            drag: Drag::Idle,
        })
    }

    fn reply(&self, source: Window, message: Atom, accepted: bool) -> Result<()> {
        let action = if accepted {
            self.atoms.XdndActionCopy
        } else {
            0
        };
        let mut data = [self.window, u32::from(accepted), 0, 0, 0];
        data[if message == self.atoms.XdndStatus {
            4
        } else {
            2
        }] = action;
        let event = ClientMessageEvent::new(32, source, message, data);
        self.conn
            .send_event(false, source, EventMask::NO_EVENT, event)?;
        self.conn.flush()?;
        Ok(())
    }

    fn message(&mut self, event: ClientMessageEvent) -> Result<()> {
        let a = self.atoms;
        let data = event.data.as_data32();
        let source = data[0];
        if source == 0 || ![self.window, self.proxy].contains(&event.window) {
            return Ok(());
        }
        if event.type_ == a.XdndEnter {
            if let Drag::Receiving {
                source: previous, ..
            } = self.drag
            {
                self.reply(previous, a.XdndFinished, false)?;
            }
            self.drag = Drag::Idle;
            if data[1] >> 24 < 3 {
                return Ok(());
            }
            let supported = if data[1] & 1 == 0 {
                data[2..].contains(&a.UriList)
            } else {
                self.conn
                    .get_property(false, source, a.XdndTypeList, AtomEnum::ATOM, 0, 256)?
                    .reply()?
                    .value32()
                    .is_some_and(|mut types| types.any(|t| t == a.UriList))
            };
            self.drag = Drag::Hover {
                source,
                supported,
                positioned: false,
            };
            return Ok(());
        }
        let Drag::Hover {
            source: expected,
            supported,
            positioned,
        } = self.drag
        else {
            return Ok(());
        };
        if expected != source {
            return Ok(());
        }
        if event.type_ == a.XdndPosition {
            self.drag = Drag::Hover {
                source,
                supported,
                positioned: true,
            };
            self.reply(source, a.XdndStatus, supported)?;
        } else if event.type_ == a.XdndLeave {
            self.drag = Drag::Idle;
        } else if event.type_ == a.XdndDrop {
            self.drag = Drag::Idle;
            let owner = self
                .conn
                .get_selection_owner(a.XdndSelection)?
                .reply()?
                .owner;
            if !positioned || !supported || owner == 0 {
                return self.reply(source, a.XdndFinished, false);
            }
            let time = data[2];
            self.conn.delete_property(self.proxy, a.XdndSelection)?;
            self.conn.convert_selection(
                self.proxy,
                a.XdndSelection,
                a.UriList,
                a.XdndSelection,
                time,
            )?;
            self.conn.flush()?;
            self.drag = Drag::Receiving {
                source,
                owner,
                time,
                start: Instant::now(),
            };
        }
        Ok(())
    }

    fn read_selection(&self, property: Atom, owner: Window) -> Result<Vec<PathBuf>> {
        let selection = self.atoms.XdndSelection;
        if property != selection
            || self.conn.get_selection_owner(selection)?.reply()?.owner != owner
        {
            return Ok(Vec::new());
        }
        let data = self
            .conn
            .get_property(
                true,
                self.proxy,
                selection,
                self.atoms.UriList,
                0,
                MAX_BYTES / 4,
            )?
            .reply()?;
        if data.type_ != self.atoms.UriList || data.format != 8 || data.bytes_after != 0 {
            self.conn.delete_property(self.proxy, selection)?;
            return Ok(Vec::new());
        }
        Ok(local_paths(&data.value))
    }

    pub fn poll(&mut self, accepts: impl Fn(&Path) -> bool) -> Result<Option<Vec<PathBuf>>> {
        let a = self.atoms;
        if let Drag::Receiving { source, start, .. } = self.drag
            && start.elapsed() > Duration::from_secs(5)
        {
            self.drag = Drag::Idle;
            self.reply(source, a.XdndFinished, false)?;
        }
        let started = Instant::now();
        for _ in 0..64 {
            if started.elapsed() >= Duration::from_millis(3) {
                break;
            }
            let Some(event) = self.conn.poll_for_event()? else {
                break;
            };
            match event {
                Event::ClientMessage(e) if e.format == 32 => self.message(e)?,
                Event::SelectionNotify(e) => {
                    let Drag::Receiving {
                        source,
                        owner,
                        time,
                        ..
                    } = self.drag
                    else {
                        continue;
                    };
                    if e.requestor != self.proxy
                        || e.selection != a.XdndSelection
                        || e.target != a.UriList
                        || e.time != time
                    {
                        continue;
                    }
                    self.drag = Drag::Idle;
                    let mut paths = self.read_selection(e.property, owner)?;
                    paths.retain(|path| accepts(path));
                    self.reply(source, a.XdndFinished, !paths.is_empty())?;
                    if !paths.is_empty() {
                        return Ok(Some(paths));
                    }
                }
                _ => {}
            }
        }
        Ok(None)
    }
}

fn local_paths(data: &[u8]) -> Vec<PathBuf> {
    let Ok(text) = std::str::from_utf8(data) else {
        return Vec::new();
    };
    if text.lines().take(4097).count() > 4096 {
        return Vec::new();
    }
    text.lines()
        .filter(|s| s.len() <= 16384 && s.starts_with("file:/") && !s.chars().any(char::is_control))
        .filter_map(|s| url::Url::parse(s).ok())
        .filter(|u| u.query().is_none() && u.fragment().is_none())
        .filter_map(|u| u.to_file_path().ok())
        .filter(|p| p.is_absolute() && !p.as_os_str().as_encoded_bytes().contains(&0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_accepts_only_local_file_urls() {
        let list = b"# text/uri-list\r\nfile:///tmp/a%20b.webm\r\nfile://localhost/tmp/test\nfile://host/tmp/remote\nfile:relative\n/tmp/no-uri\nhttps://host/web\nfile:///tmp/b%00\n";
        assert_eq!(
            local_paths(list),
            [PathBuf::from("/tmp/a b.webm"), PathBuf::from("/tmp/test")]
        );
        assert!(local_paths(b"file:///tmp/\xff").is_empty());
        assert!(local_paths(&b"file:///tmp/a\n".repeat(4097)).is_empty());
        assert!(local_paths(format!("file:///{}", "x".repeat(16384)).as_bytes()).is_empty());
    }
}
