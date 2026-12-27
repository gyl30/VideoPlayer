use super::{Tip, Viewer, replace_image};
use gpui::{
    CursorStyle, Decorations, MouseButton, MouseDownEvent, Pixels, Point, ResizeEdge, Window, div,
    img, prelude::*, px,
};
use player_core::ui::title::{self, Button, Edge, Layout};

pub(super) fn hide_x11_frame(window: &Window) -> bool {
    #[cfg(target_os = "linux")]
    if matches!(window.window_decorations(), Decorations::Server)
        && !player_core::is_wayland(window)
    {
        return player_x11::hide_decorations(window).is_ok();
    }
    false
}

pub(super) fn resize(
    window: &Window,
    position: Point<Pixels>,
) -> Option<(ResizeEdge, CursorStyle)> {
    if window.is_maximized() {
        return None;
    }
    let size = window.viewport_size();
    let num = |v: Pixels| f64::from(f32::from(v));
    let edge = title::resize_edge(
        num(position.x),
        num(position.y),
        num(size.width),
        num(size.height),
    )?;
    Some(match edge {
        Edge::North => (ResizeEdge::Top, CursorStyle::ResizeUpDown),
        Edge::South => (ResizeEdge::Bottom, CursorStyle::ResizeUpDown),
        Edge::East => (ResizeEdge::Right, CursorStyle::ResizeLeftRight),
        Edge::West => (ResizeEdge::Left, CursorStyle::ResizeLeftRight),
        Edge::NorthWest => (ResizeEdge::TopLeft, CursorStyle::ResizeUpLeftDownRight),
        Edge::SouthEast => (ResizeEdge::BottomRight, CursorStyle::ResizeUpLeftDownRight),
        Edge::NorthEast => (ResizeEdge::TopRight, CursorStyle::ResizeUpRightDownLeft),
        Edge::SouthWest => (ResizeEdge::BottomLeft, CursorStyle::ResizeUpRightDownLeft),
    })
}

impl Viewer {
    pub(super) fn header_height(&self, window: &Window) -> f32 {
        if self.player.state().fullscreen
            || (!self.frameless_x11 && matches!(window.window_decorations(), Decorations::Server))
        {
            0.
        } else {
            Layout::for_theme(&self.player.state().theme).height as f32
        }
    }

    pub(super) fn window_frame(&self, window: &Window) -> title::WindowFrame {
        if self.header_height(window) == 0. {
            return title::WindowFrame::default();
        }
        title::WindowState {
            active: window.is_window_active(),
            maximized: window.is_maximized(),
            ..Default::default()
        }
        .frame(&self.player.state().theme, false)
    }

    pub(super) fn header(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let width = f32::from(window.viewport_size().width);
        let layout = Layout::for_theme(&self.player.state().theme);
        let maximized = window.is_maximized();
        let mouse = window.mouse_position();
        let hover = if window.is_window_hovered()
            && resize(window, mouse).is_none()
            && (0.0..layout.height as f32).contains(&f32::from(mouse.y))
        {
            layout.button_at(f32::from(mouse.x).into(), width.into())
        } else {
            None
        };
        if let Some(frame) = self.caption.update(
            self.player.state(),
            width.round() as u32,
            title::WindowState {
                active: window.is_window_active(),
                maximized,
                hover,
                pressed: self.pressed,
            },
        ) {
            replace_image(&mut self.caption_image, frame, window);
        }
        let drag = div()
            .id("caption-drag")
            .h_full()
            .flex_1()
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                if event.click_count == 2 {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            })
            .on_mouse_down(MouseButton::Right, |event, window, _| {
                window.show_window_menu(event.position)
            });
        let bar = div()
            .id("caption")
            .role(gpui::Role::TitleBar)
            .aria_label(self.title.clone())
            .relative()
            .w_full()
            .h(px(layout.height as f32))
            .flex_none()
            .flex()
            .children(
                self.caption_image
                    .clone()
                    .map(|handle| img(handle).absolute().size_full()),
            );
        let mut buttons = div().flex().h_full().flex_none();
        for button in layout.buttons {
            let label = button.label(maximized);
            let target = div()
                .id(("caption", button as usize))
                .h_full()
                .w(px(layout.button_width(button) as f32))
                .role(gpui::Role::Button)
                .aria_label(label)
                .tooltip(move |_, cx| cx.new(|_| Tip(label.into())).into())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        this.pressed = Some(button);
                        cx.notify();
                    }),
                )
                .on_click(move |_, window, _| match button {
                    Button::Minimize => window.minimize_window(),
                    Button::Maximize => window.zoom_window(),
                    Button::Close => window.remove_window(),
                });
            buttons = buttons.child(target);
        }
        let inset = div().w(px(layout.inset as f32));
        if layout.left {
            bar.child(inset).child(buttons).child(drag)
        } else {
            bar.child(drag).child(buttons).child(inset)
        }
    }
}
