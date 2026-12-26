use eframe::egui::{
    self, Color32, Event, Key, Sense, TextureOptions, ViewportCommand, WindowLevel,
};
use player_core::{Action, Control, Player, Presentation, Texture, ui};
use std::time::Duration;

struct Viewer {
    player: Player,
    icons: std::collections::HashMap<ui::Icon, egui::TextureHandle>,
    frame: Option<egui::TextureHandle>,
    background: Option<egui::TextureHandle>,
    fullscreen: bool,
    on_top: bool,
    preview: bool,
    theme: String,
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
        handle.set(pixels, TextureOptions::LINEAR);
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
            self.player.dispatch(Action::Files(files));
        }
        for event in events {
            let action = match event {
                Event::PointerMoved(_) => Action::Motion,
                Event::MouseWheel { delta, .. } => Action::Scroll(delta.y.into()),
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
                    let ctrl = if modifiers.command { "Ctrl+" } else { "" };
                    let shift = if modifiers.shift && name != "?" {
                        "Shift+"
                    } else {
                        ""
                    };
                    Action::Key(format!("{ctrl}{shift}{name}"))
                }
                Event::Text(text)
                | Event::Paste(text)
                | Event::Ime(egui::ImeEvent::Commit(text))
                    if self.player.text_input() =>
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
            let (bg, fg, accent, hover) = player_core::palette(&self.theme);
            let rgb = |color: u32| {
                let [_, r, g, b] = color.to_be_bytes();
                Color32::from_rgb(r, g, b)
            };
            visuals.panel_fill = rgb(bg);
            visuals.override_text_color = Some(rgb(fg));
            visuals.widgets.hovered.weak_bg_fill = rgb(hover);
            visuals.selection.bg_fill = rgb(accent);
            ctx.set_visuals(visuals);
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let state = self.player.state().clone();
        let (elapsed, duration) = state.times();
        let mut position = state.progress;
        ui.spacing_mut().interact_size.y = 30.;
        let seek = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                ui.add_sized([68., 30.], egui::Label::new(elapsed));
                ui.spacing_mut().slider_width = ui.available_width() - 72.;
                let seek = ui.add_enabled(
                    state.can_seek,
                    egui::Slider::new(&mut position, 0.0..=1.)
                        .show_value(false)
                        .trailing_fill(true),
                );
                ui.add_sized([68., 30.], egui::Label::new(duration));
                seek
            })
            .inner;
        if seek.changed() {
            self.player.dispatch(Action::Seek(position));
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
            ui.spacing_mut().item_spacing.x = 2.;
            let center = ui.max_rect().center().x;
            for c in ui::controls() {
                if c == Control::Previous {
                    ui.add_space((center - 97. - ui.cursor().left()).max(0.));
                }
                if c == Control::Open {
                    ui.add_space((ui.available_width() - 142.).max(0.));
                }
                let button = match c.icon(&state) {
                    Some(icon) => {
                        let tex = self.icons.entry(icon).or_insert_with(|| {
                            ui.ctx().load_texture(
                                "icon",
                                egui::ColorImage::from_rgba_unmultiplied([44, 44], &icon.rgba(44)),
                                TextureOptions::LINEAR,
                            )
                        });
                        egui::Button::image(egui::Image::new((tex.id(), egui::vec2(22., 22.))))
                    }
                    None => egui::Button::new(&state.rate),
                }
                .min_size(egui::vec2(c.width() as f32, 36.))
                .frame_when_inactive(false);
                let button = if c == Control::Toggle && c.enabled(&state) {
                    button
                        .frame_when_inactive(true)
                        .fill(ui.visuals().selection.bg_fill)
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
                    let mut volume = state.volume;
                    ui.spacing_mut().slider_width = 88.;
                    if ui
                        .add(
                            egui::Slider::new(&mut volume, 0..=150)
                                .show_value(false)
                                .trailing_fill(true),
                        )
                        .on_hover_text(format!("音量 {}%", state.volume))
                        .changed()
                    {
                        self.player.dispatch(Action::Volume(volume));
                    }
                }
            }
        });
    }
}

impl eframe::App for Viewer {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.input(ctx);
        self.player.tick();
        match self.player.take_window_request() {
            Some(player_core::WindowRequest::Raise) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            Some(player_core::WindowRequest::Quit) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
        self.window(ctx, frame);
        ctx.request_repaint_after(Duration::from_millis(33));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        if self.player.state().controls {
            egui::Panel::bottom("controls")
                .exact_size(ui::layout::BAR_HEIGHT as f32)
                .show(ui, |ui| self.controls(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
                self.player
                    .resize(rect.width() as u32, rect.height() as u32);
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
                if response.double_clicked() {
                    self.player.dispatch(Action::Fullscreen);
                } else if response.clicked()
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    let ratio = (pos - rect.min) / rect.size();
                    self.player
                        .dispatch(Action::Pointer(ratio.x.into(), ratio.y.into()));
                }
            });
    }
}

fn main() -> eframe::Result {
    let player = Player::new("egui");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000., 650.])
            .with_min_inner_size([ui::layout::MIN_WIDTH as f32, 320.]),
        ..Default::default()
    };
    eframe::run_native(
        "VideoPlayer · egui",
        options,
        Box::new(move |cc| {
            load_fonts(&cc.egui_ctx);
            Ok(Box::new(Viewer {
                player,
                frame: None,
                background: None,
                icons: Default::default(),
                fullscreen: false,
                on_top: false,
                preview: false,
                theme: String::new(),
            }))
        }),
    )
}
