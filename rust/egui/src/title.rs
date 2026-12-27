use super::{Viewer, upload};
use eframe::egui::{
    self, Color32, CursorIcon, Pos2, Rect, ResizeDirection, Sense, ViewportCommand, WidgetInfo,
    WidgetType,
};
use player_core::ui::title::{self, Button, Edge, Layout};

pub(super) fn window(ctx: &egui::Context) -> title::WindowState {
    ctx.input(|i| title::WindowState {
        active: i.focused,
        maximized: i.viewport().maximized.unwrap_or(false),
        ..Default::default()
    })
}

impl Viewer {
    pub(super) fn header_height(&self) -> f32 {
        if self.player.state().fullscreen {
            0.
        } else {
            Layout::for_theme(&self.player.state().theme).height as f32
        }
    }

    pub(super) fn header(&mut self, ui: &mut egui::Ui, bounds: Rect) {
        let state = window(ui.ctx());
        let maximized = state.maximized;
        let edge = ui
            .input(|i| i.pointer.hover_pos())
            .and_then(|pos| edge(ui.ctx(), pos));
        if let Some(edge) = edge {
            resize(ui.ctx(), edge);
        }
        let layout = Layout::for_theme(&self.player.state().theme);
        let bar = Rect::from_min_size(bounds.min, egui::vec2(bounds.width(), layout.height as f32));
        let mut x = bar.left() + layout.buttons_start(bar.width().into()) as f32;
        let mut drag = bar;
        if layout.left {
            drag.min.x = x + layout.buttons_width() as f32;
        } else {
            drag.max.x = x;
        }
        let response = ui.interact(drag, ui.id().with("title"), Sense::click_and_drag());
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_role(egui::accesskit::Role::TitleBar);
            node.set_label(self.title.as_str());
        });
        if edge.is_none() && response.double_clicked() {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if edge.is_none() && response.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let mut hover = None;
        let mut pressed = None;
        for button in layout.buttons {
            let width = layout.button_width(button) as f32;
            let hit =
                Rect::from_min_size(egui::pos2(x, bar.top()), egui::vec2(width, bar.height()));
            x += width;
            let label = button.label(maximized);
            let response = ui
                .interact(hit, ui.id().with(button), Sense::click())
                .on_hover_text(label);
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, label));
            if (response.hovered() && edge.is_none()) || response.has_focus() {
                hover = Some(button);
            }
            if response.is_pointer_button_down_on() {
                pressed = Some(button);
            }
            if response.clicked()
                && (edge.is_none() || !response.clicked_by(egui::PointerButton::Primary))
            {
                ui.ctx().send_viewport_cmd(match button {
                    Button::Minimize => ViewportCommand::Minimized(true),
                    Button::Maximize => ViewportCommand::Maximized(!maximized),
                    Button::Close => ViewportCommand::Close,
                });
            }
        }
        if let Some(frame) = self.caption.update(
            self.player.state(),
            bar.width().round() as u32,
            title::WindowState {
                hover,
                pressed,
                ..state
            },
        ) {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [frame.width as usize, frame.height as usize],
                &frame.rgba,
            );
            upload(ui.ctx(), &mut self.caption_texture, image);
        }
        if let Some(texture) = &self.caption_texture {
            let uv = Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.));
            ui.painter().image(texture.id(), bar, uv, Color32::WHITE);
        }
    }
}

pub(super) fn edge(ctx: &egui::Context, position: Pos2) -> Option<Edge> {
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
        return None;
    }
    let bounds = ctx.content_rect();
    let local = position - bounds.min;
    title::resize_edge(
        local.x.into(),
        local.y.into(),
        bounds.width().into(),
        bounds.height().into(),
    )
}

fn resize(ctx: &egui::Context, edge: Edge) {
    let (direction, cursor) = match edge {
        Edge::North => (ResizeDirection::North, CursorIcon::ResizeNorth),
        Edge::South => (ResizeDirection::South, CursorIcon::ResizeSouth),
        Edge::East => (ResizeDirection::East, CursorIcon::ResizeEast),
        Edge::West => (ResizeDirection::West, CursorIcon::ResizeWest),
        Edge::NorthEast => (ResizeDirection::NorthEast, CursorIcon::ResizeNorthEast),
        Edge::NorthWest => (ResizeDirection::NorthWest, CursorIcon::ResizeNorthWest),
        Edge::SouthEast => (ResizeDirection::SouthEast, CursorIcon::ResizeSouthEast),
        Edge::SouthWest => (ResizeDirection::SouthWest, CursorIcon::ResizeSouthWest),
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}
