use super::{Canvas, Layout, Player, Result, pango};
use crate::{
    library::List,
    menu::{Choice, LIST_TOOLS, Menu, Row},
};

struct NameBox {
    left: f64,
    top: f64,
    width: f64,
    close_x: f64,
}

impl NameBox {
    fn new(p: &Player) -> Self {
        let width = f64::from(p.size.0).min(380.);
        Self {
            left: ((f64::from(p.size.0) - width) / 2.).floor(),
            top: ((super::overlay_bottom(p) - 184.) / 2.).floor().max(0.),
            width,
            close_x: if p.lib.theme == "macos" {
                0.
            } else {
                width - 44.
            },
        }
    }
}

use player_ui::PlaylistIcon;

impl Layout {
    pub(crate) fn name_hit(p: &Player, x: f64, y: f64) -> Option<Choice> {
        let b = NameBox::new(p);
        let x = x * f64::from(p.size.0) - b.left;
        let y = y * f64::from(p.size.1) - b.top;
        if (0. ..44.).contains(&y) && (b.close_x..b.close_x + 44.).contains(&x) {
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

    fn playlist_buttons(&self) -> impl Iterator<Item = (usize, PlaylistIcon, f64)> {
        let right = self.x + self.w;
        LIST_TOOLS.iter().enumerate().map(move |(i, tool)| {
            (
                i,
                tool.icon,
                right - 46. - f64::from(tool.slot_from_right) * 34.,
            )
        })
    }
    pub(crate) fn playlist_header(&self, x: f64, y: f64) -> Option<usize> {
        if !(12. ..46.).contains(&(y * self.surface_height)) {
            return None;
        }
        self.playlist_buttons().find_map(|(index, _, left)| {
            let left = left + self.offset;
            self.x_range(left, left + 34.).contains(&x).then_some(index)
        })
    }
}

impl Canvas {
    pub(super) fn name_dialog(&self, p: &Player, menu: &Menu, rename: bool) -> Result<()> {
        let b = NameBox::new(p);
        let (bg, fg, accent, muted) = crate::palette(&p.lib.theme);
        let title = if rename {
            "重命名播放列表"
        } else {
            "新建播放列表"
        };
        self.cr.save()?;
        self.cr.translate(b.left, b.top);
        self.block(0., 0., b.width, 184., bg);
        self.block(0., 43., b.width, 1., muted);
        self.text(
            title,
            if b.close_x == 0. { 52. } else { 16. },
            22.,
            b.width - 66.,
            14.,
            fg,
        );
        self.text("×", b.close_x + 16., 22., 24., 18., fg);
        self.text("播放列表名称", 16., 64., b.width - 32., 13., fg);
        self.block(16., 82., b.width - 32., 40., accent);
        self.block(17., 83., b.width - 34., 38., muted);
        let selected = menu.select_name && !menu.draft.is_empty();
        if selected {
            self.layout.set_text(&menu.draft);
            self.layout.set_width(-1);
            self.block(
                26.,
                92.,
                f64::from(self.layout.pixel_size().0).min(b.width - 52.),
                20.,
                accent,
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
            if selected { bg } else { fg },
        );
        self.layout.set_ellipsize(pango::EllipsizeMode::End);
        self.block(b.width - 200., 136., 88., 34., muted);
        self.text("取消", b.width - 170., 153., 50., 14., fg);
        let enabled = !menu.draft.trim().is_empty();
        self.block(
            b.width - 104.,
            136.,
            88.,
            34.,
            if enabled { accent } else { muted },
        );
        self.text(
            if rename { "保存" } else { "创建" },
            b.width - 74.,
            153.,
            50.,
            14.,
            if enabled {
                bg
            } else {
                p.state.colors().disabled
            },
        );
        self.cr.restore()?;
        Ok(())
    }

    pub(super) fn transfer_preview(
        &self,
        p: &Player,
        layout: &Layout,
        source: &List,
        target: &List,
    ) {
        let (bg, fg, accent, _) = crate::palette(&p.lib.theme);
        let width = (layout.x - Layout::SPLITTER).min(640.);
        if width < 160. {
            return;
        }
        let height = layout.h - layout.top;
        let start = layout.x - Layout::SPLITTER - width;
        self.block(start, 0., width, height, bg);
        let column = width / 2.;
        for (i, (label, list)) in [("来源", source), ("目标", target)].into_iter().enumerate() {
            let x = start + i as f64 * column + 12.;
            self.text(
                &format!("{label} · {} 项", list.files.len()),
                x,
                22.,
                column - 24.,
                14.,
                accent,
            );
            self.bold(true);
            self.text(&list.name, x, 56., column - 24., 14., fg);
            self.bold(false);
            let visible = ((height - 76.) / 28.) as usize;
            for (j, path) in list.files.iter().take(visible).enumerate() {
                self.text(
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                    x,
                    90. + j as f64 * 28.,
                    column - 24.,
                    13.,
                    fg,
                );
            }
        }
    }

    fn list_icon(&self, icon: PlaylistIcon, x: f64, y: f64, color: u32) -> Result<()> {
        let mask = super::ImageSurface::create_for_data(
            icon.mask().to_vec(),
            super::Format::A8,
            20,
            20,
            20,
        )?;
        self.color(color);
        self.cr.mask_surface(&mask, x.round(), (y - 10.).round())?;
        Ok(())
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
        rows: &[Row],
        l: &Layout,
    ) -> Result<()> {
        let c = self;
        let (_, fg, _, hover) = crate::palette(&p.lib.theme);
        let highlight = menu
            .hovered
            .or(menu.focus.filter(|_| menu.list_keyboard_focus));
        let heading = highlight
            .filter(|&i| i < menu.pinned())
            .map_or("播放列表", |i| rows[i].label.as_str());
        c.bold(true);
        c.text(heading, l.x + 17., 29., l.w - 98., 14., fg);
        c.bold(false);
        for (index, icon, left) in l.playlist_buttons() {
            if highlight == Some(index) {
                c.block(left + 1., 13., 32., 32., hover);
            }
            c.list_icon(icon, left + 7., 29., fg)?;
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
