use eframe::egui::{
    self, Color32, Event, Key, Sense, TextureOptions, ViewportCommand, WindowLevel,
};
use player_core::{Action, Player};
use std::time::Duration;

struct Viewer {
    player: Player,
    frame: Option<egui::TextureHandle>,
    fullscreen: bool,
    on_top: bool,
    preview: bool,
    theme: String,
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
                    let name = match key {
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

    fn window(&mut self, ctx: &egui::Context) {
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
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(state.time).size(14.));
            ui.add(egui::Label::new(state.title).truncate());
        });
        let mut position = state.progress;
        ui.spacing_mut().interact_size.y = 22.;
        ui.spacing_mut().slider_width = ui.available_width();
        let seek = ui.add(
            egui::Slider::new(&mut position, 0.0..=1.)
                .show_value(false)
                .trailing_fill(true),
        );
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
            ui.spacing_mut().button_padding = egui::vec2(9., 7.);
            ui.spacing_mut().item_spacing.x = 6.;
            let play = if state.playing && !state.paused {
                "暂停"
            } else {
                "播放"
            };
            for (label, action) in [
                ("打开", Action::Open),
                ("目录", Action::Folder),
                ("上一个", Action::Previous),
                ("−15", Action::Back),
                (play, Action::Toggle),
                ("+15", Action::Forward),
                ("下一个", Action::Next),
                ("停止", Action::Stop),
                (&format!("{}%", state.volume), Action::Mute),
            ] {
                let label = egui::RichText::new(label).size(15.);
                let button = if matches!(action, Action::Toggle) {
                    egui::Button::new(label.color(ui.visuals().panel_fill))
                        .fill(ui.visuals().selection.bg_fill)
                } else {
                    egui::Button::new(label)
                };
                if ui.add(button).clicked() {
                    self.player.dispatch(action);
                }
            }
            let mut volume = state.volume;
            ui.spacing_mut().slider_width = (ui.available_width() - 241.).max(68.);
            if ui
                .add(
                    egui::Slider::new(&mut volume, 0..=150)
                        .show_value(false)
                        .trailing_fill(true),
                )
                .changed()
            {
                self.player.dispatch(Action::Volume(volume));
            }
            for (label, action) in [
                (state.rate.as_str(), Action::Speed),
                ("列表", Action::Playlist),
                ("更多", Action::Menu),
                (
                    if state.fullscreen {
                        "退出全屏"
                    } else {
                        "全屏"
                    },
                    Action::Fullscreen,
                ),
            ] {
                if ui.button(egui::RichText::new(label).size(15.)).clicked() {
                    self.player.dispatch(action);
                }
            }
        });
    }
}

impl eframe::App for Viewer {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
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
        self.window(ctx);
        ctx.request_repaint_after(Duration::from_millis(33));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        if self.player.state().controls {
            egui::Panel::bottom("controls")
                .exact_size(94.)
                .show(ui, |ui| self.controls(ui));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
                self.player
                    .resize(rect.width() as u32, rect.height() as u32);
                if let Some(frame) = self.player.frame() {
                    let pixels = egui::ColorImage::from_rgba_unmultiplied(
                        [frame.width as usize, frame.height as usize],
                        &frame.rgba,
                    );
                    if let Some(handle) = &mut self.frame {
                        handle.set(pixels, TextureOptions::LINEAR);
                    } else {
                        self.frame = Some(ui.ctx().load_texture(
                            "video",
                            pixels,
                            TextureOptions::LINEAR,
                        ));
                    }
                }
                if let Some(handle) = &self.frame {
                    ui.painter().image(
                        handle.id(),
                        rect,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        Color32::WHITE,
                    );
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
            .with_min_inner_size([875., 350.]),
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
                fullscreen: false,
                on_top: false,
                preview: false,
                theme: String::new(),
            }))
        }),
    )
}
