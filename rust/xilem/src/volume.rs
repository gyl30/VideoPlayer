//! 指针只能调到 100%，无障碍操作与快捷键可调到 150%。
use super::{App, rgb};
use player_core::{
    Action, State,
    ui::{Colors, layout},
};
use xilem::{
    Pod, ViewCtx,
    core::{MessageContext, MessageResult, Mut, View, ViewMarker},
    masonry::{
        accesskit::{self, ActionData, Node, Role},
        core::{
            AccessCtx, AccessEvent, BoxConstraints, ChildrenIds, EventCtx, LayoutCtx, PaintCtx,
            PointerButton, PointerEvent, PropertiesMut, PropertiesRef, RegisterCtx, Update,
            UpdateCtx, Widget,
        },
        kurbo::{Circle, Rect, Size},
        util::{fill, stroke},
        vello::Scene,
    },
};

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Meter {
    value: u32,
    level: f64,
    boost: f64,
    colors: Colors,
}

impl Meter {
    pub(super) fn new(state: &State) -> Self {
        Self {
            value: state.volume,
            level: state.slider_volume() as f64 / 100.,
            boost: state.volume_boost(),
            colors: state.colors(),
        }
    }
}

impl ViewMarker for Meter {}

impl View<App, (), ViewCtx> for Meter {
    type Element = Pod<Self>;
    type ViewState = ();

    fn build(&self, ctx: &mut ViewCtx, _: &mut App) -> (Pod<Self>, ()) {
        (ctx.with_action_widget(|ctx| ctx.create_pod(*self)), ())
    }

    fn rebuild(
        &self,
        prev: &Self,
        _: &mut (),
        _: &mut ViewCtx,
        mut element: Mut<'_, Pod<Self>>,
        _: &mut App,
    ) {
        if self != prev {
            *element.widget = *self;
            element.ctx.request_render();
        }
    }

    fn teardown(&self, _: &mut (), ctx: &mut ViewCtx, element: Mut<'_, Pod<Self>>) {
        ctx.teardown_leaf(element);
    }

    fn message(
        &self,
        _: &mut (),
        message: &mut MessageContext,
        _: Mut<'_, Pod<Self>>,
        app: &mut App,
    ) -> MessageResult<()> {
        let Some(value) = message.take_message::<u32>() else {
            return MessageResult::Stale;
        };
        app.player.dispatch(Action::Volume(*value));
        MessageResult::Action(())
    }
}

impl Widget for Meter {
    type Action = u32;

    fn accepts_focus(&self) -> bool {
        true
    }

    fn on_pointer_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &PointerEvent,
    ) {
        let position = match event {
            PointerEvent::Down(e) if e.button == Some(PointerButton::Primary) => {
                ctx.request_focus();
                ctx.capture_pointer();
                e.state.position
            }
            PointerEvent::Move(e) if ctx.is_active() => e.current.position,
            PointerEvent::Up(e) if ctx.is_active() && e.button == Some(PointerButton::Primary) => {
                ctx.release_pointer();
                e.state.position
            }
            _ => return,
        };
        let x = ctx.local_position(position).x;
        ctx.submit_action::<u32>(layout::volume_at(x, ctx.size().width));
    }

    fn on_access_event(
        &mut self,
        ctx: &mut EventCtx<'_>,
        _: &mut PropertiesMut<'_>,
        event: &AccessEvent,
    ) {
        let value = match event.action {
            accesskit::Action::Increment => self.value + 5,
            accesskit::Action::Decrement => self.value.saturating_sub(5),
            accesskit::Action::SetValue => {
                let value = match &event.data {
                    Some(ActionData::NumericValue(v)) => Some(*v),
                    Some(ActionData::Value(v)) => v.parse().ok(),
                    _ => None,
                };
                let Some(value) = value.filter(|v| v.is_finite()) else {
                    return;
                };
                value.round() as u32
            }
            _ => return,
        };
        ctx.submit_action::<u32>(value.min(150));
    }

    fn register_children(&mut self, _: &mut RegisterCtx<'_>) {}

    fn children_ids(&self) -> ChildrenIds {
        ChildrenIds::new()
    }

    fn update(&mut self, ctx: &mut UpdateCtx<'_>, _: &mut PropertiesMut<'_>, event: &Update) {
        if matches!(event, Update::FocusChanged(_)) {
            ctx.request_render();
        }
    }

    fn layout(
        &mut self,
        _: &mut LayoutCtx<'_>,
        _: &mut PropertiesMut<'_>,
        bc: &BoxConstraints,
    ) -> Size {
        bc.constrain((layout::VOLUME_WIDTH as f64, 24.))
    }

    fn paint(&mut self, ctx: &mut PaintCtx<'_>, _: &PropertiesRef<'_>, scene: &mut Scene) {
        let size = ctx.size();
        let width = (size.width - 10.).max(1.);
        let y = size.height / 2.;
        for (level, color) in [
            (1., self.colors.slider_groove),
            (self.level, self.colors.accent),
            (self.boost, self.colors.warning),
        ] {
            if level > 0. {
                let rect = Rect::new(5., y - 2., 5. + width * level, y + 2.);
                fill(scene, &rect.to_rounded_rect(2.), rgb(color));
            }
        }
        fill(
            scene,
            &Circle::new((5. + width * self.level, y), 5.),
            rgb(0xffffff),
        );
        if ctx.is_focus_target() {
            stroke(
                scene,
                &size.to_rect().to_rounded_rect(4.),
                rgb(self.colors.accent),
                1.,
            );
        }
    }

    fn accessibility_role(&self) -> Role {
        Role::Slider
    }

    fn accessibility(&mut self, _: &mut AccessCtx<'_>, _: &PropertiesRef<'_>, node: &mut Node) {
        node.set_label("音量");
        node.set_value(format!("{}%", self.value));
        node.set_numeric_value(self.value.into());
        node.set_min_numeric_value(0.);
        node.set_max_numeric_value(150.);
        node.set_numeric_value_step(5.);
        node.add_action(accesskit::Action::SetValue);
        node.add_action(accesskit::Action::Increment);
        node.add_action(accesskit::Action::Decrement);
    }
}
