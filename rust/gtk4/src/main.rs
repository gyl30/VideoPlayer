mod title;
mod volume;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gtk4::{self as gtk, gdk, gio, glib, prelude::*};
use player_core::{
    Action, Control, Player, Presentation, Texture,
    ui::{self, SurfaceEvent as E},
};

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
    button.set_size_request(control.width() as i32, control.height() as i32);
    button.set_valign(gtk::Align::Center);
    button.set_focus_on_click(false);
    let player = player.clone();
    button.connect_clicked(move |_| player.borrow_mut().dispatch(control.into()));
    row.append(&button);
    button
}

fn seek_slider(player: &Session) -> gtk::Scale {
    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0., 1., 0.001);
    scale.set_focus_on_click(false);
    let player = player.clone();
    scale.connect_change_value(move |_, _, value| {
        player
            .borrow_mut()
            .dispatch(Action::Seek(value.clamp(0., 1.)));
        glib::Propagation::Proceed
    });
    scale
}

fn timeline_marks(player: &Session) -> gtk::DrawingArea {
    let marks = gtk::DrawingArea::builder().can_target(false).build();
    let session = player.clone();
    marks.set_draw_func(move |_, context, width, height| {
        let session = session.borrow();
        let state = session.state();
        if !state.can_seek {
            return;
        }
        let position = |x: f64| {
            (x * width as f64)
                .floor()
                .clamp(0., (width - 2).max(0) as f64)
        };
        let height = height as f64;
        let color = |rgb: u32| {
            let [_, r, g, b] = rgb.to_be_bytes();
            context.set_source_rgb(r as f64 / 255., g as f64 / 255., b as f64 / 255.);
        };
        let colors = state.colors();
        for (fraction, label) in state.timeline.markers() {
            if label.is_empty() {
                color(colors.text);
                context.rectangle(position(fraction), height - 3., 2., 3.);
            } else {
                color(colors.accent);
                context.rectangle(position(fraction), 0., 2., height);
            }
            let _ = context.fill();
        }
        if let Some((a, b)) = state.timeline.a.zip(state.timeline.b) {
            color(colors.accent);
            context.rectangle(position(a), 0., (position(b) - position(a)).max(2.), 2.);
            let _ = context.fill();
        }
    });
    marks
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

fn frame_texture(frame: player_core::Frame) -> gdk::MemoryTexture {
    gdk::MemoryTexture::new(
        frame.width as i32,
        frame.height as i32,
        gdk::MemoryFormat::R8g8b8a8,
        &glib::Bytes::from_owned(frame.rgba),
        frame.width as usize * 4,
    )
}

fn open(app: &gtk::Application) {
    let player = Rc::new(RefCell::new(Player::new("gtk4")));
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(player.borrow().state().window_title())
        .default_width(1000)
        .default_height(650)
        .build();
    let mut title = title::Title::new(&window);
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
    let spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    spacer.set_height_request(ui::layout::BAR_HEIGHT as i32);
    layout.append(&spacer);
    let stage = gtk::Overlay::builder().child(&layout).build();
    let controls = gtk::Box::new(gtk::Orientation::Vertical, 0);
    controls.set_valign(gtk::Align::End);
    controls.set_css_classes(&["controls"]);
    let seek = seek_slider(&player);
    let timeline = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    timeline.set_height_request(28);
    let inset = (ui::layout::PADDING - ui::layout::TOOL_PADDING) as i32;
    timeline.set_margin_start(inset);
    timeline.set_margin_end(inset);
    let elapsed = gtk::Label::new(None);
    let duration = gtk::Label::new(None);
    elapsed.set_width_request(72);
    duration.set_width_request(72);
    elapsed.set_xalign(0.);
    duration.set_xalign(1.);
    seek.set_hexpand(true);
    seek.add_css_class("seek");
    seek.update_property(&[gtk::accessible::Property::Label("播放进度")]);
    timeline.append(&elapsed);
    let track = gtk::Overlay::builder().child(&seek).hexpand(true).build();
    track.set_height_request(24);
    track.set_valign(gtk::Align::Center);
    let marks = timeline_marks(&player);
    track.add_overlay(&marks);
    timeline.append(&track);
    timeline.append(&duration);
    controls.append(&timeline);
    let [left, center, right] = std::array::from_fn(|_| {
        gtk::Box::new(gtk::Orientation::Horizontal, ui::layout::GAP as i32)
    });
    let row = gtk::CenterBox::new();
    row.set_start_widget(Some(&left));
    row.set_center_widget(Some(&center));
    row.set_end_widget(Some(&right));
    center.set_spacing(0);
    center.set_margin_start(10);
    right.set_spacing(6);
    row.set_margin_top(9);
    row.set_margin_bottom(11);
    controls.append(&row);
    stage.add_overlay(&controls);
    window.set_child(Some(&stage));
    window.set_size_request(ui::layout::MIN_WIDTH as i32, ui::layout::MIN_HEIGHT as i32);
    let mut buttons = Vec::new();
    for (row, group) in [&left, &center, &right].into_iter().zip(ui::GROUPS) {
        for &c in group {
            buttons.push((c, button(row, &player, c)));
        }
    }
    let volume = volume::Volume::new(&player);
    left.append(&volume.widget);
    let percent = gtk::Label::new(None);
    percent.set_width_request(ui::layout::PERCENT_WIDTH as i32);
    left.append(&percent);
    let mut bar_width = 0;
    video.set_focusable(true);
    video.grab_focus();
    bind_controls(&window, &controls, &track, &player);
    let keyboard = bind_input(&window, &video, &player);
    let ime = gtk::IMMulticontext::new();
    ime.set_client_widget(Some(&window));
    let session = player.clone();
    ime.connect_commit(move |_, text| session.borrow_mut().dispatch(Action::Text(text.into())));
    let session = player.clone();
    window.connect_close_request(move |_| {
        if session.borrow_mut().handle_close_request() {
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });
    window.present();

    let mut previous = player_core::State::default();
    let mut frame_style = ui::title::WindowFrame::default();
    drive(&window, move |window| {
        let mut player = player.borrow_mut();
        if video.width() > 0 && video.height() > 0 {
            player.resize_in_window(
                video.width() as u32,
                video.height() as u32,
                window.width() as u32,
            );
        }
        #[cfg(target_os = "linux")]
        player.attach_x11_window(
            window
                .surface()
                .and_downcast::<gdk4_x11::X11Surface>()
                .map(|surface| surface.xid() as u32),
        );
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
        let fast_refresh = player.refresh_interval() < Duration::from_millis(30);
        let state = player.state().clone();
        drop(player);
        match request {
            Some(player_core::WindowRequest::Raise) => window.present(),
            Some(player_core::WindowRequest::Quit) => {
                window.destroy();
                return false;
            }
            None => {}
        }
        if let Some(frame) = frame {
            let (image, background) = match frame {
                Presentation::Video {
                    picture,
                    background,
                } => (texture(picture), background.map(texture)),
                Presentation::Canvas(f) => (frame_texture(f), None),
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
        let frame = title.update(&state, &previous, window);
        if frame.width != frame_style.width {
            let inset = frame.width as i32;
            stage.set_margin_start(inset);
            stage.set_margin_end(inset);
            stage.set_margin_bottom(inset);
        }
        if previous.title != state.title {
            window.set_title(Some(&state.window_title()));
        }
        if previous.accessible_text != state.accessible_text {
            video.update_property(&[gtk::accessible::Property::Label(&state.accessible_text)]);
        }
        if previous.timeline != state.timeline
            || previous.can_seek != state.can_seek
            || previous.theme != state.theme
        {
            marks.queue_draw();
        }
        spacer.set_visible(state.controls && !state.fullscreen);
        controls.set_visible(state.controls);
        if previous.cursor_visible != state.cursor_visible {
            video.set_cursor_from_name((!state.cursor_visible).then_some("none"));
        }
        if previous.theme != state.theme || frame.color != frame_style.color {
            let frame_color = frame.color;
            let ui::ControlsStyle {
                top,
                bottom,
                edge,
                hover,
                ..
            } = state.controls_style();
            let ui::Colors {
                text: fg,
                accent,
                selected,
                slider_groove,
                ..
            } = state.colors();
            style.load_from_data(&format!(
                "@define-color frame_color #{frame_color:06x};
                 @define-color base #{bottom:06x}; @define-color edge #{edge:06x}; @define-color selected #{selected:06x}; @define-color fg #{fg:06x};
                 @define-color accent #{accent:06x}; @define-color hover #{hover:06x};
                 @define-color seek_row #{top:06x}; @define-color groove #{slider_groove:06x};
                 {}",
                include_str!("player.css")
            ));
        }
        frame_style = frame;
        if previous.times() != state.times() {
            let (start, end) = state.times();
            elapsed.set_text(start);
            duration.set_text(end);
        }
        let width = stage.width() as u32;
        if width != bar_width {
            bar_width = width;
            volume
                .widget
                .set_width_request(ui::layout::volume_width(width) as i32);
            for ((_, button), gap) in buttons
                .iter()
                .skip(1)
                .zip(ui::layout::transport_gaps(width))
            {
                button.set_margin_start(gap as i32);
            }
        }
        volume.widget.set_visible(!state.compact);
        percent.set_visible(!state.compact);
        if state.toolbar_changed(&previous) {
            volume.sync(&state);
            percent.set_markup(&format!(
                "<span foreground=\"#{:06x}\">{}%</span>",
                state.volume_text_color(),
                state.volume
            ));
            track.set_sensitive(state.can_seek);
            for (c, button) in &buttons {
                if *c == Control::Playlist {
                    if state.playlist_open {
                        button.add_css_class("selected");
                    } else {
                        button.remove_css_class("selected");
                    }
                    button.update_state(&[gtk::accessible::State::Pressed(
                        if state.playlist_open {
                            gtk::AccessibleTristate::True
                        } else {
                            gtk::AccessibleTristate::False
                        },
                    )]);
                }
                button.set_sensitive(c.enabled(&state));
                button.set_tooltip_text(Some(&c.tooltip(&state)));
                button.update_property(&[gtk::accessible::Property::Label(c.label(&state))]);
                if let Some(icon) = c.icon(&state) {
                    if previous.theme.is_empty() || c.icon(&previous) != Some(icon) {
                        let size = c.icon_size();
                        let texture = gdk::MemoryTexture::new(
                            size as i32,
                            size as i32,
                            gdk::MemoryFormat::R8g8b8a8,
                            &glib::Bytes::from_owned(icon.rgba(size)),
                            size as usize * 4,
                        );
                        let image = gtk::Image::from_paintable(Some(&texture));
                        image.set_pixel_size(size as i32);
                        image.set_halign(gtk::Align::Center);
                        image.set_valign(gtk::Align::Center);
                        button.set_child(Some(&image));
                    }
                } else {
                    button.set_label(&state.rate_label());
                }
            }
        }
        seek.set_value(state.progress);
        previous = state;
        fast_refresh
    });
}

fn drive(
    window: &gtk::ApplicationWindow,
    refresh: impl FnMut(&gtk::ApplicationWindow) -> bool + 'static,
) {
    let refresh = Rc::new(RefCell::new(refresh));
    let weak = window.downgrade();
    let last_frame = Rc::new(Cell::new(None::<Instant>));
    // 最小化后 GTK 可能暂停帧时钟，仍需响应桌面控制和播放结束事件。
    let fallback = Duration::from_millis(33);
    let timer = glib::timeout_add_local(fallback, move || {
        let Some(window) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if last_frame.get().is_some_and(|t| t.elapsed() < 2 * fallback) {
            return glib::ControlFlow::Continue;
        }
        if refresh.borrow_mut()(&window) && last_frame.get().is_none() {
            last_frame.set(Some(Instant::now()));
            let refresh = refresh.clone();
            let last_frame = last_frame.clone();
            window.add_tick_callback(move |window, _| {
                let fast_refresh = refresh.borrow_mut()(window);
                last_frame.set(fast_refresh.then(Instant::now));
                fast_refresh.into()
            });
        }
        glib::ControlFlow::Continue
    });
    let timer_slot = RefCell::new(Some(timer));
    window.connect_destroy(move |_| {
        if let Some(timer) = timer_slot.borrow_mut().take() {
            timer.remove();
        }
    });
}

fn bind_controls(
    window: &gtk::ApplicationWindow,
    controls: &gtk::Box,
    track: &gtk::Overlay,
    player: &Session,
) {
    let motion = gtk::EventControllerMotion::new();
    let session = player.clone();
    motion.connect_enter(move |_, _, _| session.borrow_mut().dispatch(Action::ControlsHover(true)));
    let session = player.clone();
    motion.connect_leave(move |_| session.borrow_mut().dispatch(Action::ControlsHover(false)));
    controls.add_controller(motion);

    let focus = gtk::EventControllerFocus::new();
    let session = player.clone();
    let weak = window.downgrade();
    focus.connect_enter(move |_| {
        let keyboard = weak.upgrade().is_some_and(|w| w.gets_focus_visible());
        session
            .borrow_mut()
            .dispatch(Action::ControlsFocus(keyboard));
    });
    let session = player.clone();
    focus.connect_leave(move |_| session.borrow_mut().dispatch(Action::ControlsFocus(false)));
    controls.add_controller(focus.clone());
    let session = player.clone();
    window.connect_focus_visible_notify(move |window| {
        session.borrow_mut().dispatch(Action::ControlsFocus(
            window.gets_focus_visible() && focus.contains_focus(),
        ));
    });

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
    track.add_controller(preview);

    // 用标记层所在轨道的宽度换算位置，避开 Scale 主题内边距。键盘仍走 change-value。
    let drag = gtk::GestureDrag::new();
    drag.set_propagation_phase(gtk::PropagationPhase::Capture);
    let session = player.clone();
    drag.connect_drag_begin(move |drag, x, _| {
        if let Some(view) = drag.widget() {
            drag.set_state(gtk::EventSequenceState::Claimed);
            session
                .borrow_mut()
                .dispatch(Action::Scrub((x / view.width() as f64).clamp(0., 1.)));
        }
    });
    let session = player.clone();
    drag.connect_drag_update(move |drag, dx, _| {
        if let (Some(view), Some((x, _))) = (drag.widget(), drag.start_point()) {
            session.borrow_mut().dispatch(Action::Scrub(
                ((x + dx) / view.width() as f64).clamp(0., 1.),
            ));
        }
    });
    let session = player.clone();
    drag.connect_drag_end(move |_, _, _| session.borrow_mut().dispatch(Action::CommitSeek));
    let session = player.clone();
    drag.connect_cancel(move |_, _| session.borrow_mut().dispatch(Action::CancelSeek));
    track.add_controller(drag.clone());

    let session = player.clone();
    window.connect_is_active_notify(move |window| {
        if !window.is_active() {
            let mut player = session.borrow_mut();
            player.dispatch(Action::CancelSeek);
            player.dispatch(Action::Leave);
            player.dispatch(Action::Surface(E::Leave, 0., 0.));
            player.dispatch(Action::ControlsHover(false));
            player.dispatch(Action::ControlsFocus(false));
            drop(player);
            drag.reset();
        }
    });
}

fn bind_surface(video: &gtk::Picture, dispatch: impl Fn(Action) + Clone + 'static) {
    let click = gtk::GestureClick::new();
    let send = dispatch.clone();
    click.connect_pressed(move |event, count, x, y| {
        let Some(view) = event.widget() else { return };
        view.grab_focus();
        let (x, y) = (x / view.width() as f64, y / view.height() as f64);
        let modifiers = event.current_event_state();
        let event = match event.current_button() {
            3 => E::Context,
            1 if modifiers.contains(gdk::ModifierType::CONTROL_MASK) => E::Toggle,
            1 if modifiers.contains(gdk::ModifierType::SHIFT_MASK) => E::Range,
            1 if count == 2 => E::Double,
            1 => E::Down,
            _ => return,
        };
        send(Action::Surface(event, x, y));
        if event == E::Down {
            send(Action::Pointer(x, y));
        }
    });
    let send = dispatch.clone();
    click.connect_released(move |event, _, x, y| {
        if event.current_button() == 1
            && let Some(view) = event.widget()
        {
            send(Action::Surface(
                E::Up,
                x / view.width() as f64,
                y / view.height() as f64,
            ));
        }
    });
    click.set_button(0);
    video.add_controller(click);

    let motion = gtk::EventControllerMotion::new();
    let send = dispatch.clone();
    motion.connect_motion(move |event, x, y| {
        if let Some(view) = event.widget() {
            send(Action::Surface(
                E::Move,
                x / view.width() as f64,
                y / view.height() as f64,
            ));
        }
    });
    let send = dispatch.clone();
    motion.connect_leave(move |_| send(Action::Surface(E::Leave, 0., 0.)));
    video.add_controller(motion);

    let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    let send = dispatch;
    wheel.connect_scroll(move |_, _, y| {
        send(Action::Scroll(-y));
        glib::Propagation::Stop
    });
    video.add_controller(wheel);
}

fn bind_input(
    window: &gtk::ApplicationWindow,
    video: &gtk::Picture,
    player: &Session,
) -> gtk::EventControllerKey {
    let session = player.clone();
    bind_surface(video, move |action| session.borrow_mut().dispatch(action));

    let drop = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let session = player.clone();
    drop.connect_drop(move |_, value, _, _| {
        let Ok(files) = value.get::<gdk::FileList>() else {
            return false;
        };
        let paths = files.files().iter().filter_map(gio::File::path).collect();
        session.borrow_mut().dispatch(Action::DropFiles(paths));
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
            gdk::Key::ISO_Left_Tab => "Tab".into(),
            _ => match key.to_unicode().filter(|c| !c.is_control()) {
                Some(c) => c.to_string(),
                None => key.name().unwrap_or_default().to_string(),
            },
        };
        if state.intersects(gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK) {
            return glib::Propagation::Proceed;
        }
        let name = ui::shortcuts::chord(
            &name,
            state.contains(gdk::ModifierType::CONTROL_MASK),
            key == gdk::Key::ISO_Left_Tab || state.contains(gdk::ModifierType::SHIFT_MASK),
            false,
        );
        session.borrow_mut().dispatch(Action::Key(name));
        glib::Propagation::Stop
    });
    window.add_controller(keyboard.clone());
    keyboard
}
