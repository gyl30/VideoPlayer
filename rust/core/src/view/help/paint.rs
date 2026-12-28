use super::*;
use pangocairo::pango::Alignment;
use std::f64::consts::TAU;

struct Colors {
    background: u32,
    border: u32,
    main: u32,
    secondary: u32,
    heading: u32,
    field: u32,
    focus: u32,
    key: u32,
    rim: u32,
    radius: f64,
    bold: bool,
    rounded_field: bool,
}

impl Colors {
    fn theme(theme: &str) -> Self {
        let (background, border, main, secondary, heading, field, focus, key, rim, radius) =
            match theme {
                "light" => (
                    0xffffff, 0xb0b4b8, 0x1a1a1a, 0x1a1a1a, 0x076938, 0xffffff, 0x07843f, 0xf1f4f6,
                    0xbbc4cc, 5.,
                ),
                "xp" => (
                    0xece9d8, 0x0855dd, 0, 0, 0x003c9a, 0xffffff, 0x316ac5, 0xfffef9, 0x8b98a6, 2.,
                ),
                "macos" => (
                    0xededed, 0x6f6f6f, 0x1a1a1a, 0x1a1a1a, 0x1d4f91, 0xffffff, 0x1d62c4, 0xfafafa,
                    0xababab, 5.,
                ),
                _ => (
                    0x191c21, 0x303640, 0xedf0f5, 0xc1cad6, 0x63dfa8, 0x242931, 0x41da98, 0x2c323b,
                    0x47505c, 5.,
                ),
            };
        Self {
            background,
            border,
            main,
            secondary,
            heading,
            field,
            focus,
            key,
            rim,
            radius,
            bold: theme == "dark",
            rounded_field: matches!(theme, "dark" | "light"),
        }
    }
}

impl Canvas {
    pub(in crate::view) fn help_dialog(&self, p: &Player, menu: &Menu, l: &Layout) -> Result<()> {
        let theme = p.lib.theme.as_str();
        let help = &menu.help;
        let c = Colors::theme(theme);
        let r = l.rect();
        let frame = help.frame;
        self.cr.save()?;
        self.cr.translate(r.x, r.y);
        self.cr.rectangle(0., 0., r.w, r.h);
        self.cr.clip();
        self.block(0., 0., r.w, r.h, c.border);
        let border = frame.max(1.);
        self.block(border, 0., r.w - border * 2., r.h - border, c.background);
        self.cr.save()?;
        self.cr.translate(0., frame);
        self.dialog_title(theme, r.w, help.close_hover, "快捷键说明")?;
        self.cr.restore()?;
        let rows: Vec<_> = help_rows(help.query()).collect();
        self.help_search(help, l, &c, rows.len())?;
        let y = l.rows_top + SEARCH;
        if rows.is_empty() {
            self.layout.set_alignment(Alignment::Center);
            self.text(
                "没有匹配的快捷键",
                0.,
                (r.h + y) / 2. - 10.,
                r.w,
                13.,
                c.secondary,
            );
            self.text(
                "请换个功能名或按键试试",
                0.,
                (r.h + y) / 2. + 10.,
                r.w,
                13.,
                c.secondary,
            );
            self.layout.set_alignment(Alignment::Left);
        } else {
            let scrollbar = l.scrollbar(help);
            let right = r.w - frame - 12. - if scrollbar.is_some() { 14. } else { 0. };
            let left = frame + 18.;
            let col = if l.wide() {
                (right - left - 36.) / 2.
            } else {
                right - left
            };
            let start = y + 2.
                - scrollbar
                    .as_ref()
                    .map_or(0., |bar| help.scroll.min(bar.last));
            let mut tops = [start; 2];
            let mut group = "";
            self.cr.save()?;
            self.cr.rectangle(0., y, r.w, r.h - y - border);
            self.cr.clip();
            for row in rows {
                let index = if l.wide() { row.column } else { 0 };
                let x = left + index as f64 * (col + 36.);
                let top = &mut tops[index];
                if row.group != group {
                    group = row.group;
                    self.bold(true);
                    self.text(
                        group,
                        x + 4.,
                        *top + help.heading / 2.,
                        col - 8.,
                        13.,
                        c.heading,
                    );
                    self.bold(false);
                    *top += help.heading;
                }
                if *top + ROW >= y && *top < r.h {
                    let mid = *top + 17.;
                    self.help_row(&row, &c, x, x + col, mid)?;
                }
                *top += ROW;
            }
            self.cr.restore()?;
            if help.list_focus {
                self.block(frame, y, 2., r.h - y - frame, c.focus);
            }
            if let Some(bar) = scrollbar {
                let hot = help.track_hover || matches!(help.drag, Some(Drag::Scrollbar(_)));
                let x = r.w - frame - 14.;
                let y = bar.top - r.y;
                if matches!(theme, "xp" | "macos") {
                    let (rim, colors) = match (theme, hot) {
                        ("xp", false) => (0x9ab0e8, [0xd2defc, 0xc1d3fb, 0xadc3f4]),
                        ("xp", true) => (0x9ab0e8, [0xe6eeff, 0xd7e3fd, 0xc8d8fc]),
                        (_, false) => (0x4a7fb8, [0xb9dbf8, 0x6fabe8, 0xa5d0f6]),
                        (_, true) => (0x4a7fb8, [0xcde6fb, 0x86bbef, 0xbbddfa]),
                    };
                    let gradient = cairo::LinearGradient::new(x, y, x + 9., y);
                    for (pos, rgb) in [0., if theme == "xp" { 0.5 } else { 0.45 }, 1.]
                        .into_iter()
                        .zip(colors)
                    {
                        let [_, r, g, b] = u32::to_be_bytes(rgb);
                        gradient.add_color_stop_rgb(
                            pos,
                            r as f64 / 255.,
                            g as f64 / 255.,
                            b as f64 / 255.,
                        );
                    }
                    let radius = if theme == "xp" { 2. } else { 0. };
                    self.rounded_rect(x, y, 9., bar.size, radius);
                    self.color(rim);
                    self.cr.fill()?;
                    self.rounded_rect(x + 1., y + 1., 7., bar.size - 2., radius - 1.);
                    self.cr.set_source(&gradient)?;
                } else {
                    if c.bold {
                        self.color_alpha(0xffffff, if hot { 91 } else { 61 });
                    } else {
                        self.color_alpha(0, if hot { 112 } else { 71 });
                    }
                    self.rounded_rect(x, y, 9., bar.size, 4.);
                }
                self.cr.fill()?;
            }
        }
        for row in 0..3 {
            for column in 0..=row {
                self.block(
                    r.w - 4. - column as f64 * 3.,
                    r.h - 10. + row as f64 * 3.,
                    1.,
                    1.,
                    c.secondary,
                );
            }
        }
        self.cr.restore()?;
        Ok(())
    }

    fn help_row(
        &self,
        row: &player_ui::shortcuts::HelpRow,
        c: &Colors,
        x: f64,
        right: f64,
        mid: f64,
    ) -> Result<()> {
        let mut edge = right;
        for (i, combo) in row.keys.rsplit(" / ").enumerate() {
            if i != 0 {
                self.text(" / ", edge - 19., mid, 14., 13., c.secondary);
                edge -= 23.;
            }
            for (j, key) in combo.rsplit('+').enumerate() {
                if j != 0 {
                    self.text("+", edge - 16., mid, 12., 13., c.secondary);
                    edge -= 22.;
                }
                if c.bold {
                    self.emphasize_non_ascii(key);
                }
                let w = self.help_width(key, 13.).max(12.)
                    + 14.
                    + f64::from(matches!(key, "PageUp" | "PageDown"));
                edge -= w;
                self.rounded_rect(edge, mid - 11., w, 23., c.radius);
                self.color(c.rim);
                self.cr.fill()?;
                self.rounded_rect(edge + 1., mid - 10., w - 2., 20., c.radius - 1.);
                self.color(c.key);
                self.cr.fill()?;
                self.layout.set_alignment(Alignment::Center);
                self.text(key, edge, mid, w, 13., c.main);
                self.layout.set_alignment(Alignment::Left);
                self.bold(false);
            }
        }
        if c.bold {
            self.emphasize_non_ascii(row.label);
        }
        self.text(row.label, x, mid + 1., edge - x - 5., 14., c.main);
        self.bold(false);
        Ok(())
    }

    fn help_width(&self, text: &str, px: f64) -> f64 {
        self.set_font_size(px);
        self.layout.set_width(-1);
        self.layout.set_text(text);
        self.layout.pixel_size().0.into()
    }

    fn help_search(&self, help: &HelpWindow, l: &Layout, c: &Colors, count: usize) -> Result<()> {
        let top = l.rows_top + 12.;
        let left = 18. + help.frame;
        let end = (l.w - 67. - help.frame).max(left + 4.);
        let mid = top + 17.;
        let radius = if c.rounded_field { 6. } else { 0. };
        self.rounded_rect(left, top, end - left, 34., radius);
        self.color(if help.searching() { c.focus } else { c.rim });
        self.cr.fill()?;
        self.rounded_rect(left + 1., top + 1., end - left - 2., 32., radius - 1.);
        self.color(c.field);
        self.cr.fill()?;
        self.color(c.main);
        self.cr.set_line_width(1.2);
        self.cr.arc(left + 14., mid - 1., 4.5, 0., TAU);
        self.cr.move_to(left + 17., mid + 2.);
        self.cr.line_to(left + 21., mid + 6.);
        self.cr.stroke()?;
        self.layout.set_alignment(Alignment::Right);
        self.text(
            &format!("{count} 项"),
            end + 5.,
            mid + 1.,
            44.,
            13.,
            c.secondary,
        );
        self.layout.set_alignment(Alignment::Left);
        self.cr.save()?;
        let x = left + 35.;
        self.cr
            .rectangle(x - 1., top + 1., (end - x - 26.).max(1.), 32.);
        self.cr.clip();
        let width = (end - x - 28.).max(1.);
        let caret = self.help_width(&help.query[..help.cursor], 14.);
        let shift = (caret - width).max(0.);
        if help.query.is_empty() {
            if c.bold {
                self.bold(true);
            }
            self.text("搜索功能或按键", x, mid, width, 14., c.main);
            self.bold(false);
        } else {
            let full = self.help_width(&help.query, 14.);
            if help.selected {
                self.block(
                    x - shift,
                    mid - 9.,
                    full,
                    18.,
                    if c.bold { 0x235648 } else { c.focus },
                );
            }
            self.text(
                &help.query,
                x - shift,
                mid,
                full + 1.,
                14.,
                if help.selected { 0xffffff } else { c.main },
            );
        }
        if help.searching() && !help.selected {
            self.block(x + caret - shift - 1., mid - 8., 1., 17., c.main);
        }
        self.cr.restore()?;
        if !help.query.is_empty() {
            self.text("×", end - 20., mid, 18., 16., c.secondary);
        }
        Ok(())
    }
}
