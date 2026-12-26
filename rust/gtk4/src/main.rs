use std::{cell::RefCell, rc::Rc, time::Duration};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use player_core::{Action, Player};

type Session = Rc<RefCell<Player>>;

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.gyl30.VideoPlayer.Gtk")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(open);
    app.run_with_args(&["player-gtk4"])
}

fn button(row: &gtk::Box, player: &Session, label: &str, action: Action) -> gtk::Button {
    let button = gtk::Button::with_label(label);
    let player = player.clone();
    button.connect_clicked(move |_| player.borrow_mut().dispatch(action.clone()));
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
    layout.append(&video);
    let controls = gtk::Box::new(gtk::Orientation::Vertical, 0);
    controls.set_css_classes(&["controls"]);
    let seek = slider(&player, 1., Action::Seek);
    controls.append(&seek);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    controls.append(&row);
    layout.append(&controls);
    window.set_child(Some(&layout));

    button(&row, &player, "打开", Action::Open);
    button(&row, &player, "上一个", Action::Previous);
    button(&row, &player, "−15", Action::Back);
    let play = button(&row, &player, "播放", Action::Toggle);
    play.add_css_class("primary");
    button(&row, &player, "+15", Action::Forward);
    button(&row, &player, "下一个", Action::Next);
    button(&row, &player, "停止", Action::Stop);
    let time = gtk::Label::builder().hexpand(true).build();
    row.append(&time);
    button(&row, &player, "静音", Action::Mute);
    let volume = slider(&player, 150., |v| Action::Volume(v.round() as u32));
    volume.set_size_request(108, -1);
    row.append(&volume);
    let rate = button(&row, &player, "倍速", Action::Speed);
    button(&row, &player, "列表", Action::Playlist);
    button(&row, &player, "更多", Action::Menu);
    let fullscreen = button(&row, &player, "全屏", Action::Fullscreen);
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
        let request = player.take_window_request();
        let frame = player.frame();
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
            let texture = gdk::MemoryTexture::new(
                frame.width as i32,
                frame.height as i32,
                gdk::MemoryFormat::R8g8b8a8,
                &glib::Bytes::from_owned(frame.rgba),
                frame.width as usize * 4,
            );
            video.set_paintable(Some(&texture));
        }
        if previous.editing != state.editing {
            keyboard.set_im_context(state.editing.then_some(&ime));
            if state.editing {
                ime.focus_in()
            } else {
                ime.focus_out()
            }
        }
        #[cfg(target_os = "linux")]
        if previous.on_top != state.on_top
            && let Some(surface) = window.surface().and_downcast::<gdk4_x11::X11Surface>()
            && let Err(error) = player_x11::set_above_xid(surface.xid() as u32, state.on_top)
        {
            eprintln!("切换置顶失败 {error}");
        }
        if previous.fullscreen != state.fullscreen {
            window.set_fullscreened(state.fullscreen);
        }
        controls.set_visible(state.controls);
        if previous.theme != state.theme {
            let (base, fg, accent, hover) = player_core::palette(&state.theme);
            let button_text = if state.theme == "dark" {
                "#101915"
            } else {
                "#ffffff"
            };
            style.load_from_data(&format!(
                "@define-color base #{base:06x}; @define-color fg #{fg:06x};
                 @define-color accent #{accent:06x}; @define-color hover #{hover:06x};
                 @define-color button_text {button_text}; {}",
                include_str!("player.css")
            ));
        }
        play.set_label(if state.playing && !state.paused {
            "暂停"
        } else {
            "播放"
        });
        fullscreen.set_label(if state.fullscreen { "退出" } else { "全屏" });
        rate.set_label(&state.rate);
        time.set_text(&state.time);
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
    keyboard.connect_key_pressed(move |_, key, _, state| {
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
            gdk::Key::Tab => return glib::Propagation::Proceed,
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
