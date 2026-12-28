use super::{Action, Session, bind_surface, frame_texture, ui};
use gtk4::{self as gtk, gdk, glib, prelude::*};
use std::{cell::Cell, rc::Rc};

pub(super) struct Dialog {
    window: gtk::Window,
    picture: gtk::Picture,
    dirty: Rc<Cell<bool>>,
}

pub(super) fn sync(
    dialog: &mut Option<Dialog>,
    parent: &gtk::ApplicationWindow,
    session: &Session,
) {
    if !session.borrow().state().help_open {
        if let Some(dialog) = dialog.take() {
            dialog.window.destroy();
        }
        return;
    }
    if dialog.as_ref().is_some_and(|d| !d.dirty.replace(false)) {
        return;
    }
    let Ok(frame) = session.borrow_mut().detached_help_frame() else {
        return;
    };
    let texture = frame_texture(frame);
    if let Some(dialog) = dialog {
        dialog.picture.set_paintable(Some(&texture));
        return;
    }

    let picture = gtk::Picture::for_paintable(&texture);
    picture.set_can_shrink(false);
    let overlay = gtk::Overlay::builder().child(&picture).build();
    let layout = ui::title::Layout::for_theme(&session.borrow().state().theme);
    let inset = (layout.inset + layout.button_width(ui::title::Button::Close)) as i32;
    let handle = gtk::WindowHandle::builder()
        .valign(gtk::Align::Start)
        .height_request(layout.height as i32)
        .margin_start(if layout.left { inset } else { 0 })
        .margin_end(if layout.left { 0 } else { inset })
        .build();
    overlay.add_overlay(&handle);
    let window = gtk::Window::builder()
        .title("快捷键说明")
        .transient_for(parent)
        .destroy_with_parent(true)
        .modal(true)
        .decorated(false)
        .resizable(false)
        .child(&overlay)
        .build();

    let dirty = Rc::new(Cell::new(false));
    let changed = dirty.clone();
    let player = session.clone();
    bind_surface(&picture, move |action| {
        let mut player = player.borrow_mut();
        if player.state().help_open {
            player.dispatch(action);
            changed.set(true);
        }
    });
    let keys = gtk::EventControllerKey::new();
    let player = session.clone();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            player.borrow_mut().dispatch(Action::Key("Escape".into()));
        }
        glib::Propagation::Stop
    });
    window.add_controller(keys);
    let player = session.clone();
    window.connect_close_request(move |_| {
        player.borrow_mut().dispatch(Action::Key("Escape".into()));
        glib::Propagation::Stop
    });
    window.present();
    *dialog = Some(Dialog {
        window,
        picture,
        dirty,
    });
}
