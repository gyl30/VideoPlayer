use super::{Message, Viewer};
use iced::{
    ContentFit, Element, Fill, Point, Task, mouse,
    widget::{button, container, image, mouse_area, row, space, stack, text, tooltip},
    window,
};
use player_core::ui::title::{self, Button, Edge, Layout};

#[derive(Default)]
pub(super) struct Caption {
    cache: player_core::TitleBar,
    image: Option<image::Handle>,
    drag: Option<Point>,
    pub window: title::WindowState,
}

impl Caption {
    pub fn release(&mut self) {
        self.window.pressed = None;
        self.drag = None;
    }

    pub fn start_drag(&mut self, cursor: Point) -> bool {
        if self.drag.is_some_and(|start| start.distance(cursor) > 3.) {
            self.drag = None;
            true
        } else {
            false
        }
    }
}

impl Viewer {
    pub(super) fn header_height(&self) -> f32 {
        if self.player.state().fullscreen {
            0.
        } else {
            Layout::for_theme(&self.player.state().theme).height as f32
        }
    }

    fn hovered_button(&self) -> Option<Button> {
        if !(0.0..self.header_height()).contains(&self.cursor.y) || self.resize_edge().is_some() {
            return None;
        }
        Layout::for_theme(&self.player.state().theme)
            .button_at(self.cursor.x.into(), self.size.width.into())
    }

    pub(super) fn refresh_header(&mut self) {
        if self.player.state().fullscreen {
            self.caption.release();
            return;
        }
        let hover = self.hovered_button();
        let bar = &mut self.caption;
        bar.window.hover = hover;
        if let Some(frame) = bar.cache.update(
            self.player.state(),
            self.size.width.round() as u32,
            bar.window,
        ) {
            bar.image = Some(image::Handle::from_rgba(
                frame.width,
                frame.height,
                frame.rgba,
            ));
        }
    }

    pub(super) fn press_header(&mut self, id: window::Id) -> Option<Task<Message>> {
        if self.player.state().fullscreen {
            return None;
        }
        if let Some((direction, _)) = self.resize_edge() {
            return Some(window::drag_resize(id, direction));
        }
        if !(0.0..self.header_height()).contains(&self.cursor.y) {
            return None;
        }
        self.caption.window.pressed = self.hovered_button();
        self.caption.drag = self.caption.window.pressed.is_none().then_some(self.cursor);
        Some(Task::none())
    }

    pub(super) fn header(&self) -> Element<'_, Message> {
        let layout = Layout::for_theme(&self.player.state().theme);
        let content: Element<_> = match &self.caption.image {
            Some(handle) => image(handle.clone())
                .width(Fill)
                .height(Fill)
                .content_fit(ContentFit::Fill)
                .into(),
            None => container("").width(Fill).height(Fill).into(),
        };
        let drag = mouse_area(container("").width(Fill).height(Fill))
            .on_double_click(Message::Title(Button::Maximize));
        let mut buttons = row![];
        for key in layout.buttons {
            let target = button(
                container("")
                    .width(layout.button_width(key) as f32)
                    .height(Fill),
            )
            .padding(0)
            .style(|_, _| button::Style::default())
            .on_press(Message::Title(key));
            buttons = buttons.push(
                tooltip(
                    target,
                    text(key.label(self.caption.window.maximized)).size(13),
                    tooltip::Position::Bottom,
                )
                .style(container::rounded_box),
            );
        }
        let inset = space().width(layout.inset as f32);
        let targets = if layout.left {
            row![inset, buttons, drag]
        } else {
            row![drag, buttons, inset]
        };
        stack![content, targets]
            .width(Fill)
            .height(layout.height as f32)
            .into()
    }

    pub(super) fn resize_edge(&self) -> Option<(window::Direction, mouse::Interaction)> {
        use mouse::Interaction::{
            ResizingDiagonallyDown, ResizingDiagonallyUp, ResizingHorizontally, ResizingVertically,
        };
        use window::Direction as Dir;
        if self.caption.window.maximized || self.player.state().fullscreen {
            return None;
        }
        Some(
            match title::resize_edge(
                self.cursor.x.into(),
                self.cursor.y.into(),
                self.size.width.into(),
                self.size.height.into(),
            )? {
                Edge::North => (Dir::North, ResizingVertically),
                Edge::South => (Dir::South, ResizingVertically),
                Edge::East => (Dir::East, ResizingHorizontally),
                Edge::West => (Dir::West, ResizingHorizontally),
                Edge::NorthEast => (Dir::NorthEast, ResizingDiagonallyUp),
                Edge::NorthWest => (Dir::NorthWest, ResizingDiagonallyDown),
                Edge::SouthEast => (Dir::SouthEast, ResizingDiagonallyDown),
                Edge::SouthWest => (Dir::SouthWest, ResizingDiagonallyUp),
            },
        )
    }
}
