use super::{Canvas, Layout, Panel, Player, Result, pango};
use crate::menu::{Choice, Menu};

const LIST_BUTTONS: [(&str, Panel); 2] = [("新建", Panel::Name(None)), ("打开", Panel::OpenMedia)];

impl Layout {
    fn path_hint(&self, row: usize) -> Option<(f64, f64, f64)> {
        if self.surface_height - self.h >= 36. {
            let width = (self.surface_width - 20.).clamp(1., 540.);
            let x = (self.x + (self.w - width) / 2.).max(0.);
            return Some((x, self.h - self.top + 6., width.min(self.surface_width - x)));
        }
        let width = (self.x - 18.).min(540.);
        let y = self.rows_top + row as f64 * self.row;
        (width >= 96.).then_some((self.x - width - 8., y, width))
    }

    pub(crate) fn branch_hit(&self, x: f64) -> bool {
        let left = self.x + self.offset;
        self.x_range(left, left + 36.).contains(&x)
    }

    pub(crate) fn playlist_header(&self, x: f64, y: f64) -> Option<Panel> {
        if !(0. ..44.).contains(&(y * self.surface_height)) {
            return None;
        }
        let right = self.x + self.w + self.offset;
        LIST_BUTTONS
            .iter()
            .enumerate()
            .find_map(|(index, (_, panel))| {
                let left = right - 124. + 42. * index as f64;
                self.x_range(left, left + 42.)
                    .contains(&x)
                    .then_some(*panel)
            })
    }
}

impl Canvas {
    pub(super) fn menu(&self, p: &Player, menu: &Menu) -> Result<()> {
        let c = self;
        let colors = p.state.colors();
        let (bg, fg, accent, hover) = crate::palette(&p.lib.theme);
        let l = Layout::for_menu(p, menu);
        let rows = menu.rows_cache.as_ref().unwrap();
        self.cr.save()?;
        self.cr.translate(l.offset, l.top);
        let w = l.x + l.w;
        let h = l.h - l.top;
        if let Some(left) = l.splitter {
            let fill = if p.interaction.split_hover {
                colors.splitter_hover
            } else {
                colors.splitter
            };
            self.block(left, 0., 1., h, colors.splitter_border);
            self.block(left + 1., 0., Layout::SPLITTER - 1., h, fill);
        }

        let title = match menu.panel {
            Panel::OpenMedia => "打开媒体",
            Panel::Cleared => "最近播放",
            Panel::ConfirmClear => "清空播放历史？",
            Panel::Main => "更多",
            Panel::Speed => "播放速度",
            Panel::List => "播放列表",
            Panel::Manage => "管理播放列表",
            Panel::Organize => "整理列表文件",
            Panel::Batch => "批量管理文件",
            Panel::ListActions(i) => &p.lib.lists[i].name,
            Panel::TransferTo(crate::library::Transfer::Copy, _) => "复制到播放列表",
            Panel::TransferTo(crate::library::Transfer::Move, _) => "移动到播放列表",
            Panel::Delete(_) => "删除播放列表",
            Panel::Name(_) => "播放列表名称",
            Panel::History => "最近播放",
            Panel::Chapters => "章节",
            Panel::Audio => "音轨",
            Panel::Sub => "字幕",
            Panel::Order => "播放顺序",
            Panel::Theme => "界面风格",
            Panel::Help => "快捷键说明",
            Panel::Picture => "画面",
            Panel::Item(_) => "管理文件",
            Panel::Closed => unreachable!(),
        };
        c.block(l.x, 0., l.w, h, bg);
        if l.rows_top >= 44. {
            c.block(l.x + 10., 42., l.w - 20., 1., colors.slider_groove);
            let inset = if menu.nested() {
                c.text("‹", l.x + 14., 20., 30., 26., fg);
                44.
            } else {
                16.
            };
            if menu.panel == Panel::List {
                c.text(title, l.x + inset, 22., l.w - inset - 124., 17., fg);
                for (i, (text, _)) in LIST_BUTTONS.iter().enumerate() {
                    c.text(text, w - 116. + 42. * i as f64, 22., 36., 13., fg);
                }
            } else {
                c.text(title, l.x + inset, 22., l.w - inset - 52., 17., accent);
            }
            c.text("×", w - 32., 22., 30., 22., fg);
        }
        if rows.is_empty() {
            c.text("暂无可用条目", l.x + 16., 70., l.w - 32., 14., fg)
        }
        for (i, row) in rows.iter().skip(menu.scroll).take(l.capacity).enumerate() {
            let y = l.rows_top + l.row * i as f64;
            let selected = row.selected;
            let marked = matches!(row.choice, Choice::Play { list, file } if list == p.lib.active && p.lib.list().files.get(file).is_some_and(|file| menu.marked.contains(file)));
            let hovered = menu.hovered == Some(i + menu.scroll) && row.enabled;
            let focused = menu.focus == Some(i + menu.scroll) && row.enabled;
            let destructive = matches!(
                row.choice,
                crate::menu::Choice::Clear { .. }
                    | crate::menu::Choice::DropList(_)
                    | crate::menu::Choice::Show(Panel::ConfirmClear)
            );
            if matches!(
                (&menu.panel, &row.choice),
                (Panel::Main, Choice::Show(Panel::History))
                    | (Panel::History, Choice::Show(Panel::ConfirmClear))
                    | (Panel::Order, Choice::Do(crate::Action::LoopMark))
                    | (
                        Panel::Picture,
                        Choice::Do(crate::Action::Step(false)) | Choice::Deinterlace
                    )
            ) {
                c.block(l.x + 12., y - 1., l.w - 24., 1., colors.slider_groove);
            }
            if marked || hovered || (selected && menu.panel != Panel::List) {
                c.block(l.x + 6., y, l.w - 12., l.row, hover)
            }
            if focused && menu.hovered.is_none() {
                c.color(accent);
                c.cr.set_line_width(2.);
                c.cr.rectangle(l.x + 7., y + 1., l.w - 14., l.row - 2.);
                c.cr.stroke()?;
            }
            let indent = match row.choice {
                Choice::Branch(list) => {
                    let arrow = if p.lib.lists[list].collapsed {
                        "▸"
                    } else {
                        "▾"
                    };
                    c.text(arrow, l.x + 14., y + l.row / 2., 20., 16., fg);
                    36.
                }
                Choice::Play { .. } if menu.panel == Panel::List => {
                    let glyph = if selected {
                        "▶"
                    } else if marked {
                        "✓"
                    } else if row.choice.path(&p.lib).is_some_and(|path| {
                        crate::library::AUDIO.contains(&crate::library::extension(path).as_str())
                    }) {
                        "♫"
                    } else {
                        "▹"
                    };
                    c.text(
                        glyph,
                        l.x + 30.,
                        y + l.row / 2.,
                        20.,
                        14.,
                        if selected || marked { accent } else { fg },
                    );
                    52.
                }
                _ if selected => {
                    c.text("✓", l.x + 14., y + l.row / 2., 20., 14., accent);
                    36.
                }
                _ => 16.,
            };
            let has_context = row.choice.context(menu.panel).is_some();
            let submenu = matches!(row.choice, Choice::Show(_));
            let mut tail = if has_context {
                54.
            } else if submenu {
                32.
            } else {
                16.
            };
            let mut label = row.label.as_str();
            if matches!(
                menu.panel,
                Panel::Main
                    | Panel::OpenMedia
                    | Panel::Help
                    | Panel::Order
                    | Panel::Picture
                    | Panel::Audio
                    | Panel::Sub
            ) && let Some((name, key)) = label.split_once("   ")
            {
                label = name;
                let width = (key.chars().count() as f64 * 8. + 8.).min(l.w * 0.52);
                self.layout.set_alignment(pango::Alignment::Right);
                c.text(
                    key,
                    w - tail - width,
                    y + l.row / 2.,
                    width,
                    12.,
                    if row.enabled || menu.panel == Panel::Help {
                        fg
                    } else {
                        colors.disabled
                    },
                );
                self.layout.set_alignment(pango::Alignment::Left);
                tail += width + 6.;
            }
            c.text(
                label,
                l.x + indent,
                y + l.row / 2.,
                l.w - indent - tail,
                14.,
                if !row.enabled && !matches!(row.choice, crate::menu::Choice::Note) {
                    colors.disabled
                } else if destructive {
                    colors.danger
                } else if selected {
                    accent
                } else {
                    fg
                },
            );
            if submenu {
                c.text(
                    "›",
                    w - 23.,
                    y + l.row / 2.,
                    20.,
                    20.,
                    if row.enabled { fg } else { colors.disabled },
                );
            } else if has_context {
                c.text("•••", w - 38., y + l.row / 2., 32., 15., fg)
            }
        }
        let pages = rows.len().div_ceil(l.capacity).max(1);
        if pages > 1 {
            for (i, text) in [
                "‹ 上页".into(),
                format!("{} / {pages}", menu.scroll / l.capacity + 1),
                "下页 ›".into(),
            ]
            .iter()
            .enumerate()
            {
                c.text(
                    text,
                    l.x + 16. + i as f64 * l.w / 3.,
                    h - 20.,
                    l.w / 3. - 16.,
                    13.,
                    fg,
                );
            }
        }

        if let Some(index) = menu.hovered
            && let Some(path) = rows.get(index).and_then(|row| row.choice.path(&p.lib))
            && let Some((x, y, width)) = l.path_hint(index.saturating_sub(menu.scroll))
        {
            c.block(x, y, width, 30., colors.seek_row);
            self.layout.set_ellipsize(pango::EllipsizeMode::Middle);
            c.text(
                &path.to_string_lossy(),
                x + 10.,
                y + 15.,
                width - 20.,
                13.,
                fg,
            );
            self.layout.set_ellipsize(pango::EllipsizeMode::End);
        }
        self.cr.restore()?;
        Ok(())
    }
}
