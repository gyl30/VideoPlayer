use super::{Canvas, Layout, Player, Result, pango};
use crate::menu::Menu;
use player_ui::{SurfaceEvent, layout::BAR_HEIGHT, title};

const TITLE: f64 = 44.;
const ROW: f64 = 34.;

impl Layout {
    pub(super) fn help_dialog(p: &Player, width: f64, height: f64) -> Self {
        let w = width.min(520.);
        let h = height.min(420.);
        let center = if p.state.fullscreen {
            f64::from(p.size.1) / 2.
        } else {
            let title = title::Layout::for_theme(&p.lib.theme).height;
            (height + f64::from(BAR_HEIGHT) - f64::from(title)) / 2.
        };
        let top = (center - h / 2.).clamp(0., height - h);
        Self {
            capacity: ((h - TITLE) / ROW).floor().max(1.) as usize,
            x: (width - w) / 2.,
            splitter: None,
            w,
            h: top + h,
            surface_width: width,
            surface_height: f64::from(p.size.1),
            rows_top: TITLE,
            row: ROW,
            top,
            offset: 0.,
        }
    }
    pub(crate) fn close_help(&self, x: f64, y: f64) -> bool {
        let right = self.x + self.w;
        self.x_range(right - TITLE, right).contains(&x)
            && (self.top..self.top + TITLE).contains(&(y * self.surface_height))
    }

    fn scrollbar(&self, menu: &Menu) -> Option<Scrollbar> {
        let count = menu.rows_cache.as_ref()?.len();
        let last = count.checked_sub(self.capacity)?;
        let length = self.h - self.top - TITLE - 8.;
        if last == 0 || length < 30. {
            return None;
        }
        let size = (length * self.capacity as f64 / count as f64).max(28.);
        let step = (length - size) / last as f64;
        let start = self.top + TITLE + 4.;
        Some(Scrollbar {
            start,
            top: start + step * menu.scroll as f64,
            size,
            step,
            last,
        })
    }

    pub(crate) fn help_pointer(
        &self,
        menu: &mut Menu,
        event: SurfaceEvent,
        x: f64,
        y: f64,
    ) -> bool {
        let Some(bar) = self.scrollbar(menu) else {
            return false;
        };
        let y = y * self.surface_height;
        let right = self.x + self.w;
        match event {
            SurfaceEvent::Down
                if self.x_range(right - 14., right).contains(&x)
                    && (bar.start..self.h).contains(&y) =>
            {
                menu.help_grab = Some(if (bar.top..bar.top + bar.size).contains(&y) {
                    y - bar.top
                } else {
                    bar.size / 2.
                });
            }
            SurfaceEvent::Move => {}
            _ => {
                menu.help_grab = None;
                return false;
            }
        }
        let Some(grab) = menu.help_grab else {
            return false;
        };
        let index = ((y - bar.start - grab) / bar.step).round() as usize;
        let old = menu.scroll;
        menu.scroll = index.min(bar.last);
        menu.scroll != old
    }
}

struct Scrollbar {
    start: f64,
    top: f64,
    size: f64,
    step: f64,
    last: usize,
}

impl Canvas {
    pub(super) fn help_dialog(&self, p: &Player, menu: &Menu, l: &Layout) -> Result<()> {
        let colors = p.state.colors();
        let right = l.x + l.w;
        let table = l.top + TITLE;
        let column = (l.w - 10.) / 2.;
        self.cr.save()?;
        self.cr.rectangle(l.x, l.top, l.w, l.h - l.top);
        self.cr.clip();
        self.block(l.x, l.top, l.w, l.h - l.top, colors.seek_row);
        self.block(l.x, l.top, l.w, TITLE, colors.background);
        self.text(
            "快捷键说明",
            l.x + 14.,
            l.top + 22.,
            l.w - 60.,
            14.,
            colors.text,
        );
        self.text("×", right - 31., l.top + 22., 28., 22., colors.text);
        let grid = colors.splitter_border;
        self.block(l.x + column, table, 1., l.h - table, grid);
        let rows = menu.rows_cache.as_ref().unwrap();
        for (i, row) in rows.iter().skip(menu.scroll).take(l.capacity).enumerate() {
            let y = table + ROW * i as f64;
            self.block(l.x, y, l.w, 1., grid);
            let (description, keys) = row.label.split_once("   ").unwrap_or((&row.label, ""));
            self.layout.set_alignment(pango::Alignment::Center);
            self.text(keys, l.x + 6., y + ROW / 2., column - 12., 13., colors.text);
            self.layout.set_alignment(pango::Alignment::Left);
            self.text(
                description,
                l.x + column + 10.,
                y + ROW / 2.,
                column - 16.,
                13.,
                colors.text,
            );
        }
        if let Some(bar) = l.scrollbar(menu) {
            self.color_alpha(colors.text, 72);
            self.cr.rectangle(right - 9., bar.top, 7., bar.size);
            self.cr.fill()?;
        }
        self.cr.restore()?;
        Ok(())
    }
}
