use super::{Canvas, Layout, Player, Result, dialog_style::DialogStyle, pango};
use crate::geometry::Rect;
use crate::menu::{Choice, LIST_TOOLS, Menu, Row};

struct NameBox {
    left: f64,
    top: f64,
    width: f64,
    close: Rect,
}

impl NameBox {
    fn new(p: &Player) -> Self {
        let width = f64::from(p.size.0).min(380.);
        let title = player_ui::title::Layout::for_theme(&p.lib.theme);
        let close = title.dialog_close(width);
        Self {
            left: ((f64::from(p.size.0) - width) / 2.).floor(),
            top: ((super::overlay_bottom(p) - 184.) / 2.).floor().max(0.),
            width,
            close: Rect(
                close.start,
                0.,
                close.end - close.start,
                f64::from(title.height),
            ),
        }
    }
}

use player_ui::PlaylistIcon;

impl Layout {
    pub(crate) fn name_hit(p: &Player, x: f64, y: f64) -> Option<Choice> {
        let b = NameBox::new(p);
        let x = x * f64::from(p.size.0) - b.left;
        let y = y * f64::from(p.size.1) - b.top;
        if b.close.contains(x, y) {
            return Some(Choice::Back);
        }
        if !(136. ..170.).contains(&y) {
            return None;
        }
        if (b.width - 200. ..b.width - 112.).contains(&x) {
            Some(Choice::Back)
        } else if (b.width - 104. ..b.width - 16.).contains(&x) && !p.menu.draft.trim().is_empty() {
            Some(Choice::ConfirmName)
        } else {
            None
        }
    }

    pub(crate) fn branch_hit(&self, x: f64) -> bool {
        let left = self.x + self.offset;
        self.x_range(left, left + 36.).contains(&x)
    }

    fn playlist_buttons(&self) -> impl Iterator<Item = (usize, PlaylistIcon, f64, f64)> {
        let right = self.x + self.w;
        LIST_TOOLS.iter().enumerate().map(move |(i, tool)| {
            (
                i,
                tool.icon,
                right - f64::from(tool.inset),
                f64::from(tool.width),
            )
        })
    }
    pub(crate) fn playlist_header(&self, x: f64, y: f64) -> Option<usize> {
        if !(12. ..46.).contains(&(y * self.surface_height)) {
            return None;
        }
        self.playlist_buttons().find_map(|(index, _, left, width)| {
            let left = left + self.offset;
            self.x_range(left, left + width)
                .contains(&x)
                .then_some(index)
        })
    }
}

impl Canvas {
    pub(super) fn name_dialog(&self, p: &Player, menu: &Menu, rename: bool) -> Result<()> {
        let b = NameBox::new(p);
        let style = DialogStyle::new(&p.lib.theme);
        let title = if rename {
            "重命名播放列表"
        } else {
            "新建播放列表"
        };
        self.cr.save()?;
        self.cr.translate(b.left, b.top);
        self.block(0., 0., b.width, 184., style.bg);
        self.dialog_title(&p.lib.theme, b.width, false, title)?;
        self.text("播放列表名称", 16., 64., b.width - 32., 13., style.fg);
        self.field(
            Rect(16., 82., b.width - 32., 40.),
            style.base,
            style.accent,
            style.radius,
        )?;
        let selected = menu.select_name && !menu.draft.is_empty();
        if selected {
            self.layout.set_text(&menu.draft);
            self.layout.set_width(-1);
            self.block(
                26.,
                92.,
                f64::from(self.layout.pixel_size().0).min(b.width - 52.),
                20.,
                style.selected,
            );
        }
        self.layout.set_ellipsize(pango::EllipsizeMode::Start);
        let cursor = if selected { "" } else { "▏" };
        self.text(
            &format!("{}{cursor}", menu.draft),
            26.,
            102.,
            b.width - 52.,
            13.,
            if selected {
                style.on_selected
            } else {
                style.fg
            },
        );
        self.layout.set_ellipsize(pango::EllipsizeMode::End);
        self.field(
            Rect(b.width - 200., 136., 88., 34.),
            style.control,
            style.border,
            style.radius,
        )?;
        self.text("取消", b.width - 170., 153., 50., 14., style.fg);
        let button = Rect(b.width - 104., 136., 88., 34.);
        let color = if menu.draft.trim().is_empty() {
            self.field(button, style.control, style.border, style.radius)?;
            p.state.colors().disabled
        } else {
            self.media_button(
                &p.lib.theme,
                (button.0, button.1, button.2, button.3),
                false,
            )?
        };
        self.text(
            if rename { "保存" } else { "创建" },
            b.width - 74.,
            153.,
            50.,
            14.,
            color,
        );
        self.cr.restore()?;
        Ok(())
    }

    fn list_icon(&self, icon: PlaylistIcon, x: f64, y: f64, color: u32) -> Result<()> {
        self.dialog_icon(icon.mask(), x, y, color)
    }

    pub(super) fn bold(&self, yes: bool) {
        let attributes = yes.then(|| {
            let attrs = pango::AttrList::new();
            attrs.insert(pango::AttrInt::new_weight(pango::Weight::Bold));
            attrs
        });
        self.layout.set_attributes(attributes.as_ref());
    }

    pub(super) fn list_header(
        &self,
        p: &Player,
        menu: &Menu,
        _rows: &[Row],
        l: &Layout,
    ) -> Result<()> {
        let c = self;
        let style = super::dialog_style::DialogStyle::new(&p.lib.theme);
        let highlight = menu
            .hovered
            .or(menu.focus.filter(|_| menu.list_keyboard_focus));
        c.bold(true);
        c.text("播放列表", l.x + 10., 28., l.w - 136., 14., style.fg);
        c.bold(false);
        for (index, icon, left, width) in l.playlist_buttons() {
            let bg = if highlight == Some(index) {
                style.hover
            } else if p.lib.theme == "dark" {
                0x282d35
            } else {
                style.control
            };
            c.rounded_rect(left, 12., width, 32., style.radius);
            c.color(bg);
            c.cr.fill()?;
            if width > 40. {
                c.list_icon(icon, left + 9., 28., style.fg)?;
                c.text("管理", left + 34., 28., width - 34., 13., style.fg);
            } else {
                c.list_icon(icon, left + 6., 28., style.fg)?;
            }
        }
        Ok(())
    }

    pub(super) fn list_row(
        &self,
        p: &Player,
        menu: &Menu,
        row: &Row,
        l: &Layout,
        i: usize,
    ) -> Result<()> {
        let index = i + menu.first_row();
        let width = l.w - l.list_bar_width(menu, &p.lib.theme);
        let y = l.rows_top + l.row * i as f64;
        let center = y + l.row / 2.;
        let focused = menu.focus == Some(index) && menu.list_keyboard_focus;
        let hovered = menu.hovered == Some(index);
        let marked =
            matches!(row.choice, Choice::Play {list, file} if menu.marked.contains(&(list, file)));
        let branch = matches!(row.choice, Choice::Branch(_));
        let selected = marked || (focused && branch);
        let colors = p.state.colors();
        let mut fg = colors.text;
        if selected || hovered {
            let (active, hover, radius) = match p.lib.theme.as_str() {
                "light" => (0xd3ecdd, 0xe9ebee, 6.),
                "xp" => (0x316ac5, 0xe3ecfb, 0.),
                "macos" => (0x346cba, 0xc5cfdb, 0.),
                _ => (0x1a432d, 0x2a2a2a, 6.),
            };
            if selected && p.lib.theme != "light" {
                fg = 0xffffff;
            }
            self.color(if selected { active } else { hover });
            let x = l.x + 8. + radius;
            self.cr.save()?;
            self.cr.rectangle(
                x,
                y + radius,
                width - 20. - 2. * radius,
                l.row - 2. * radius,
            );
            if radius > 0. {
                self.cr.set_line_join(cairo::LineJoin::Round);
                self.cr.set_line_width(2. * radius);
                self.cr.stroke_preserve()?;
            }
            self.cr.fill()?;
            self.cr.restore()?;
        }
        if focused && !selected && menu.hovered.is_none() {
            self.color(colors.accent);
            self.cr.set_line_width(2.);
            self.cr.rectangle(l.x + 9., y + 1., width - 22., l.row - 2.);
            self.cr.stroke()?;
        }
        let icon = match row.choice {
            Choice::Branch(list) if p.lib.lists.get(list).is_some_and(|entry| entry.collapsed) => {
                PlaylistIcon::Folder
            }
            Choice::Branch(_) => PlaylistIcon::Expanded,
            _ if row.selected => PlaylistIcon::Playing,
            _ if row.choice.path(&p.lib).is_some_and(|path| {
                crate::library::AUDIO.contains(&crate::library::extension(path).as_str())
            }) =>
            {
                PlaylistIcon::Audio
            }
            _ => PlaylistIcon::Video,
        };
        let color = if row.selected && !(selected && matches!(p.lib.theme.as_str(), "xp" | "macos"))
        {
            colors.accent
        } else {
            fg
        };
        self.list_icon(icon, l.x + 17., center, color)?;
        let context = hovered || focused;
        self.bold(branch || row.selected);
        self.text(
            &row.label,
            l.x + 43.,
            center,
            width - if context { 93. } else { 65. },
            12.,
            color,
        );
        self.bold(false);
        if context {
            self.text("•••", l.x + width - 40., center, 28., 12., fg);
        }
        Ok(())
    }
}
