use super::{Action, Element, Event, Message, Point, Size, Theme, mouse, rgb, ui, window};
use iced::{
    Length, Rectangle, Renderer,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, renderer,
        widget::{Tree, tree},
    },
    border, touch,
};
use player_core::State;

pub fn meter(state: &State, width: u32) -> Element<'_, Message> {
    Element::new(Meter(state, width))
}

struct Meter<'a>(&'a State, u32);

#[derive(Default)]
enum Drag {
    #[default]
    Idle,
    Mouse,
    Touch(touch::Finger),
}

impl Widget<Message, Theme, Renderer> for Meter<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Drag>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Drag::Idle)
    }

    fn size(&self) -> Size<Length> {
        Size::new((self.1 as f32).into(), 32.0.into())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let size = self.size();
        layout::atomic(limits, size.width, size.height)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let drag = tree.state.downcast_mut::<Drag>();
        let bounds = layout.bounds();
        let point = match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                let (mouse::ScrollDelta::Lines { y, .. } | mouse::ScrollDelta::Pixels { y, .. }) =
                    *delta;
                shell.publish(Message::Send(Action::VolumeStep(y.into())));
                shell.capture_event();
                return;
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(bounds) =>
            {
                *drag = Drag::Mouse;
                cursor.position()
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) if matches!(drag, Drag::Mouse) => {
                Some(*position)
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if matches!(drag, Drag::Mouse) =>
            {
                *drag = Drag::Idle;
                None
            }
            Event::Touch(touch::Event::FingerPressed { id, position })
                if bounds.contains(*position) =>
            {
                *drag = Drag::Touch(*id);
                Some(*position)
            }
            Event::Touch(touch::Event::FingerMoved { id, position }) if matches!(drag, Drag::Touch(f) if f == id) => {
                Some(*position)
            }
            Event::Touch(
                touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. },
            ) if matches!(drag, Drag::Touch(f) if f == id) => {
                *drag = Drag::Idle;
                None
            }
            Event::Window(window::Event::Unfocused) => {
                *drag = Drag::Idle;
                return;
            }
            _ => return,
        };
        if let Some(point) = point {
            let value = ui::layout::volume_at((point.x - bounds.x).into(), bounds.width.into());
            shell.publish(Message::Send(Action::Volume(value)));
        }
        shell.capture_event();
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let colors = self.0.colors();
        let width = (bounds.width - 14.).max(1.);
        let level = width * self.0.slider_volume() as f32 / 100.;
        let mut fill = |x, w, h: f32, color| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(
                        Point::new(bounds.x + x, bounds.center_y() - h / 2.),
                        Size::new(w, h),
                    ),
                    border: border::rounded(h / 2.),
                    ..Default::default()
                },
                rgb(color),
            );
        };
        fill(7., width, 4., colors.slider_groove);
        fill(7., level, 4., self.0.volume_fill());
        let radius = if cursor.is_over(bounds) { 6.5 } else { 5. };
        fill(
            7. + level - radius,
            2. * radius,
            2. * radius,
            self.0.volume_handle(),
        );
    }
}
