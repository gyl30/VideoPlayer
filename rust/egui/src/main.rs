mod title;
mod volume;
use eframe::egui::{
    self, Color32, Event, Key, Sense, TextureOptions, ViewportCommand, WindowLevel,
};
use player_core::{
    Action, Control, Player, Presentation, Texture,
    ui::{self, SurfaceEvent},
};

use std::{
    cell::{OnceCell, RefCell},
    time::{Duration, Instant},
};

struct Viewer {
    ctx: egui::Context,
    idle: Option<(Instant, player_core::State)>,
    closing: bool,
    player: Player,
    #[cfg(target_os = "linux")]
    window_events: Option<player_x11::WindowEvents>,
    caption: player_core::TitleBar,
    caption_texture: Option<egui::TextureHandle>,
    icons: std::collections::HashMap<ui::Icon, egui::TextureHandle>,
    frame: Option<egui::TextureHandle>,
    background: Option<egui::TextureHandle>,
    fullscreen: bool,
    on_top: bool,
    preview: bool,
    theme: String,
    title: String,
    controls_hover: bool,
    controls_focus: bool,
    scrubbing: bool,
}

fn surface_position(rect: egui::Rect, pos: egui::Pos2) -> (f64, f64) {
    let local = pos - rect.min;
    (
        f64::from(local.x) / f64::from(rect.width()),
        f64::from(local.y) / f64::from(rect.height()),
    )
}

fn rgb(color: u32) -> Color32 {
    let [_, r, g, b] = color.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

fn pixels(texture: Texture) -> egui::ColorImage {
    let colors = texture
        .as_ref()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[b, g, r, _]| Color32::from_rgb(r, g, b))
        .collect();
    egui::ColorImage::new(texture.size(), colors)
}

fn upload(ctx: &egui::Context, slot: &mut Option<egui::TextureHandle>, pixels: egui::ColorImage) {
    if let Some(handle) = slot {
        if handle.size() == pixels.size {
            handle.set_partial([0, 0], pixels, TextureOptions::LINEAR);
        } else {
            handle.set(pixels, TextureOptions::LINEAR);
        }
    } else {
        *slot = Some(ctx.load_texture("video", pixels, TextureOptions::LINEAR));
    }
}

fn load_fonts(ctx: &egui::Context) {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let Some(id) = db.query(&fontdb::Query {
        families: &[
            "Noto Sans CJK SC",
            "Source Han Sans SC",
            "PingFang SC",
            "Microsoft YaHei",
            "WenQuanYi Micro Hei",
        ]
        .map(fontdb::Family::Name),
        ..Default::default()
    }) else {
        return;
    };
    db.with_face_data(id, |bytes, index| {
        let mut fonts = egui::FontDefinitions::default();
        let mut data = egui::FontData::from_owned(bytes.to_owned());
        data.index = index;
        fonts.font_data.insert("cjk".into(), data.into());
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .push("cjk".into());
        ctx.set_fonts(fonts);
    });
}

impl Viewer {
    fn content(&self, ctx: &egui::Context, mut bounds: egui::Rect) -> (egui::Rect, Color32) {
        let state = self.player.state();
        let frame = title::window(ctx).frame(&state.theme, state.fullscreen);
        let inset = frame.width as f32;
        bounds.min += egui::vec2(inset, self.header_height());
        bounds.max -= egui::vec2(inset, inset);
        (bounds, rgb(frame.color))
    }

    fn pointer(&mut self, ctx: &egui::Context, pos: egui::Pos2, kind: SurfaceEvent) {
        let (mut rect, _) = self.content(ctx, ctx.content_rect());
        let state = self.player.state();
        if kind == SurfaceEvent::Down && !state.fullscreen && title::edge(ctx, pos).is_some() {
            return;
        }
        let over_controls = (state.controls || state.fullscreen)
            && pos.y >= rect.bottom() - ui::layout::BAR_HEIGHT as f32;
        if state.controls && !state.fullscreen {
            rect.max.y -= ui::layout::BAR_HEIGHT as f32;
        }
        if kind == SurfaceEvent::Move && over_controls != self.controls_hover {
            self.controls_hover = over_controls;
            self.player.dispatch(Action::ControlsHover(over_controls));
            if over_controls {
                self.player
                    .dispatch(Action::Surface(SurfaceEvent::Leave, 0., 0.));
            }
        }
        if pos.y < rect.min.y && kind != SurfaceEvent::Up {
            self.player
                .dispatch(Action::Surface(SurfaceEvent::Leave, 0., 0.));
            return;
        }
        if !self.scrubbing && (!over_controls || kind == SurfaceEvent::Up) {
            let (x, y) = surface_position(rect, pos);
            self.player.dispatch(Action::Surface(kind, x, y));
        }
    }

    fn input(&mut self, ctx: &egui::Context) {
        let (events, files) = ctx.input(|input| {
            let files: Vec<_> = input
                .raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect();
            (input.events.clone(), files)
        });
        if !files.is_empty() {
            self.player.dispatch(Action::DropFiles(files));
        }
        let text_input = self.player.text_input();
        for event in events {
            let action = match event {
                Event::PointerMoved(pos) => {
                    self.pointer(ctx, pos, SurfaceEvent::Move);
                    continue;
                }
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } => {
                    self.pointer(
                        ctx,
                        pos,
                        if pressed {
                            SurfaceEvent::Down
                        } else {
                            SurfaceEvent::Up
                        },
                    );
                    continue;
                }
                Event::WindowFocused(false) | Event::PointerGone => {
                    if matches!(event, Event::WindowFocused(false)) {
                        self.scrubbing = false;
                        self.player.dispatch(Action::CancelSeek);
                    }
                    self.controls_hover = false;
                    self.player.dispatch(Action::ControlsHover(false));
                    Action::Surface(SurfaceEvent::Leave, 0., 0.)
                }
                Event::MouseWheel { delta, .. } => {
                    let state = self.player.state();
                    let (rect, _) = self.content(ctx, ctx.content_rect());
                    if state.controls
                        && !state.compact
                        && ctx.pointer_hover_pos().is_some_and(|pos| {
                            ui::layout::volume_hit(
                                (pos.x - rect.left()).into(),
                                (rect.bottom() - pos.y).into(),
                                rect.width() as u32,
                            )
                        })
                    {
                        Action::VolumeStep(delta.y.into())
                    } else {
                        Action::Scroll(delta.y.into())
                    }
                }
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    if !self.player.state().menu_open
                        && (key == Key::Tab
                            || (matches!(
                                key,
                                Key::Space
                                    | Key::Enter
                                    | Key::ArrowLeft
                                    | Key::ArrowRight
                                    | Key::ArrowUp
                                    | Key::ArrowDown
                            ) && ctx.memory(|m| m.focused().is_some())))
                    {
                        continue;
                    }
                    if self.player.state().menu_open {
                        ctx.input_mut(|i| {
                            i.consume_key(modifiers, key);
                        });
                    }
                    let name = match key {
                        Key::Enter | Key::Escape | Key::Tab | Key::Space | Key::Backspace => {
                            key.name()
                        }
                        Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => {
                            key.name()
                        }
                        _ => key.symbol_or_name(),
                    };
                    Action::Key(ui::shortcuts::chord(
                        name,
                        modifiers.command,
                        modifiers.shift,
                        modifiers.alt,
                    ))
                }
                Event::Text(text)
                | Event::Paste(text)
                | Event::Ime(egui::ImeEvent::Commit(text))
                    if text_input && self.player.text_input() =>
                {
                    Action::Text(text)
                }
                _ => continue,
            };
            self.player.dispatch(action);
        }
    }

    fn window(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if self.player.state().on_top && !self.on_top && player_core::is_wayland(frame) {
            self.player.on_top_failed();
        }
        let state = self.player.state();
        let title = state.window_title();
        if self.title != title {
            self.title = title;
            ctx.send_viewport_cmd(ViewportCommand::Title(self.title.clone()));
        }
        if self.fullscreen != state.fullscreen {
            self.fullscreen = state.fullscreen;
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
        }
        if self.on_top != state.on_top {
            self.on_top = state.on_top;
            ctx.send_viewport_cmd(ViewportCommand::WindowLevel(if self.on_top {
                WindowLevel::AlwaysOnTop
            } else {
                WindowLevel::Normal
            }));
        }
        if self.theme != state.theme {
            self.theme = state.theme.clone();
            let mut visuals = if self.theme == "dark" {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            let (bg, fg, accent, _) = player_core::palette(&self.theme);
            visuals.handle_shape = egui::style::HandleShape::Circle;
            visuals.panel_fill = rgb(bg);
            visuals.override_text_color = Some(rgb(fg));
            visuals.widgets.hovered.weak_bg_fill = rgb(state.controls_style().hover);
            visuals.selection.bg_fill = rgb(accent);
            ctx.set_visuals(visuals);
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let state = self.player.state().clone();
        let (elapsed, duration) = state.times();
        let mut position = state.progress;
        ui.spacing_mut().interact_size.y = 28.;
        ui.spacing_mut().item_spacing.y = 9.;
        let seek = ui
            .horizontal(|ui| {
                let inset = (ui::layout::PADDING - ui::layout::TOOL_PADDING) as f32;
                ui.add_space(inset);
                ui.spacing_mut().item_spacing.x = 4.;
                ui.add_sized([68., 28.], egui::Label::new(elapsed));
                ui.spacing_mut().slider_width = ui.available_width() - 72. - inset;
                ui.spacing_mut().interact_size.y = 17.;
                ui.spacing_mut().slider_rail_height = 4.;
                ui.visuals_mut().widgets.inactive.bg_fill = rgb(state.colors().slider_groove);
                ui.visuals_mut().widgets.inactive.fg_stroke =
                    egui::Stroke::new(2., rgb(state.colors().accent));
                let seek = ui.add_enabled(
                    state.can_seek,
                    egui::Slider::new(&mut position, 0.0..=1.)
                        .smart_aim(false)
                        .show_value(false)
                        .trailing_fill(true),
                );
                ui.ctx().accesskit_node_builder(seek.id, |node| {
                    node.set_label("播放进度");
                    node.set_value(elapsed);
                });
                ui.add_sized([68., 28.], egui::Label::new(duration));
                seek
            })
            .inner;
        let track =
            egui::Rect::from_center_size(seek.rect.center(), egui::vec2(seek.rect.width(), 22.));
        let x = |v: f64| (track.left() + track.width() * v as f32).min(track.right() - 2.);
        let accent = ui.visuals().selection.bg_fill;
        if state.can_seek {
            let center = egui::lerp(seek.rect.shrink(7.).x_range(), position as f32);
            ui.painter().circle_filled(
                egui::pos2(center, seek.rect.center().y),
                5.,
                Color32::WHITE,
            );
        }
        if let Some((a, b)) = state.timeline.a.zip(state.timeline.b) {
            let range = egui::Rect::from_min_size(
                egui::pos2(x(a), track.top()),
                egui::vec2((x(b) - x(a)).max(2.), 2.),
            );
            ui.painter().rect_filled(range, 0., accent);
        }
        for (value, label) in state.timeline.markers() {
            let (top, color) = if label.is_empty() {
                (track.bottom() - 3., ui.visuals().text_color())
            } else {
                (track.top(), accent)
            };
            let mark = egui::Rect::from_min_max(
                egui::pos2(x(value), top),
                egui::pos2(x(value) + 2., track.bottom()),
            );
            ui.painter().rect_filled(mark, 0., color);
        }
        if seek.changed() {
            if seek.is_pointer_button_down_on() || self.scrubbing {
                self.scrubbing = true;
                let fraction = seek.interact_pointer_pos().map_or(position, |p| {
                    f64::from(((p.x - seek.rect.left()) / seek.rect.width()).clamp(0., 1.))
                });
                self.player.dispatch(Action::Scrub(fraction));
            } else {
                self.player.dispatch(Action::Seek(position));
            }
        }
        if self.scrubbing && !seek.is_pointer_button_down_on() {
            self.scrubbing = false;
            self.player.dispatch(Action::CommitSeek);
        }
        if let Some(cursor) = seek.hover_pos() {
            let ratio = (cursor.x - seek.rect.left()) / seek.rect.width();
            self.player
                .dispatch(Action::Hover(ratio.clamp(0., 1.).into()));
            self.preview = true;
        } else if self.preview {
            self.player.dispatch(Action::Leave);
            self.preview = false;
        }

        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(2., 2.);
            ui.set_height(48.);
            let left = ui.max_rect().left() - ui::layout::TOOL_PADDING as f32;
            let width = ui.max_rect().width() as u32 + 2 * ui::layout::TOOL_PADDING;
            ui.spacing_mut().item_spacing.x = 0.;
            for (c, x) in ui::layout::positions(width) {
                ui.add_space((left + x as f32 - ui.cursor().left()).max(0.));
                let icon = c.glyph(&state);
                let size = c.icon_size();
                let tex = self.icons.entry(icon).or_insert_with(|| {
                    ui.ctx().load_texture(
                        "icon",
                        egui::ColorImage::from_rgba_unmultiplied(
                            [size as usize; 2],
                            &icon.rgba(size),
                        ),
                        TextureOptions::LINEAR,
                    )
                });
                let image = egui::Image::new((tex.id(), egui::Vec2::splat(size as f32)));
                let button = if c == Control::Speed {
                    egui::Button::new((&state.rate, image))
                } else {
                    egui::Button::image(image)
                }
                .min_size(egui::vec2(c.width() as f32, c.height() as f32))
                .frame_when_inactive(false);
                let button = if c == Control::Playlist && state.playlist_open {
                    button
                        .frame_when_inactive(true)
                        .fill(rgb(state.colors().selected))
                } else {
                    button
                };
                let response = ui
                    .add_enabled(c.enabled(&state), button)
                    .on_hover_text(c.tooltip(&state));
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        c.enabled(&state),
                        c.label(&state),
                    )
                });
                if response.clicked() {
                    self.player.dispatch(c.into());
                }
                if c == Control::Mute && !state.compact {
                    ui.add_space(ui::layout::GAP as f32);
                    ui.scope(|ui| volume::show(ui, &mut self.player, width));
                    ui.add_space(ui::layout::GAP as f32);
                    ui.add_sized(
                        [ui::layout::PERCENT_WIDTH as f32, 32.],
                        egui::Label::new(
                            egui::RichText::new(format!("{}%", state.volume))
                                .size(12.)
                                .color(rgb(state.volume_text_color())),
                        ),
                    );
                }
            }
        });
    }

    fn poll_window_events(&mut self) {
        #[cfg(target_os = "linux")]
        while let Some(events) = &mut self.window_events {
            match events.poll() {
                Ok(Some(player_x11::WindowEvent::MediaKey(key))) => {
                    self.player.dispatch(Action::Key(key.into()))
                }
                Ok(Some(player_x11::WindowEvent::Focus(_))) => {}
                Ok(None) => break,
                Err(error) => {
                    eprintln!("读取窗口事件失败 {error}");
                    self.window_events = None;
                }
            }
        }
    }

    fn idle_interval(&self) -> Duration {
        self.player
            .refresh_interval()
            .min(Duration::from_millis(25))
    }

    fn poll_idle(&mut self) -> Option<Duration> {
        let (deadline, _) = self.idle.as_ref()?;
        let now = Instant::now();
        if *deadline > now {
            return Some(*deadline - now);
        }
        self.poll_window_events();
        self.player.tick();
        let wait = self.idle_interval();
        let (deadline, last) = self.idle.as_mut()?;
        *deadline = Instant::now() + wait;
        if self.player.needs_redraw() || self.player.state() != last {
            self.ctx.request_repaint();
        }
        Some(wait)
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.poll_window_events();
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.player.handle_close_request() {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            } else {
                self.closing = true;
            }
        }
        self.input(ctx);
        self.player.attach_winit_window(player_core::x11_id(frame));
        self.player.tick();
        match self.player.take_window_request() {
            Some(player_core::WindowRequest::Raise) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            Some(player_core::WindowRequest::Quit) => {
                self.player.dispatch(Action::ExitFullscreen);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
        self.window(ctx, frame);
        let state = self.player.state();
        if state.menu_open || state.playing && !state.paused {
            self.idle = None;
            ctx.request_repaint_after(self.player.refresh_interval());
        } else {
            self.idle = Some((Instant::now() + self.idle_interval(), state.clone()));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        ui.ctx()
            .accesskit_node_builder(egui::accesskit_root_id(), |node| {
                node.set_label(self.title.as_str());
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let outer = ui.max_rect();
                let (bounds, color) = self.content(ui.ctx(), outer);
                if !self.player.state().fullscreen {
                    ui.painter().rect_filled(outer, 0., color);
                    self.header(ui, outer);
                }
                let state = self.player.state();
                let mut visible = bounds;
                if state.controls {
                    visible.max.y -= ui::layout::BAR_HEIGHT as f32;
                }
                if state.fullscreen && !state.cursor_visible {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                }
                let response = ui.allocate_rect(visible, Sense::click_and_drag());
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Image, true, &state.accessible_text)
                });
                let rect = if state.fullscreen { bounds } else { visible };
                self.player.resize_in_window(
                    rect.width() as u32,
                    rect.height() as u32,
                    outer.width() as u32,
                );
                if self.player.text_input() {
                    let (x, y) = ui::layout::name_input_origin(rect.width().into());
                    let origin = rect.min + egui::vec2(x as f32, y as f32);
                    ui.ctx().output_mut(|out| {
                        out.ime = Some(egui::output::IMEOutput {
                            rect: egui::Rect::from_min_size(origin, egui::vec2(300., 28.)),
                            cursor_rect: egui::Rect::from_min_size(origin, egui::vec2(1., 24.)),
                            should_interrupt_composition: false,
                        });
                    });
                }
                if let Some(frame) = self.player.presentation() {
                    let (image, background) = match frame {
                        Presentation::Video {
                            picture,
                            background,
                        } => (pixels(picture), background),
                        Presentation::Canvas(f) => (
                            egui::ColorImage::from_rgba_unmultiplied(
                                [f.width as usize, f.height as usize],
                                &f.rgba,
                            ),
                            None,
                        ),
                    };
                    upload(ui.ctx(), &mut self.frame, image);
                    if let Some(bg) = background {
                        upload(ui.ctx(), &mut self.background, pixels(bg));
                    } else {
                        self.background = None;
                    }
                }
                if let Some(handle) = &self.frame {
                    let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
                    let target = if let Some(bg) = &self.background {
                        ui.painter().image(bg.id(), rect, uv, Color32::WHITE);
                        let size = handle.size_vec2();
                        let scale = (rect.width() / size.x).min(rect.height() / size.y);
                        egui::Rect::from_center_size(rect.center(), size * scale)
                    } else {
                        rect
                    };
                    ui.painter().image(handle.id(), target, uv, Color32::WHITE);
                }
                if (response.clicked() || response.secondary_clicked())
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    let (x, y) = surface_position(rect, pos);
                    let mods = ui.input(|i| i.modifiers);
                    self.player.dispatch(if response.secondary_clicked() {
                        Action::Surface(SurfaceEvent::Context, x, y)
                    } else if mods.command || mods.ctrl {
                        Action::Surface(SurfaceEvent::Toggle, x, y)
                    } else if mods.shift {
                        Action::Surface(SurfaceEvent::Range, x, y)
                    } else if response.double_clicked() {
                        Action::Surface(SurfaceEvent::Double, x, y)
                    } else {
                        Action::Pointer(x, y)
                    });
                }
                if visible.bottom() < bounds.bottom() {
                    let bar = egui::Rect::from_min_max(visible.left_bottom(), bounds.max);
                    let style = self.player.state().controls_style();
                    let mut background = egui::Mesh::default();
                    background.colored_vertex(bar.left_top(), rgb(style.top));
                    background.colored_vertex(bar.right_top(), rgb(style.top));
                    background.colored_vertex(bar.right_bottom(), rgb(style.bottom));
                    background.colored_vertex(bar.left_bottom(), rgb(style.bottom));
                    background.add_triangle(0, 1, 2);
                    background.add_triangle(0, 2, 3);
                    ui.painter().add(background);
                    ui.painter()
                        .hline(bar.x_range(), bar.top() + 0.5, (1., rgb(style.edge)));
                    let inner = bar.shrink2(egui::vec2(ui::layout::TOOL_PADDING as f32, 0.));
                    self.controls(
                        &mut ui
                            .new_child(egui::UiBuilder::new().id_salt("controls").max_rect(inner)),
                    );
                }
                let focus = ui.memory(|m| m.focused().is_some_and(|id| id != response.id))
                    && ui.input(|i| i.focused);
                if focus != self.controls_focus {
                    self.controls_focus = focus;
                    self.player.dispatch(Action::ControlsFocus(focus));
                }
            });
    }
}

struct Window<'a>(&'a RefCell<Viewer>);

impl eframe::App for Window<'_> {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.0.borrow_mut().logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.0.borrow_mut().ui(ui);
    }
}

fn main() -> eframe::Result {
    let player = Player::new("egui");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_inner_size([1000., 650.])
            .with_min_inner_size([ui::layout::MIN_WIDTH as f32, ui::layout::MIN_HEIGHT as f32]),
        ..Default::default()
    };
    let mut events = winit::event_loop::EventLoop::with_user_event().build()?;
    let viewer = OnceCell::new();
    let slot = &viewer;
    let mut app = eframe::create_native(
        "VideoPlayer · egui",
        options,
        Box::new(move |cc| {
            load_fonts(&cc.egui_ctx);
            let viewer = slot.get_or_init(|| {
                RefCell::new(Viewer {
                    ctx: cc.egui_ctx.clone(),
                    idle: None,
                    closing: false,
                    player,
                    #[cfg(target_os = "linux")]
                    window_events: if player_core::is_wayland(cc) {
                        None
                    } else {
                        player_x11::WindowEvents::watch(cc)
                            .map_err(|error| eprintln!("监听窗口事件失败 {error}"))
                            .ok()
                    },
                    caption: Default::default(),
                    caption_texture: None,
                    frame: None,
                    background: None,
                    icons: Default::default(),
                    fullscreen: false,
                    on_top: false,
                    preview: false,
                    theme: String::new(),
                    title: String::new(),
                    controls_hover: false,
                    controls_focus: false,
                    scrubbing: false,
                })
            });
            Ok(Box::new(Window(viewer)))
        }),
        &events,
    );
    let mut timeout = None;
    loop {
        match app.pump_eframe_app(&mut events, timeout) {
            eframe::EframePumpStatus::Exit(0)
                if viewer.get().is_some_and(|v| v.borrow().closing) =>
            {
                return Ok(());
            }
            eframe::EframePumpStatus::Exit(code) => {
                return Err(eframe::Error::AppCreation(
                    format!("窗口启动或运行失败，退出码 {code}").into(),
                ));
            }
            eframe::EframePumpStatus::Continue(_) => {
                timeout = viewer.get().and_then(|v| v.borrow_mut().poll_idle());
            }
        }
    }
}

#[test]
fn splitter_hits_all_seven_columns_and_neither_neighbor() {
    for width in 680..=1920 {
        for inset in [0, 1, 4] {
            let inner = width - 2 * inset;
            let rect = egui::Rect::from_min_size(
                egui::pos2(inset as f32, 44.),
                egui::vec2(inner as f32, 510.),
            );
            let playlist = inner - 260;
            let splitter =
                f64::from(playlist - 7) / f64::from(inner)..f64::from(playlist) / f64::from(inner);
            for offset in -1..=7 {
                let x = inset + playlist - 7 + offset;
                let (u, _) = surface_position(rect, egui::pos2(x as f32, 251.));
                assert_eq!(
                    splitter.contains(&u),
                    (0..7).contains(&offset),
                    "width={width} inset={inset} x={x}"
                );
            }
        }
    }
}
