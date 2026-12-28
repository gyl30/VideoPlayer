use super::{Filter, Focus, MediaBrowser};
use player_ui::title;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Control {
    Close,
    Open,
    Folder,
    Back,
    Forward,
    Up,
    Create,
    List,
    Details,
    Home,
    Computer,
    Location,
    Name,
    FilterMenu,
    Option(Filter),
    Row(usize),
    Column(usize),
}

pub(crate) use crate::geometry::Rect;

pub(crate) struct Layout {
    pub bounds: Rect,
    pub files: Rect,
    pub row_height: f64,
    pub scroll: usize,
    pub rows: usize,
    pub header: f64,
    pub columns: usize,
    pub title: title::Layout,
    size: (u32, u32),
}

impl Layout {
    pub fn new(browser: &MediaBrowser, size: (u32, u32), theme: &str) -> Self {
        let title = title::Layout::for_theme(theme);
        let (w, h) = (size.0.min(800) as f64, size.1.min(540) as f64);
        let dx = size.0 as f64 - w;
        let dy = size.1 as f64 - h;
        let (x, y) = browser
            .origin
            .unwrap_or(((dx / 2.).floor(), (dy / 2.).floor()));
        let compact = h < 370.;
        let top = title.height as f64 + if compact { 44. } else { 60. };
        let height = (h - top - if compact { 111. } else { 158. }).max(1.);
        let row_height = if compact { 26. } else { 36. };
        let header = if browser.details { row_height } else { 0. };
        let rows = ((height - header) / row_height).floor().max(1.) as usize;
        let columns = if browser.details {
            1
        } else {
            ((w - 130.) / 202.).floor().max(1.) as usize
        };
        let scroll = browser
            .scroll
            .min(browser.len().saturating_sub(rows * columns));
        Self {
            bounds: Rect(x.clamp(0., dx), y.clamp(0., dy), w, h),
            header,
            files: Rect(108., top, (w - 124.).max(1.), height),
            row_height,
            scroll,
            rows,
            columns,
            title,
            size,
        }
    }

    pub fn capacity(&self) -> usize {
        self.rows * self.columns
    }

    pub fn rect(&self, c: Control) -> Rect {
        use Control::*;
        let Rect(_, _, w, h) = self.bounds;
        let Rect(x, y, width, _) = self.files;
        let compact = h < 370.;
        let base = y - if compact { 38. } else { 46. };
        let high = if compact { 30. } else { 36. };
        let line = if compact { 34. } else { 46. };
        let bottom = h - if compact { 37. } else { 56. };
        match c {
            Close => Rect(w - 95., bottom, 78., high + 2.),
            Open => Rect(w - 203., bottom, 100., high + 2.),
            Folder => Rect(17., bottom, 128., high + 2.),
            Name => Rect(78., bottom - line * 2., w - 104., high),
            FilterMenu => Rect(78., bottom - line, w - 104., high),
            Option(filter) => {
                let i = Filter::OPTIONS
                    .iter()
                    .position(|&f| f == filter)
                    .unwrap_or(0);
                Rect(78., bottom - line - 32. * (4 - i) as f64, w - 104., 32.)
            }
            Back | Forward | Up | Create | List | Details => {
                let i = Self::TOOLS.iter().position(|&t| t == c).unwrap_or(0);
                Rect(
                    w - 258. + i as f64 * 42.,
                    base + (high - 32.) * 0.5,
                    32.,
                    32.,
                )
            }
            Computer | Home => Rect(17., y + 1. + if c == Home { 36. } else { 0. }, 85., 36.),
            Location => Rect(78., base, w - 346., high),
            Column(i) => {
                let start = [0., width - 418., width - 320., width - 210., width];
                Rect(x + start[i], y, start[i + 1] - start[i], self.row_height)
            }
            Row(index) => {
                let offset = index.saturating_sub(self.scroll);
                let column_width = (width - 10.) / self.columns as f64;
                let row = offset % self.rows;
                Rect(
                    x + (offset / self.rows) as f64 * column_width,
                    y + 1. + self.header + row as f64 * self.row_height,
                    column_width,
                    self.row_height,
                )
            }
        }
    }

    pub const TOOLS: [Control; 6] = [
        Control::Back,
        Control::Forward,
        Control::Up,
        Control::Create,
        Control::List,
        Control::Details,
    ];

    pub fn visible(&self, browser: &MediaBrowser) -> std::ops::Range<usize> {
        self.scroll..(self.scroll + self.capacity()).min(browser.len())
    }

    pub fn scrollbar(&self, count: usize) -> Option<(Rect, Rect)> {
        let Rect(x, y, w, h) = self.files;
        let height = h - self.header - 6.;
        if count <= self.capacity() || height < 16. {
            return None;
        }
        let thumb = (height * self.capacity() as f64 / count as f64).max(12.);
        let top = (height - thumb) * self.scroll as f64 / (count - self.capacity()) as f64;
        let track = Rect(x + w - 10., y + self.header + 3., 10., height);
        Some((track, Rect(track.0 + 1., track.1 + top, 7., thumb)))
    }

    pub fn hit(&self, browser: &MediaBrowser, x: f64, y: f64) -> Option<Control> {
        use Control::*;
        let Rect(left, top, w, _) = self.bounds;
        let (x, y) = (x * self.size.0 as f64 - left, y * self.size.1 as f64 - top);
        if browser.focus == Focus::Filters {
            return Filter::OPTIONS
                .into_iter()
                .map(Option)
                .find(|&c| self.rect(c).contains(x, y));
        }
        if self.title.dialog_close(w).contains(&x) && (0. ..self.title.height as f64).contains(&y) {
            return Some(Close);
        }
        [
            Open, Close, Folder, Name, Location, FilterMenu, Computer, Home,
        ]
        .into_iter()
        .chain(Self::TOOLS)
        .chain((0..if browser.details { 4 } else { 0 }).map(Column))
        .chain(self.visible(browser).map(Row))
        .find(|&c| self.rect(c).contains(x, y))
    }
}
