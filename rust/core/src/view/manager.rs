use super::{Canvas, Player, Result, dialog_style::DialogStyle, pango};
use crate::{
    geometry::Rect,
    library::Transfer,
    menu::{
        Choice, Row,
        editor::{Edit, Editor},
    },
};
use player_ui::title;

const ROW: f64 = 32.;

pub(crate) struct Manager {
    pub items: Vec<(Rect, Row)>,
    pub max_scroll: [usize; 3],
    pub capacity: usize,
    origin: (f64, f64),
    size: (f64, f64),
    screen: (u32, u32),
    columns: [Rect; 2],
    offsets: [usize; 3],
    dropdown: bool,
}

impl Manager {
    pub fn new(screen: (u32, u32), theme: &str, editor: &Editor) -> Self {
        use Edit::*;
        let w = f64::from(screen.0).min(920.);
        let h = f64::from(screen.1).min(560.);
        let title = title::Layout::for_theme(theme);
        let top = f64::from(title.height) + 10.;
        let column = ((w - 166.) / 2.).floor().max(1.);
        let right = w - column - 20.;
        let left = 20.;
        let body = (h - top - 150.).max(1.);
        let columns = [left, right].map(|x| Rect(x, top + 74., column, body));
        let capacity = ((body - 2.) / ROW).floor().max(1.) as usize;
        let lists = &editor.preview.lists;
        let source = editor.preview.list();
        let dest = editor.target_list();
        let max_scroll = [
            source.files.len(),
            dest.map_or(0, |l| l.files.len()),
            lists.len(),
        ]
        .map(|count| count.saturating_sub(capacity));
        let offsets = std::array::from_fn(|i| editor.scroll[i].min(max_scroll[i]));
        let mut items = vec![];
        let mut add = |rect, label: String, edit, enabled, selected| {
            items.push((
                rect,
                Row {
                    label,
                    choice: Choice::Edit(edit),
                    enabled,
                    selected,
                },
            ));
        };
        let close = title.dialog_close(w);
        add(
            Rect(close.start, 0., close.end - close.start, top - 10.),
            "关闭".into(),
            Close,
            true,
            false,
        );
        add(
            Rect(left + column - 78., top, 78., 30.),
            if !source.files.is_empty() && editor.selected.len() == source.files.len() {
                "取消全选"
            } else {
                "全选"
            }
            .into(),
            SelectAll,
            !source.files.is_empty(),
            false,
        );
        add(
            Rect(right + column - 94., top, 94., 30.),
            "新建列表".into(),
            New,
            true,
            false,
        );
        let list_name = |l: &crate::library::List| format!("{}  ({})", l.name, l.files.len());
        add(
            Rect(left, top + 34., column, 34.),
            list_name(source),
            Source,
            true,
            false,
        );
        add(
            Rect(right, top + 34., column, 34.),
            dest.map_or_else(|| "请选择目标列表".into(), list_name),
            Target,
            true,
            false,
        );
        let any = !editor.selected.is_empty();
        let transfer = any && dest.is_some_and(|l| l.id != source.id);
        let middle = w / 2. - 47.;
        for (offset, label, op) in [(-42., "复制", Transfer::Copy), (6., "移动", Transfer::Move)]
        {
            add(
                Rect(middle, h / 2. + offset, 94., 36.),
                label.into(),
                Send(op),
                transfer,
                false,
            );
        }
        add(
            Rect(middle, h / 2. + 54., 94., 32.),
            "列表设置".into(),
            Settings,
            !editor.changed(),
            false,
        );
        add(
            Rect(left, h - 52., 116., 36.),
            "从列表移除".into(),
            Remove,
            any,
            false,
        );
        add(
            Rect(w - 220., h - 52., 88., 36.),
            "取消".into(),
            Cancel,
            true,
            false,
        );
        add(
            Rect(w - 120., h - 52., 100., 36.),
            "保存更改".into(),
            Save,
            true,
            false,
        );
        for (i, path) in source
            .files
            .iter()
            .enumerate()
            .skip(offsets[0])
            .take(capacity)
        {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            add(
                Rect(
                    left + 1.,
                    top + 75. + (i - offsets[0]) as f64 * ROW,
                    column - 2.,
                    ROW,
                ),
                name,
                Mark(i),
                true,
                editor.selected.contains(path),
            );
        }
        if let Some(selector) = editor.dropdown {
            let x = if selector == Source { left } else { right };
            for (i, list) in lists.iter().enumerate().skip(offsets[2]).take(capacity) {
                let selected = if selector == Source {
                    i == editor.preview.active
                } else {
                    Some(i) == editor.target
                };
                add(
                    Rect(x, top + 68. + (i - offsets[2]) as f64 * ROW, column, ROW),
                    list_name(list),
                    Option(i),
                    true,
                    selected,
                );
            }
        }
        Self {
            items,
            origin: (
                ((f64::from(screen.0) - w) / 2.).floor(),
                ((f64::from(screen.1) - h) / 2.).floor(),
            ),
            size: (w, h),
            screen,
            columns,
            capacity,
            max_scroll,
            offsets,
            dropdown: editor.dropdown.is_some(),
        }
    }

    pub fn hit(&self, x: f64, y: f64) -> Option<Edit> {
        let (x, y) = (
            x * f64::from(self.screen.0) - self.origin.0,
            y * f64::from(self.screen.1) - self.origin.1,
        );
        let (_, row) = self
            .items
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))?;
        let Choice::Edit(edit) = row.choice else {
            return None;
        };
        (row.enabled
            && (!self.dropdown || matches!(edit, Edit::Source | Edit::Target | Edit::Option(_))))
        .then_some(edit)
    }
}

impl Canvas {
    pub(super) fn manager(&self, p: &Player, editor: &Editor) -> Result<()> {
        use Edit::*;
        let theme = &p.lib.theme;
        let s = DialogStyle::new(theme);
        let l = Manager::new(p.size, theme, editor);
        let (w, h) = l.size;
        self.cr.save()?;
        self.cr.translate(l.origin.0, l.origin.1);
        self.block(0., 0., w, h, s.bg);
        self.dialog_title(theme, w, editor.hover == Some(Close), "管理播放列表")?;
        self.block(0., h - 66., w, 1., s.border);
        let mut status = if editor.selected.is_empty() && !editor.changed() {
            "按住 Ctrl 或 Shift 可多选文件".to_owned()
        } else {
            format!("已选 {} 项", editor.selected.len())
        };
        if editor.changed() {
            status.push_str("  ·  未保存");
        }
        self.text(&status, 150., h - 34., w - 380., 13., s.fg);
        for (i, rect @ Rect(x, y, width, height)) in l.columns.into_iter().enumerate() {
            self.bold(true);
            self.text(
                ["来源列表", "目标列表"][i],
                x,
                y - 59.,
                width - 94.,
                14.,
                s.fg,
            );
            self.bold(false);
            self.field(rect, s.base, s.border, s.radius)?;
            let source = i == 0;
            let list = if source {
                Some(editor.preview.list())
            } else {
                editor.target_list()
            };
            if let Some(list) = list
                && !source
            {
                for (j, path) in list
                    .files
                    .iter()
                    .skip(l.offsets[i])
                    .take(l.capacity)
                    .enumerate()
                {
                    let label = path.file_name().unwrap_or_default().to_string_lossy();
                    let center = y + 17. + j as f64 * ROW;
                    self.dialog_icon(dialog_icon!("video-file"), x + 9., center, s.fg)?;
                    self.text(&label, x + 36., center, width - 46., 13., s.fg);
                }
            }
            if list.is_none_or(|l| l.files.is_empty()) {
                let label = if list.is_none() {
                    "点击「新建列表」创建目标"
                } else {
                    "列表为空"
                };
                self.layout.set_alignment(pango::Alignment::Center);
                self.text(label, x + 12., y + height / 2., width - 24., 13., s.fg);
                self.layout.set_alignment(pango::Alignment::Left);
            }
            if l.max_scroll[i] > 0 {
                let thumb =
                    (height * l.capacity as f64 / (l.capacity + l.max_scroll[i]) as f64).max(14.);
                self.block(
                    x + width - 6.,
                    y + (height - thumb) * l.offsets[i] as f64 / l.max_scroll[i] as f64,
                    4.,
                    thumb,
                    s.border,
                );
            }
        }
        for (rect @ Rect(x, y, width, height), row) in &l.items {
            let Choice::Edit(edit) = row.choice else {
                continue;
            };
            if edit == Close {
                continue;
            }
            let hover = editor.hover == Some(edit);
            let mut fg = if !row.enabled {
                p.state.colors().disabled
            } else if edit == Remove {
                p.state.colors().danger
            } else {
                s.fg
            };
            let mut space = *width;
            match edit {
                Mark(_) | Option(_) => {
                    if row.selected {
                        fg = s.on_selected;
                    }
                    let bg = if row.selected {
                        s.selected
                    } else if hover {
                        s.hover
                    } else {
                        s.base
                    };
                    self.block(*x, *y, width - 6., *height, bg);
                    space -= 6.;
                }
                Save => fg = self.media_button(theme, (*x, *y, *width, *height), hover)?,
                SelectAll | New | Settings => {
                    if row.enabled {
                        fg = s.accent
                    }
                }
                _ => self.field(
                    *rect,
                    if hover { s.hover } else { s.control },
                    s.border,
                    s.radius,
                )?,
            }
            if editor.focus == Some(edit) {
                self.rounded_rect(x + 1.5, y + 1.5, space - 3., height - 3., s.radius);
                self.color(s.accent);
                self.cr.set_line_width(1.);
                self.cr.stroke()?;
            }
            if matches!(edit, Source | Target) {
                self.text("⌄", x + width - 24., y + height / 2., 20., 16., fg);
                space -= 20.;
            }
            if !matches!(edit, Mark(_) | Option(_) | Source | Target) {
                self.layout.set_alignment(pango::Alignment::Center);
            }
            let icon = match edit {
                Mark(_) => Some(dialog_icon!("video-file")),
                Source | Target | Option(_) => Some(dialog_icon!("playlist-folder")),
                Send(Transfer::Copy) => Some(dialog_icon!("copy-entries")),
                Send(Transfer::Move) => Some(dialog_icon!("transfer")),
                New => Some(dialog_icon!("playlist-add")),
                Remove => Some(dialog_icon!("remove-entry")),
                _ => None,
            };
            let mut inset = 8.;
            if let Some(mask) = icon {
                self.dialog_icon(mask, x + inset, y + height / 2., fg)?;
                inset += 24.;
            }
            self.text(
                &row.label,
                x + inset,
                y + height / 2.,
                space - inset - 8.,
                13.,
                fg,
            );
            self.layout.set_alignment(pango::Alignment::Left);
        }
        self.cr.restore()?;
        Ok(())
    }
}
