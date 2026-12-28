use super::{Action, Actions, Panel, State, dispatch, rgb, ui};
use floem::{
    ViewId,
    context::{EventCx, PaintCx},
    event::{Event, EventListener, EventPropagation},
    keyboard::{Key, NamedKey},
    kurbo::{Circle, Rect},
    prelude::*,
    views::tooltip,
};
use floem_renderer::Renderer;

struct Meter {
    id: ViewId,
    state: RwSignal<State>,
    actions: Actions,
    hovered: bool,
}

pub fn meter(
    Panel {
        state,
        actions,
        bar_width,
        ..
    }: Panel,
) -> impl IntoView {
    let id = ViewId::new();
    floem::reactive::create_effect(move |_| {
        state.track();
        id.request_paint();
    });
    let volume = Meter {
        id,
        state,
        actions,
        hovered: false,
    }
    .keyboard_navigable()
    .on_event_cont(EventListener::FocusGained, move |_| {
        dispatch(actions, Action::ControlsFocus(true))
    })
    .on_event_cont(EventListener::FocusLost, move |_| {
        dispatch(actions, Action::ControlsFocus(false))
    })
    .style(|s| s.size_full());
    tooltip(volume, move || {
        label(move || state.with(|s| format!("音量 {}%", s.volume))).style(|s| s.padding(5.))
    })
    .style(move |s| {
        s.width(ui::layout::volume_width(bar_width.get()) as f64)
            .height(32.)
            .apply_if(state.with(|s| s.compact), |s| s.hide())
    })
}

impl View for Meter {
    fn id(&self) -> ViewId {
        self.id
    }

    fn event_before_children(&mut self, cx: &mut EventCx, event: &Event) -> EventPropagation {
        let at = |x| Action::Volume(ui::layout::volume_at(x, self.id.get_content_rect().width()));
        let action = match event {
            Event::PointerMove(_) if !self.hovered && !cx.is_active(self.id) => {
                self.hovered = true;
                self.id.request_paint();
                return EventPropagation::Continue;
            }
            Event::PointerLeave => {
                self.hovered = false;
                self.id.request_paint();
                return EventPropagation::Continue;
            }
            Event::PointerWheel(wheel) => Action::VolumeStep(-wheel.delta.y),
            Event::PointerDown(event) if event.button.is_primary() => {
                cx.update_active(self.id);
                at(event.pos.x)
            }
            Event::PointerMove(event) if cx.is_active(self.id) => at(event.pos.x),
            Event::KeyDown(event) if event.modifiers.is_empty() => match event.key.logical_key {
                Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowDown) => Action::VolumeStep(-1.),
                Key::Named(NamedKey::ArrowRight | NamedKey::ArrowUp) => Action::VolumeStep(1.),
                _ => return EventPropagation::Continue,
            },
            _ => return EventPropagation::Continue,
        };
        dispatch(self.actions, action);
        EventPropagation::Stop
    }

    fn paint(&mut self, cx: &mut PaintCx) {
        let rect = self.id.get_content_rect();
        let y = rect.height() / 2.;
        let width = (rect.width() - 14.).max(1.);
        let rail =
            |fraction| Rect::new(7., y - 2., 7. + width * fraction, y + 2.).to_rounded_rect(2.);
        self.state.with_untracked(|state| {
            let colors = state.colors();
            let level = f64::from(state.slider_volume()) / 100.;
            cx.fill(&rail(1.), rgb(colors.slider_groove), 0.);
            cx.fill(&rail(level), rgb(state.volume_fill()), 0.);
            let radius = if self.hovered { 6.5 } else { 5. };
            cx.fill(
                &Circle::new((7. + level * width, y), radius),
                rgb(state.volume_handle()),
                0.,
            );
        });
    }
}
