use super::{Canvas, Layout, Player, Result, pango};
use crate::menu::{Choice, LIST_TOOLS, Menu, Row};
use player_ui::PlaylistIcon;

impl Layout {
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
        c.text(heading, l.x + 17., 29., l.w - 165., 14., fg);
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
        let marked = matches!(row.choice, Choice::Play {list, ..} if list == p.browsed_index())
            && row
                .choice
                .path(&p.lib)
                .is_some_and(|path| menu.marked.contains(path));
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
