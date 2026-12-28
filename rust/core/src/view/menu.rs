use super::{Canvas, Layout, Panel, Player, Result, pango};
use crate::menu::{Choice, Menu, Row};

impl Layout {
    pub(super) const PADDING: f64 = 7.;
    pub(super) const SEPARATOR: f64 = 13.;

    pub(crate) fn history_width(rows: &[Row]) -> f64 {
        use pango::prelude::FontMapExt;
        let context = pangocairo::FontMap::default().create_context();
        let layout = pango::Layout::new(&context);
        layout.set_font_description(Some(&Canvas::font(12.)));
        let width = rows
            .iter()
            .map(|row| {
                layout.set_text(&row.label);
                layout.pixel_size().0
            })
            .max()
            .unwrap_or(0);
        f64::from(width) + 62.
    }

    pub(super) fn menu_separators(menu: &Menu) -> [Option<usize>; 2] {
        let Some(rows) = &menu.rows_cache else {
            return [None; 2];
        };
        let mut targets = rows.iter().enumerate().filter_map(|(line, row)| {
            let separates = matches!(
                (&menu.panel, &row.choice),
                (Panel::Main, Choice::Show(Panel::History))
                    | (Panel::History, Choice::Show(Panel::ConfirmClear))
                    | (Panel::Order, Choice::Do(crate::Action::LoopMark))
                    | (
                        Panel::Picture,
                        Choice::Do(crate::Action::Step(false)) | Choice::Deinterlace
                    )
                    | (Panel::Audio, Choice::Delay(true, -100))
                    | (Panel::Sub, Choice::Pick(_))
            ) || menu.panel == Panel::Sub && line == 1;
            (separates && line > 0).then_some(line)
        });
        [targets.next(), targets.next()]
    }

    pub(super) fn row_top(&self, row: usize) -> f64 {
        let count = self
            .separators
            .iter()
            .flatten()
            .filter(|&&i| i <= row)
            .count();
        self.rows_top + self.row * row as f64 + Self::SEPARATOR * count as f64
    }

    pub(super) const MAIN_WIDTH: f64 = 250.;
    pub(super) const GAP: f64 = 6.;
    pub(super) fn submenu_width(panel: Panel) -> f64 {
        match panel {
            Panel::Chapters => 340.,
            Panel::Order => 198.,
            Panel::Theme => 174.,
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
        let y = self.row_top(row);
        (width >= 96.).then_some((self.x - width - 8., y, width))
    }
}

impl Canvas {
    fn rounded_rect(&self, x: f64, y: f64, w: f64, h: f64, radius: f64) {
        use std::f64::consts::FRAC_PI_2;
        self.cr.new_sub_path();
        let r = radius.min(w / 2.).min(h / 2.).max(0.);
        for (cx, cy, angle) in [
            (x + w - r, y + r, -1.),
            (x + w - r, y + h - r, 0.),
            (x + r, y + h - r, 1.),
            (x + r, y + r, 2.),
        ] {
            self.cr
                .arc(cx, cy, r, angle * FRAC_PI_2, (angle + 1.) * FRAC_PI_2);
        }
        self.cr.close_path();
    }

    fn popup_row(&self, p: &Player, menu: &Menu, l: &Layout, row: &Row, i: usize) -> Result<()> {
        let colors = p.state.colors();
        let dark = p.lib.theme == "dark";
        let index = Some(i + menu.first_row());
        let active = row.enabled
            && (menu.hovered == index
                || (menu.keyboard_focus && menu.focus == index && menu.hovered.is_none()));
        let y = l.row_top(i);
        let center = (y + l.row / 2.).floor();
        let right = l.x + l.w;
        if l.separators.contains(&Some(i)) {
            self.block(l.x + 15., y - 7., l.w - 30., 1., colors.splitter_border);
        }
        if active || row.selected {
            self.rounded_rect(l.x + 8., y + 1., l.w - 16., l.row - 2., 6.);
            self.color(match (dark, row.selected) {
                (true, true) => 0x1b3c2b,
                (true, false) => 0x2a2a2a,
                (false, _) => colors.selected,
            });
            self.cr.fill()?;
        }
        if row.selected {
            self.color(colors.accent);
            self.cr
                .arc(l.x + 20., center, 4., 0., std::f64::consts::TAU);
            self.cr.fill()?;
        }
        let color = if !row.enabled {
            if dark { 0x676767 } else { colors.disabled }
        } else if dark && (active || row.selected) {
            0xffffff
        } else {
            colors.text
        };
        let indent = if matches!(menu.panel, Panel::History | Panel::OpenMedia) {
            36.
        } else {
            52.
        };
        let mut end = right - 26.;
        let mut label = row.label.as_str();
        if matches!(
            menu.panel,
            Panel::Main | Panel::Order | Panel::Picture | Panel::Audio | Panel::Sub
        ) && let Some((name, key)) = label.split_once("   ")
        {
            label = name;
            let key_width = match menu.panel {
                Panel::Main => 77.,
                Panel::Order => 7.,
                Panel::Picture | Panel::Sub => 36.,
                _ => 54.,
            };
            self.text(key, end - key_width, center, key_width + 3., 12., color);
            end -= key_width + 5.;
        }
        self.bold(!matches!(
            row.choice,
            Choice::Rate(_) | Choice::Recent(_) | Choice::Track(..)
        ));
        self.text(label, l.x + indent, center, end - l.x - indent, 12., color);
        self.bold(false);
        if matches!(row.choice, Choice::Show(panel) if panel.is_submenu()) {
            self.color_alpha(colors.text, if row.enabled { 170 } else { 95 });
            self.cr.move_to(right - 16., center - 4.);
            self.cr.line_to(right - 12., center);
            self.cr.line_to(right - 16., center + 4.);
            self.cr.close_path();
            self.cr.fill()?;
        }
        Ok(())
    }

    pub(super) fn menu(&self, p: &Player, menu: &Menu) -> Result<()> {
        if let Some(main) = menu.main.as_deref()
            && Layout::side_fits(p.size.0 as f64, menu.panel)
        {
            self.menu(p, main)?;
        }
        let l = Layout::for_menu(p, menu);
        if p.toolbar_parent(menu.panel).is_none() {
            self.menu_body(p, menu, &l)?;
        }
        let rows = menu.rows_cache.as_ref().unwrap();
        if let Some(index) = menu.hovered
            && let Some(text) = rows.get(index).and_then(|row| row.choice.tooltip(&p.lib))
            && let Some((x, y, width)) = l.tooltip_rect(
                index.saturating_sub(menu.first_row()),
                &text,
                super::overlay_bottom(p),
            )
        {
            let (_, fg, _, _) = crate::palette(&p.lib.theme);
            self.cr.save()?;
            self.cr.translate(l.offset, l.top);
            self.block(x, y, width, 30., p.state.colors().seek_row);
            self.layout.set_ellipsize(pango::EllipsizeMode::Middle);
            self.text(&text, x + 10., y + 15., width - 20., 13., fg);
            self.layout.set_ellipsize(pango::EllipsizeMode::End);
            self.cr.restore()?;
        }
        Ok(())
    }
    pub(super) fn menu_body(&self, p: &Player, menu: &Menu, l: &Layout) -> Result<()> {
        let c = self;
        let colors = p.state.colors();
        let (bg, fg, accent, hover) = crate::palette(&p.lib.theme);
        if menu.panel == Panel::Help {
            return self.help_dialog(p, menu, l);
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
        let popup = l.rows_top == Layout::PADDING;
        if popup {
            c.rounded_rect(l.x, 0., l.w, h, 8.);
            c.color(if p.lib.theme == "dark" {
                0x2f2f2f
            } else {
                colors.splitter_border
            });
            c.cr.fill()?;
            c.rounded_rect(l.x + 1., 1., l.w - 2., h - 2., 7.);
            c.color(bg);
            c.cr.fill()?;
        } else {
            c.block(l.x, 0., l.w, h, bg);
        }
        if menu.panel == Panel::List {
            c.list_header(p, menu, rows, l)?;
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
            c.list_bar(p, menu, l)?;
        }
        for (i, row) in rows
            .iter()
            .skip(menu.first_row())
            .take(l.capacity)
            .enumerate()
        {
            if menu.panel.is_popup() {
                c.popup_row(p, menu, l, row, i)?;
                continue;
            }
            let y = l.row_top(i);
            let selected = row.selected;
            if menu.panel == Panel::List {
                c.list_row(p, menu, row, l, i)?;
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
            if hovered || selected {
                c.block(l.x + 6., y, l.w - 12., l.row, hover)
            }
            if focused && menu.hovered.is_none() {
                c.color(accent);
                c.cr.set_line_width(2.);
                c.cr.rectangle(l.x + 7., y + 1., l.w - 14., l.row - 2.);
                c.cr.stroke()?;
            }
            let indent = if selected {
                c.text("✓", l.x + 14., y + l.row / 2., 20., 16., accent);
                36.
            } else {
                16.
            };
            let has_context = row.choice.context(menu.panel).is_some();
            let submenu = matches!(row.choice, Choice::Show(panel) if menu.panel.is_playlist() || panel.is_submenu());
            let tail = if has_context {
                54.
            } else if submenu {
                32.
            } else {
                16.
            };
            c.text(
                &row.label,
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

        self.cr.restore()?;
        Ok(())
    }
}

impl Player {
    pub(super) fn toolbar_parent(&self, panel: Panel) -> Option<u32> {
        #[cfg(target_os = "linux")]
        if !self.state.fullscreen
            && !self.desktop.popup.disabled
            && matches!(panel, Panel::Main | Panel::Speed | Panel::OpenMedia)
        {
            return self.x11_parent();
        }
        #[cfg(not(target_os = "linux"))]
        let _ = panel;
        None
    }
}
