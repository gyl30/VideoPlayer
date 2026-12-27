use gtk4::{self as gtk, gdk, prelude::*};
use player_core::{
    State, TitleBar,
    ui::title::{self, Button, Layout},
};

pub struct Title {
    image: gtk::Picture,
    row: gtk::Box,
    buttons: [(Button, gtk::Button); 3],
    maximized: bool,
    bar: TitleBar,
}

impl Title {
    pub fn new(window: &gtk::ApplicationWindow) -> Self {
        let image = gtk::Picture::new();
        image.set_keep_aspect_ratio(false);
        let overlay = gtk::Overlay::builder().child(&image).build();
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.set_direction(gtk::TextDirection::Ltr);
        row.add_css_class("caption");
        overlay.add_overlay(&row);
        let buttons = title::BUTTONS.map(|kind| {
            let button = gtk::Button::new();
            button.set_focus_on_click(false);
            let weak = window.downgrade();
            button.connect_clicked(move |_| {
                let Some(window) = weak.upgrade() else { return };
                match kind {
                    Button::Minimize => window.minimize(),
                    Button::Maximize if window.is_maximized() => window.unmaximize(),
                    Button::Maximize => window.maximize(),
                    Button::Close => window.close(),
                }
            });
            row.append(&button);
            (kind, button)
        });
        let handle = gtk::WindowHandle::builder().child(&overlay).build();
        window.set_titlebar(Some(&handle));
        bind_resize(window);
        Self {
            image,
            row,
            buttons,
            maximized: false,
            bar: TitleBar::default(),
        }
    }

    fn arrange(&self, layout: Layout) {
        self.image.set_height_request(layout.height as i32);
        self.row.set_halign(if layout.left {
            gtk::Align::Start
        } else {
            gtk::Align::End
        });
        self.row.set_margin_start(layout.inset as i32);
        self.row.set_margin_end(layout.inset as i32);
        for kind in layout.buttons.into_iter().rev() {
            let (_, button) = self
                .buttons
                .iter()
                .find(|(action, _)| *action == kind)
                .unwrap();
            self.row.reorder_child_after(button, None::<&gtk::Button>);
            button.set_width_request(layout.button_width(kind) as i32);
        }
    }

    pub fn update(
        &mut self,
        state: &State,
        previous: &State,
        window: &gtk::ApplicationWindow,
    ) -> title::WindowFrame {
        let maximized = window.is_maximized();
        if previous.title != state.title {
            self.image
                .update_property(&[gtk::accessible::Property::Label(&state.title)]);
            self.image
                .set_tooltip_text((!state.title.is_empty()).then_some(&state.title));
        }
        if previous.theme != state.theme {
            self.arrange(Layout::for_theme(&state.theme));
        }
        if previous.theme != state.theme || self.maximized != maximized {
            self.maximized = maximized;
            for (kind, button) in &self.buttons {
                let label = kind.label(maximized);
                button.set_tooltip_text(Some(label));
                button.update_property(&[gtk::accessible::Property::Label(label)]);
            }
        }
        let active = |flag| {
            self.buttons
                .iter()
                .find_map(|(kind, button)| button.state_flags().contains(flag).then_some(*kind))
        };
        let visual = title::WindowState {
            active: window.is_active(),
            maximized,
            hover: active(gtk::StateFlags::PRELIGHT),
            pressed: active(gtk::StateFlags::ACTIVE),
        };
        if !state.fullscreen
            && let Some(frame) = self.bar.update(state, self.image.width() as u32, visual)
        {
            self.image.set_paintable(Some(&super::frame_texture(frame)));
        }
        visual.frame(&state.theme, state.fullscreen)
    }
}

fn bind_resize(window: &gtk::ApplicationWindow) {
    use gdk::SurfaceEdge as GdkEdge;
    use title::Edge::*;
    let press = gtk::GestureClick::builder()
        .button(gdk::BUTTON_PRIMARY)
        .propagation_phase(gtk::PropagationPhase::Capture)
        .build();
    let weak = window.downgrade();
    press.connect_pressed(move |press, _, x, y| {
        let Some(window) = weak.upgrade() else { return };
        if window.is_maximized() || window.is_fullscreen() {
            return;
        }
        let edge = match title::resize_edge(x, y, window.width().into(), window.height().into()) {
            Some(North) => GdkEdge::North,
            Some(NorthWest) => GdkEdge::NorthWest,
            Some(NorthEast) => GdkEdge::NorthEast,
            Some(South) => GdkEdge::South,
            Some(SouthWest) => GdkEdge::SouthWest,
            Some(SouthEast) => GdkEdge::SouthEast,
            Some(West) => GdkEdge::West,
            Some(East) => GdkEdge::East,
            None => return,
        };
        if let Some(surface) = window.surface().and_downcast::<gdk::Toplevel>() {
            press.set_state(gtk::EventSequenceState::Claimed);
            surface.begin_resize(
                edge,
                press.current_event_device().as_ref(),
                gdk::BUTTON_PRIMARY as i32,
                x,
                y,
                press.current_event_time(),
            );
        }
    });
    window.add_controller(press);
}
