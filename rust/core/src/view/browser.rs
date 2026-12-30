use super::{Canvas, Result, dialog_style::DialogStyle, pango};
use crate::player::{
    MediaBrowser,
    browser::{Control, Filter, Focus, Kind, Layout, Rect},
};
use Control::*;

fn file_size(bytes: u64) -> String {
    for (unit, name) in [(1 << 30, "GiB"), (1 << 20, "MiB"), (1024, "KiB")] {
        if bytes >= unit {
            return format!("{:.2} {name}", bytes as f64 / unit as f64);
        }
    }
    format!("{bytes} 字节")
}

impl Canvas {
    pub(super) fn browser(&self, b: &MediaBrowser, theme: &str, size: (u32, u32)) -> Result<()> {
        let layout = Layout::new(b, size, theme);
        let Rect(left, top, w, h) = layout.bounds;
        let s = DialogStyle::new(theme);
        let is = |control| b.hover == Some(control);
        self.cr.save()?;
        self.cr.translate(left, top);
        self.cr.rectangle(0., 0., w, h);
        self.cr.clip();
        let (frame, color) = match theme {
            "xp" => (4., 0x0855dd),
            "light" => (1., 0xb0b4b8),
            "macos" => (1., 0x6f6f6f),
            _ => (1., 0x303640),
        };
        self.block(0., 0., w, h, color);
        self.block(frame, frame, w - frame * 2., h - frame * 2., s.bg);
        self.dialog_title(theme, w, is(Close), "打开媒体")?;

        for (control, label) in [
            (Location, "位置"),
            (
                Name,
                if b.focus == Focus::Create {
                    "文件夹名"
                } else {
                    "文件名"
                },
            ),
            (FilterMenu, "文件类型"),
        ] {
            let rect @ Rect(x, y, width, height) = layout.rect(control);
            let cy = y + height * 0.5;
            let active = match control {
                Name => matches!(b.focus, Focus::Create | Focus::Name),
                Location => b.focus == Focus::Location,
                _ => b.focus == Focus::Filters,
            };
            self.text(label, 16., cy, 60., 13., s.fg);
            let editing = active && b.editing();
            self.field(
                rect,
                if control == Name || editing {
                    s.base
                } else {
                    s.control
                },
                if active { s.accent } else { s.border },
                s.radius,
            )?;
            let dir = b.dir.to_string_lossy();
            let value = match control {
                Location if !editing => dir.as_ref(),
                FilterMenu => b.filter.label(),
                Name if b.focus == Focus::Location => "",
                _ => &b.draft,
            };
            let offset = if control == Location { 32. } else { 11. };
            let available = width - offset - if control == Name { 10. } else { 31. };
            if control == Location {
                self.dialog_icon(dialog_icon!("playlist-folder"), x + 10., cy, s.fg)?;
                self.layout.set_ellipsize(pango::EllipsizeMode::Start);
            }
            if control != Name {
                self.dialog_icon(dialog_icon!("chevron"), x + width - 28., cy, s.fg)?;
            }
            if editing {
                self.set_font_size(13.);
                self.layout.set_text(value);
                self.layout.set_width(-1);
                let span = (self.layout.pixel_size().0 as f64).min(available);
                if b.replace {
                    self.block(x + offset, cy - 10., span, 20., s.selected);
                } else {
                    self.block(x + offset + span, cy - 9., 1., 18., s.fg);
                }
            }
            self.text(
                value,
                x + offset,
                cy,
                available,
                13.,
                if editing && b.replace {
                    s.on_selected
                } else {
                    s.fg
                },
            );
            self.layout.set_ellipsize(pango::EllipsizeMode::End);
        }
        for control in Layout::TOOLS {
            let Rect(x, y, w, h) = layout.rect(control);
            let (icon, enabled) = match control {
                Back => (dialog_icon!("nav-back"), b.position > 0),
                Forward => (
                    dialog_icon!("nav-forward"),
                    b.position + 1 < b.history.len(),
                ),
                Up => (dialog_icon!("nav-up"), b.dir.parent().is_some()),
                Create => (dialog_icon!("folder-add"), true),
                List => (dialog_icon!("view-list"), true),
                _ => (dialog_icon!("view-details"), true),
            };
            if control == if b.details { Details } else { List } || is(control) && enabled {
                self.field(layout.rect(control), s.hover, s.border, 5.)?;
            }
            self.dialog_icon(
                icon,
                x + w / 2. - 10.,
                y + h / 2.,
                if enabled { s.fg } else { s.border },
            )?;
        }
        self.browser_rows(b, &layout, &s)?;
        for (control, title) in [
            (Folder, "打开当前文件夹"),
            (
                Open,
                if b.focus == Focus::Create {
                    "创建"
                } else {
                    "打开"
                },
            ),
            (Close, "取消"),
        ] {
            let rect @ Rect(x, y, w, h) = layout.rect(control);
            let fg = if control == Open {
                self.media_button(theme, (x, y, w, h), is(control))?
            } else {
                self.field(
                    rect,
                    if is(control) { s.hover } else { s.control },
                    s.border,
                    s.radius,
                )?;
                s.fg
            };
            self.layout.set_alignment(pango::Alignment::Center);
            self.text(title, x, y + h * 0.5, w, 14., fg);
            self.layout.set_alignment(pango::Alignment::Left);
        }
        if b.focus == Focus::Filters {
            for filter in Filter::OPTIONS {
                let Rect(x, y, w, h) = layout.rect(Option(filter));
                let selected = filter == b.filter;
                self.block(
                    x,
                    y,
                    w,
                    h,
                    if selected {
                        s.selected
                    } else if is(Option(filter)) {
                        s.hover
                    } else {
                        s.control
                    },
                );
                self.text(
                    filter.label(),
                    x + 11.,
                    y + h * 0.5,
                    w - 22.,
                    13.,
                    if selected { s.on_selected } else { s.fg },
                );
            }
        }
        self.cr.restore()?;
        Ok(())
    }

    fn browser_rows(&self, b: &MediaBrowser, l: &Layout, s: &DialogStyle) -> Result<()> {
        let Rect(x, y, w, h) = l.files;
        self.field(Rect(16., y, 87., h), s.base, s.border, s.radius)?;
        self.field(l.files, s.base, s.border, s.radius)?;
        self.cr.save()?;
        self.cr.rectangle(17., y + 1., w + x - 18., h - 2.);
        self.cr.clip();
        let dirs = directories::UserDirs::new();
        let home = dirs
            .as_ref()
            .and_then(|dirs| dirs.home_dir().file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("主目录");
        for (c, mask, label) in [
            (Computer, dialog_icon!("computer"), "计算机"),
            (Home, dialog_icon!("playlist-folder"), home),
        ] {
            let Rect(x, y, w, h) = l.rect(c);
            if b.hover == Some(c) {
                self.block(x, y, w, h, s.hover);
            }
            self.dialog_icon(mask, x + 5., y + h / 2., s.fg)?;
            self.text(label, x + 32., y + h / 2., w - 33., 13., s.fg);
        }
        if b.details {
            self.block(x + 1., y + 1., w - 2., l.row_height, s.control);
            for (i, label) in ["名称", "大小", "类型", "修改日期"].into_iter().enumerate()
            {
                let Rect(x, y, w, h) = l.rect(Column(i));
                let label = if b.sort == i {
                    format!("{label}  {}", if b.reverse { "⌄" } else { "⌃" })
                } else {
                    label.to_string()
                };
                self.text(&label, x + 8., y + h / 2., w - 10., 12., s.fg);
            }
        }
        for i in l.visible(b) {
            let entry = b.entry(i);
            let Rect(left, top, width, height) = l.rect(Row(i));
            let cy = top + height / 2.;
            let selected = b.selected.contains(&i);
            let fg = if selected { s.on_selected } else { s.fg };
            if selected || b.hover == Some(Row(i)) {
                self.block(
                    left + 1.,
                    top,
                    width - 1.,
                    height,
                    if selected { s.selected } else { s.hover },
                );
            }
            let mask = match entry.kind {
                Kind::Directory => dialog_icon!("playlist-folder"),
                Kind::Audio => dialog_icon!("music"),
                _ => dialog_icon!("video-file"),
            };
            self.dialog_icon(mask, left + 5., cy, fg)?;
            let name_width = if b.details {
                l.rect(Column(0)).2
            } else {
                width
            };
            self.text(&entry.name, left + 30., cy, name_width - 34., 13., fg);
            if b.details {
                let size = if entry.kind == Kind::Directory {
                    String::new()
                } else {
                    file_size(entry.bytes)
                };
                let date = cairo::glib::DateTime::from_unix_local(entry.modified)
                    .and_then(|v| v.format("%Y-%m-%d %H:%M:%S"))
                    .unwrap_or_default();
                for (index, label) in [size.as_str(), entry.description().as_str(), date.as_str()]
                    .into_iter()
                    .enumerate()
                {
                    let Rect(x, _, w, _) = l.rect(Column(index + 1));
                    self.text(label, x + 6., cy, w - 14., 13., fg);
                }
            }
        }
        if let Some((_, Rect(x, y, w, h))) = l.scrollbar(b.len()) {
            self.rounded_rect(x, y, w, h, 3.5);
            self.color(if b.dragging_scrollbar() {
                s.accent
            } else {
                s.border
            });
            self.cr.fill()?;
        }
        if b.loading() || !b.error.is_empty() || b.len() == 0 {
            let msg = if b.loading() {
                "正在读取…"
            } else if b.error.is_empty() {
                "没有匹配的文件"
            } else {
                &b.error
            };
            let y = y + (h + l.header) / 2. - 14.;
            self.block(x + 2., y, w - 4., 28., s.control);
            self.text(msg, x + 10., y + 14., w - 20., 13., s.fg);
        }
        self.cr.restore()?;
        Ok(())
    }
}
