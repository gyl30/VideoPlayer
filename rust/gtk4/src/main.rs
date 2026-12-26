use std::{cell::RefCell, rc::Rc, time::Duration};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use player_core::{Action, Control, Player, Presentation, Texture, ui};

type Session = Rc<RefCell<Player>>;

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.gyl30.VideoPlayer.Gtk")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(open);
    app.run_with_args(&["player-gtk4"])
}

fn button(row: &gtk::Box, player: &Session, control: Control) -> gtk::Button {
    let button = gtk::Button::new();
    button.set_size_request(control.width() as i32, 36);
    if control == Control::Toggle {
        button.add_css_class("primary");
    }
    let player = player.clone();
    button.connect_clicked(move |_| player.borrow_mut().dispatch(control.into()));
    row.append(&button);
    button
}

fn slider(player: &Session, max: f64, action: impl Fn(f64) -> Action + 'static) -> gtk::Scale {
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0., max, max / 1000.);
    let player = player.clone();
    scale.connect_change_value(move |_, _, value| {
        player.borrow_mut().dispatch(action(value.clamp(0., max)));
        glib::Propagation::Proceed
    });
    scale
}

fn texture(frame: Texture) -> gdk::MemoryTexture {
    let [width, height] = frame.size();
    gdk::MemoryTexture::new(
        width as i32,
        height as i32,
        gdk::MemoryFormat::B8g8r8a8,
        &glib::Bytes::from_owned(frame),
        width * 4,
    )
}

fn open(app: &gtk::Application) {
    let player = Rc::new(RefCell::new(Player::new("gtk4")));
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("VideoPlayer · gtk4")
        .default_width(1000)
        .default_height(650)
        .build();
    let style = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(
        &gtk::prelude::WidgetExt::display(&window),
        &style,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    let layout = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let video = gtk::Picture::builder()
        .vexpand(true)
        .can_shrink(true)
        .build();
    video.set_keep_aspect_ratio(false);
    let backdrop = gtk::Picture::builder().can_shrink(true).build();
    backdrop.set_keep_aspect_ratio(false);
    let surface = gtk::Overlay::builder()
        .vexpand(true)
        .child(&backdrop)
        .build();
    surface.add_overlay(&video);
    layout.append(&surface);
    let controls = gtk::Box::new(gtk::Orientation::Vertical, 0);
    controls.set_css_classes(&["controls"]);
    let seek = slider(&player, 1., Action::Seek);
    let timeline = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    timeline.set_height_request(38);
    let elapsed = gtk::Label::new(None);
    let duration = gtk::Label::new(None);
    elapsed.set_width_request(72);
    duration.set_width_request(72);
    seek.set_hexpand(true);
    seek.update_property(&[gtk::accessible::Property::Label("播放进度")]);
    timeline.append(&elapsed);
    timeline.append(&seek);
    timeline.append(&duration);
    controls.append(&timeline);
    let [left, center, right] =
        std::array::from_fn(|_| gtk::Box::new(gtk::Orientation::Horizontal, 2));
    let row = gtk::CenterBox::new();
    row.set_start_widget(Some(&left));
    row.set_center_widget(Some(&center));
    row.set_end_widget(Some(&right));
    // 浮层不参与最小宽度计算，窗口从宽屏直接缩小时也能越过折叠阈值。
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&row));
    controls.append(&overlay);
    layout.append(&controls);
    window.set_child(Some(&layout));
    window.set_size_request(ui::layout::MIN_WIDTH as i32, 320);
    let mut buttons = Vec::new();
    for (row, group) in [&left, &center, &right].into_iter().zip(ui::GROUPS) {
        for &c in group {
            buttons.push((c, button(row, &player, c)));
        }
    }
    let volume = slider(&player, 150., |v| Action::Volume(v.round() as u32));
    volume.update_property(&[gtk::accessible::Property::Label("音量")]);
    volume.set_width_request(ui::layout::VOLUME_WIDTH as i32);
    let tools = left.clone();
    volume.set_halign(gtk::Align::Start);
    overlay.add_overlay(&volume);
    video.set_focusable(true);
    video.grab_focus();
    let keyboard = bind_input(&window, &video, &seek, &player);
    let ime = gtk::IMMulticontext::new();
    ime.set_client_widget(Some(&window));
    let session = player.clone();
    ime.connect_commit(move |_, text| session.borrow_mut().dispatch(Action::Text(text.into())));
    window.present();

    let weak = window.downgrade();
    let mut previous = player_core::State::default();
    let timer = glib::timeout_add_local(Duration::from_millis(33), move || {
        let Some(window) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let mut player = player.borrow_mut();
        if video.width() > 0 && video.height() > 0 {
            player.resize(video.width() as u32, video.height() as u32);
        }
        player.tick();
        let on_top = player.state().on_top;
        if previous.on_top != on_top {
            #[cfg(target_os = "linux")]
            let applied = window
                .surface()
                .and_downcast::<gdk4_x11::X11Surface>()
                .is_some_and(|surface| {
                    player_x11::set_above_xid(surface.xid() as u32, on_top).is_ok()
                });
            #[cfg(not(target_os = "linux"))]
            let applied = false;
            if !applied {
                player.on_top_failed();
            }
        }
        let request = player.take_window_request();
        let frame = player.presentation();
        let state = player.state().clone();
        drop(player);
        match request {
            Some(player_core::WindowRequest::Raise) => window.present(),
            Some(player_core::WindowRequest::Quit) => {
                window.close();
                return glib::ControlFlow::Break;
            }
            None => {}
        }
        if let Some(frame) = frame {
            let (image, background) = match frame {
                Presentation::Video {
                    picture,
                    background,
                } => (texture(picture), background.map(texture)),
                Presentation::Canvas(f) => (
                    gdk::MemoryTexture::new(
                        f.width as i32,
                        f.height as i32,
                        gdk::MemoryFormat::R8g8b8a8,
                        &glib::Bytes::from_owned(f.rgba),
                        f.width as usize * 4,
                    ),
                    None,
                ),
            };
            video.set_keep_aspect_ratio(background.is_some());
            backdrop.set_paintable(background.as_ref());
            video.set_paintable(Some(&image));
        }
        if previous.editing != state.editing {
            keyboard.set_im_context(state.editing.then_some(&ime));
            if state.editing {
                ime.focus_in()
            } else {
                ime.focus_out()
            }
        }
        if previous.fullscreen != state.fullscreen {
            window.set_fullscreened(state.fullscreen);
        }
        controls.set_visible(state.controls);
        if previous.theme != state.theme {
            let (base, fg, accent, hover) = player_core::palette(&state.theme);
            style.load_from_data(&format!(
                "@define-color base #{base:06x}; @define-color fg #{fg:06x};
                 @define-color accent #{accent:06x}; @define-color hover #{hover:06x};
                 {}",
                include_str!("player.css")
            ));
        }
        if previous.times() != state.times() {
            let (start, end) = state.times();
            elapsed.set_text(start);
            duration.set_text(end);
        }
        volume.set_margin_start(tools.width() + ui::layout::GAP as i32);
        volume.set_visible(!state.compact);
        if state.toolbar_changed(&previous) {
            volume.set_tooltip_text(Some(&format!("音量 {}%", state.volume)));
            seek.set_sensitive(state.can_seek);
            for (c, button) in &buttons {
                button.set_sensitive(c.enabled(&state));
                button.set_tooltip_text(Some(&c.tooltip(&state)));
                button.update_property(&[gtk::accessible::Property::Label(c.label(&state))]);
                if let Some(icon) = c.icon(&state) {
                    if previous.theme.is_empty() || c.icon(&previous) != Some(icon) {
                        let texture = gdk::MemoryTexture::new(
                            22,
                            22,
                            gdk::MemoryFormat::R8g8b8a8,
                            &glib::Bytes::from_owned(icon.rgba(22)),
                            88,
                        );
                        let image = gtk::Image::from_paintable(Some(&texture));
                        image.set_pixel_size(22);
                        image.set_halign(gtk::Align::Center);
                        image.set_valign(gtk::Align::Center);
                        button.set_child(Some(&image));
                    }
                } else {
                    button.set_label(&state.rate);
                }
            }
        }
        seek.set_value(state.progress);
        volume.set_value(state.volume.into());
        previous = state;
        glib::ControlFlow::Continue
    });
    let timer_slot = RefCell::new(Some(timer));
    window.connect_destroy(move |_| {
        if let Some(timer) = timer_slot.borrow_mut().take() {
            timer.remove();
        }
    });
}

fn bind_input(
    window: &gtk::ApplicationWindow,
    video: &gtk::Picture,
    seek: &gtk::Scale,
    player: &Session,
) -> gtk::EventControllerKey {
    let click = gtk::GestureClick::new();
    let session = player.clone();
    click.connect_pressed(move |event, count, x, y| {
        let Some(view) = event.widget() else { return };
        view.grab_focus();
        session
            .borrow_mut()
            .dispatch(match (event.current_button(), count) {
                (3, _) => Action::Menu,
                (_, 2) => Action::Fullscreen,
                _ => Action::Pointer(x / view.width() as f64, y / view.height() as f64),
            });
    });
    click.set_button(0);
    video.add_controller(click);

    let motion = gtk::EventControllerMotion::new();
    let session = player.clone();
    motion.connect_motion(move |_, _, _| session.borrow_mut().dispatch(Action::Motion));
    window.add_controller(motion);
    let preview = gtk::EventControllerMotion::new();
    let session = player.clone();
    preview.connect_motion(move |event, x, _| {
        if let Some(view) = event.widget() {
            session
                .borrow_mut()
                .dispatch(Action::Hover((x / view.width() as f64).clamp(0., 1.)));
        }
    });
    let session = player.clone();
    preview.connect_leave(move |_| session.borrow_mut().dispatch(Action::Leave));
    seek.add_controller(preview);

    let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    let session = player.clone();
    wheel.connect_scroll(move |_, _, y| {
        session.borrow_mut().dispatch(Action::Scroll(-y));
        glib::Propagation::Stop
    });
    video.add_controller(wheel);

    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let session = player.clone();
    drop.connect_drop(move |_, value, _, _| {
        let Ok(files) = value.get::<gdk::FileList>() else {
            return false;
        };
        let paths = files.files().iter().filter_map(gio::File::path).collect();
        session.borrow_mut().dispatch(Action::Files(paths));
        true
    });
    window.add_controller(drop);

    let keyboard = gtk::EventControllerKey::new();
    keyboard.set_propagation_phase(gtk::PropagationPhase::Capture);
    let session = player.clone();
    let weak = window.downgrade();
    keyboard.connect_key_pressed(move |_, key, _, state| {
        if !session.borrow().state().menu_open {
            let focus = weak
                .upgrade()
                .and_then(|window| gtk::prelude::GtkWindowExt::focus(&window));
            if matches!(key, gdk::Key::Tab | gdk::Key::ISO_Left_Tab)
                || focus.is_some_and(|w| {
                    (w.is::<gtk::Button>()
                        && matches!(key, gdk::Key::Return | gdk::Key::space | gdk::Key::KP_Enter))
                        || (w.is::<gtk::Scale>()
                            && matches!(
                                key,
                                gdk::Key::Left
                                    | gdk::Key::Right
                                    | gdk::Key::Up
                                    | gdk::Key::Down
                                    | gdk::Key::Home
                                    | gdk::Key::End
                            ))
                })
            {
                return glib::Propagation::Proceed;
            }
        }
        if session.borrow().text_input()
            && !state.contains(gdk::ModifierType::CONTROL_MASK)
            && let Some(c) = key.to_unicode().filter(|c| !c.is_control())
        {
            session.borrow_mut().dispatch(Action::Text(c.to_string()));
            return glib::Propagation::Stop;
        }
        let name = match key {
            gdk::Key::Page_Up => "PageUp".into(),
            gdk::Key::Page_Down => "PageDown".into(),
            gdk::Key::space => "Space".into(),
            gdk::Key::Return | gdk::Key::KP_Enter => "Enter".into(),
            gdk::Key::BackSpace => "Backspace".into(),
            gdk::Key::ISO_Left_Tab => "Shift+Tab".into(),
            _ => match key.to_unicode().filter(|c| !c.is_control()) {
                Some(c) => c.to_string(),
                None => key.name().unwrap_or_default().to_string(),
            },
        };
        let name = if state.contains(gdk::ModifierType::CONTROL_MASK) {
            let shift = if state.contains(gdk::ModifierType::SHIFT_MASK) {
                "Shift+"
            } else {
                ""
            };
            format!("Ctrl+{shift}{}", name.to_ascii_uppercase())
        } else {
            name
        };
        session.borrow_mut().dispatch(Action::Key(name));
        glib::Propagation::Stop
    });
    window.add_controller(keyboard.clone());
    keyboard
}
