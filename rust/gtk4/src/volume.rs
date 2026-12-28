use super::{Action, Session, glib, gtk, ui};
use gtk::prelude::*;

pub struct Volume {
    pub widget: gtk::Overlay,
    scale: gtk::Scale,
    meter: gtk::DrawingArea,
    changed: glib::SignalHandlerId,
}

impl Volume {
    pub fn new(player: &Session) -> Self {
        // 键盘和读屏保留完整的 150% 范围。指针和绘制共用 100% 满格的轨道。
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0., 150., 5.);
        scale.set_increments(5., 5.);
        scale.set_focus_on_click(false);
        scale.add_css_class("volume");
        scale.update_property(&[gtk::accessible::Property::Label("音量")]);
        let session = player.clone();
        let changed = scale.connect_value_changed(move |scale| {
            session
                .borrow_mut()
                .dispatch(Action::Volume(scale.value().round() as u32));
        });

        let widget = gtk::Overlay::builder()
            .child(&scale)
            .width_request(70)
            .height_request(32)
            .valign(gtk::Align::Center)
            .halign(gtk::Align::Start)
            .build();
        let meter = gtk::DrawingArea::builder().can_target(false).build();
        let session = player.clone();
        let hover = gtk::EventControllerMotion::new();
        let hovered = std::rc::Rc::new(std::cell::Cell::new(false));
        let inside = hovered.clone();
        let target = meter.clone();
        hover.connect_enter(move |_, _, _| {
            inside.set(true);
            target.queue_draw();
        });
        let inside = hovered.clone();
        let target = meter.clone();
        hover.connect_leave(move |_| {
            inside.set(false);
            target.queue_draw();
        });
        widget.add_controller(hover);
        meter.set_draw_func(move |_, context, width, height| {
            let session = session.borrow();
            let state = session.state();
            let colors = state.colors();
            let width = f64::from(width - 14);
            let center = f64::from(height) / 2.;
            let fill = f64::from(state.slider_volume()) / 100.;
            for (level, color) in [(1., colors.slider_groove), (fill, state.volume_fill())] {
                let [_, r, g, b] = color.to_be_bytes();
                context.set_source_rgb(r as f64 / 255., g as f64 / 255., b as f64 / 255.);
                context.rectangle(7., center - 2., width * level, 4.);
                let _ = context.fill();
            }
            let [_, r, g, b] = state.volume_handle().to_be_bytes();
            context.set_source_rgb(r as f64 / 255., g as f64 / 255., b as f64 / 255.);
            context.arc(
                7. + width * fill,
                center,
                if hovered.get() { 6.5 } else { 5. },
                0.,
                std::f64::consts::TAU,
            );
            let _ = context.fill();
        });
        widget.add_overlay(&meter);

        let drag = gtk::GestureDrag::new();
        drag.set_propagation_phase(gtk::PropagationPhase::Capture);
        drag.set_button(1);
        let adjust = |scale: &gtk::Scale, x: f64| {
            scale.set_value(ui::layout::volume_at(x, scale.width().into()).into());
        };
        let target = scale.clone();
        drag.connect_drag_begin(move |drag, x, _| {
            drag.set_state(gtk::EventSequenceState::Claimed);
            adjust(&target, x);
        });
        let target = scale.clone();
        drag.connect_drag_update(move |drag, dx, _| {
            if let Some((x, _)) = drag.start_point() {
                adjust(&target, x + dx);
            }
        });
        widget.add_controller(drag);

        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        wheel.set_propagation_phase(gtk::PropagationPhase::Capture);
        let session = player.clone();
        wheel.connect_scroll(move |_, _, y| {
            session.borrow_mut().dispatch(Action::VolumeStep(-y));
            glib::Propagation::Stop
        });
        widget.add_controller(wheel);
        Self {
            widget,
            scale,
            meter,
            changed,
        }
    }

    pub fn sync(&self, state: &ui::State) {
        self.scale.block_signal(&self.changed);
        self.scale.set_value(state.volume.into());
        self.scale.unblock_signal(&self.changed);
        self.widget
            .set_tooltip_text(Some(&format!("音量 {}%", state.volume)));
        self.meter.queue_draw();
    }
}
