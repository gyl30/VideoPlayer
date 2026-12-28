use super::{Choice, Menu, Panel};
use crate::{Player, view::Layout};
use std::time::{Duration, Instant};

impl Panel {
    pub(crate) fn is_popup(self) -> bool {
        matches!(self, Self::Main | Self::Speed | Self::History) || self.is_submenu()
    }

    pub(crate) fn is_submenu(self) -> bool {
        matches!(
            self,
            Self::Order | Self::Chapters | Self::Audio | Self::Sub | Self::Picture | Self::Theme
        )
    }
}

impl Menu {
    pub(crate) fn cancel_hover(&mut self) {
        self.pending = None;
    }
    fn schedule_hover(&mut self, index: Option<usize>) {
        if self.pending.map(|(row, _)| row) != index {
            self.pending = index.map(|row| (row, Instant::now() + Duration::from_millis(225)));
        }
    }

    fn submenu_at(&self, index: usize) -> Option<Panel> {
        let row = self.rows_cache.as_ref()?.get(index)?;
        match row.choice {
            Choice::Show(panel) if row.enabled && panel.is_submenu() => Some(panel),
            _ => None,
        }
    }
}

impl Player {
    pub(super) fn parent_row(&self, x: f64, y: f64) -> Option<usize> {
        let main = self.menu.main.as_deref()?;
        if !Layout::side_fits(self.size.0 as f64, self.menu.panel) {
            return None;
        }
        if Layout::new(self).hit(x, y).is_some() {
            return None;
        }
        let root = Layout::for_menu(self, main);
        root.hit(x, y)
            .filter(|&i| i < root.capacity)
            .map(|i| i + main.first_row())
    }

    pub(crate) fn hover_menu(&mut self, index: Option<usize>, x: f64, y: f64) {
        if self.menu.pointer.replace((x, y)) == Some((x, y)) && self.menu.keyboard_focus {
            return;
        }
        self.dirty |= self.menu.hovered != index || self.menu.keyboard_focus;
        self.menu.keyboard_focus = false;
        self.menu.hovered = index;
        if let Some(target) = self.parent_row(x, y) {
            let anchor = self.menu.main.as_ref().and_then(|main| main.focus);
            self.menu
                .schedule_hover((Some(target) != anchor).then_some(target));
            return;
        }
        if self.menu.panel != Panel::Main && !self.menu.panel.is_submenu() {
            return;
        }
        self.focus_popup_row(index);
        let target = index.filter(|&i| {
            self.menu
                .submenu_at(i)
                .is_some_and(|panel| Layout::side_fits(self.size.0 as f64, panel))
        });
        self.menu.schedule_hover(target);
    }

    fn focus_popup_row(&mut self, index: Option<usize>) {
        self.cache_rows();
        if let Some(i) = index {
            self.menu.focus = self
                .menu
                .rows_cache
                .as_ref()
                .and_then(|rows| rows.get(i))
                .filter(|row| row.enabled)
                .map(|_| i);
        }
    }

    pub(crate) fn poll_submenu(&mut self, now: Instant) {
        let Some((i, deadline)) = self.menu.pending else {
            return;
        };
        if now < deadline {
            return;
        }
        self.menu.cancel_hover();
        if self.menu.main.is_some() {
            self.back_panel();
            self.menu.hovered = Some(i);
        }
        self.focus_popup_row(Some(i));
        if let Some(panel) = self.menu.submenu_at(i)
            && Layout::side_fits(self.size.0 as f64, panel)
        {
            self.push_panel(panel);
        }
    }
}
