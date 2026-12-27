use super::{Canvas, Layout, Panel, Player, Result, pango};
use crate::menu::{Choice, Menu};

impl Layout {
    pub(super) const MAIN_WIDTH: f64 = 250.;
    pub(super) const GAP: f64 = 6.;
    pub(super) fn submenu_width(panel: Panel) -> f64 {
        match panel {
            Panel::Chapters => 340.,
            Panel::Order => 200.,
            _ => 264.,
        }
    }
    pub(crate) fn side_fits(width: f64, panel: Panel) -> bool {
        width >= Self::MAIN_WIDTH + Self::submenu_width(panel) + Self::GAP * 2.
    }

    fn tooltip_rect(&self, row: usize, text: &str, bottom: f64) -> Option<(f64, f64, f64)> {
        let desired = (24. + text.chars().take(40).count() as f64 * 13.).min(540.);
        let below = bottom - self.h >= 36.;
        if below || (self.x < desired + 18. && self.top >= 36.) {
            let width = (self.surface_width - 20.).clamp(1., desired);
            let x = (self.x + (self.w - width) / 2.).clamp(0., self.surface_width - width);
            let y = if below { self.h - self.top + 6. } else { -36. };
            return Some((x, y, width));
        }
        let width = (self.x - 18.).min(desired);
        let y = self.rows_top + row as f64 * self.row;
        (width >= 96.).then_some((self.x - width - 8., y, width))
    }
}

impl Canvas {
    pub(super) fn menu(&self, p: &Player, menu: &Menu) -> Result<()> {
        if let Some(main) = menu.main.as_deref()
            && Layout::side_fits(p.size.0 as f64, menu.panel)
        {
            self.menu(p, main)?;
        }
        let c = self;
        let colors = p.state.colors();
        let (bg, fg, accent, hover) = crate::palette(&p.lib.theme);
        let l = Layout::for_menu(p, menu);
        if menu.panel == Panel::Help {
            return self.help_dialog(p, menu, &l);
        }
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
            Panel::ListActions(i) | Panel::ListContext(i) => &p.lib.lists[i].name,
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
            Panel::Picture => "画面",
            Panel::Item(_) | Panel::FileContext(_) => "管理文件",
            Panel::Help | Panel::Closed => unreachable!(),
        };
        c.block(l.x, 0., l.w, h, bg);
        if menu.panel == Panel::List {
            c.list_header(p, menu, rows, &l)?;
        } else if l.rows_top >= 44. {
            c.block(l.x + 10., 42., l.w - 20., 1., colors.slider_groove);
            let inset = if menu.nested() {
                c.text("‹", l.x + 14., 20., 30., 26., fg);
                44.
            } else {
                16.
            };
            c.text(title, l.x + inset, 22., l.w - inset - 52., 17., accent);
            c.text("×", w - 32., 22., 30., 22., fg);
        }
        if rows.is_empty() {
            c.text("暂无可用条目", l.x + 16., 70., l.w - 32., 14., fg)
        }
        if menu.panel == Panel::List {
            c.list_bar(p, menu, &l)?;
        }
        for (i, row) in rows
            .iter()
            .skip(menu.first_row())
            .take(l.capacity)
            .enumerate()
        {
            let y = l.rows_top + l.row * i as f64;
            let selected = row.selected;
            if menu.panel == Panel::List {
                c.list_row(p, menu, row, &l, i)?;
                continue;
            }
            let hovered = menu.hovered == Some(i + menu.first_row()) && row.enabled;
            let focused = menu.focus == Some(i + menu.first_row()) && row.enabled;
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
            if hovered || selected {
                c.block(l.x + 6., y, l.w - 12., l.row, hover)
            }
            if focused && menu.hovered.is_none() {
                c.color(accent);
                c.cr.set_line_width(2.);
                c.cr.rectangle(l.x + 7., y + 1., l.w - 14., l.row - 2.);
                c.cr.stroke()?;
            }
            let aligned = menu.panel == Panel::Main || menu.panel.is_submenu();
            let indent = if aligned {
                if selected {
                    c.color(accent);
                    c.cr.arc(l.x + 19., y + l.row / 2., 4., 0., std::f64::consts::TAU);
                    c.cr.fill()?;
                }
                44.
            } else if selected {
                c.text("✓", l.x + 14., y + l.row / 2., 20., 16., accent);
                36.
            } else {
                16.
            };
            let has_context = row.choice.context(menu.panel).is_some();
            let submenu = matches!(row.choice, Choice::Show(panel) if menu.panel.is_playlist() || panel.is_submenu());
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
                    if row.enabled { fg } else { colors.disabled },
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
                } else if selected && !aligned {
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
        let pages = rows
            .len()
            .saturating_sub(menu.pinned())
            .div_ceil(l.capacity)
            .max(1);
        if menu.panel != Panel::List && pages > 1 {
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
            && let Some(text) = rows.get(index).and_then(|row| row.choice.tooltip(&p.lib))
            && let Some((x, y, width)) = l.tooltip_rect(
                index.saturating_sub(menu.first_row()),
                &text,
                super::overlay_bottom(p),
            )
        {
            c.block(x, y, width, 30., colors.seek_row);
            self.layout.set_ellipsize(pango::EllipsizeMode::Middle);
            c.text(&text, x + 10., y + 15., width - 20., 13., fg);
            self.layout.set_ellipsize(pango::EllipsizeMode::End);
        }
        self.cr.restore()?;
        Ok(())
    }
}
