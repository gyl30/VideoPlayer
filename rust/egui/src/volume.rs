use super::{Action, Color32, Key, Player, egui, rgb, ui};

pub fn show(ui: &mut egui::Ui, player: &mut Player) {
    use egui::accesskit::Action as Access;
    let state = player.state();
    let mut value = state.volume;
    ui.spacing_mut().slider_width = ui::layout::VOLUME_WIDTH as f32;
    ui.spacing_mut().slider_rail_height = 4.;
    ui.spacing_mut().interact_size.y = 13.;
    ui.visuals_mut().widgets.inactive.fg_stroke = egui::Stroke::new(1., Color32::WHITE);
    ui.visuals_mut().widgets.inactive.bg_fill = rgb(state.colors().slider_groove);
    let slider = ui
        .add(
            egui::Slider::new(&mut value, 0..=100)
                .clamping(egui::SliderClamping::Never)
                .smart_aim(false)
                .show_value(false)
                .trailing_fill(true),
        )
        .on_hover_text(format!("音量 {}%", state.volume));
    if state.volume > 100 {
        let rect = slider.rect;
        let groove = rect.shrink(5.);
        let warning = egui::Rect::from_min_size(
            egui::pos2(groove.left(), rect.center().y - 2.),
            egui::vec2(groove.width() * state.volume_boost() as f32, 4.),
        );
        ui.painter()
            .rect_filled(warning, 2., rgb(state.colors().warning));
        ui.painter().circle_filled(
            egui::pos2(groove.right(), rect.center().y),
            5.,
            Color32::WHITE,
        );
    }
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
