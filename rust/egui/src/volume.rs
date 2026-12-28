use super::{Action, Key, Player, egui, rgb, ui};

pub fn show(ui: &mut egui::Ui, player: &mut Player, width: u32) {
    use egui::accesskit::Action as Access;
    let state = player.state();
    let mut value = state.volume;
    let width = ui::layout::volume_width(width) as f32;
    let (rect, slider) =
        ui.allocate_exact_size(egui::vec2(width, 32.), egui::Sense::click_and_drag());
    let slider = slider
        .on_hover_text("音量，用滚轮或上下键可放大到 150%")
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    slider.widget_info(|| egui::WidgetInfo::slider(true, value as f64, "音量"));
    let left = egui::pos2(rect.left() + 7., rect.center().y - 2.);
    let groove = |scale| egui::Rect::from_min_size(left, egui::vec2((width - 14.) * scale, 4.));
    let fill = groove(state.slider_volume() as f32 / 100.);
    ui.painter()
        .rect_filled(groove(1.), 2., rgb(state.colors().slider_groove));
    ui.painter().rect_filled(fill, 2., rgb(state.volume_fill()));
    let radius = if slider.hovered() || slider.dragged() {
        6.5
    } else {
        5.
    };
    ui.painter()
        .circle_filled(fill.right_center(), radius, rgb(state.volume_handle()));
    ui.ctx().accesskit_node_builder(slider.id, |node| {
        node.set_label("音量");
        node.set_value(format!("{}%", state.volume));
        node.set_numeric_value(state.volume.into());
        node.set_max_numeric_value(150.);
        node.set_numeric_value_step(5.);
    });
    let focused = slider.has_focus() && !state.menu_open;
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                slider.id,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            )
        });
    }
    let steps = ui.input(|input| {
        let count = |key| if focused { input.num_presses(key) } else { 0 };
        let up = count(Key::ArrowUp)
            + count(Key::ArrowRight)
            + input.num_accesskit_action_requests(slider.id, Access::Increment);
        let down = count(Key::ArrowDown)
            + count(Key::ArrowLeft)
            + input.num_accesskit_action_requests(slider.id, Access::Decrement);
        up as i32 - down as i32
    });
    if steps != 0 {
        value = state.volume.saturating_add_signed(steps * 5).min(150);
    } else if let Some(pos) = slider.interact_pointer_pos().or_else(|| {
        ui.input(|i| {
            i.events.iter().rev().find_map(|event| match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if slider.rect.contains(*pos) => Some(*pos),
                _ => None,
            })
        })
    }) {
        value = ui::layout::volume_at(
            (pos.x - slider.rect.left()).into(),
            slider.rect.width().into(),
        );
    }
    if value != state.volume {
        player.dispatch(Action::Volume(value));
    }
}
