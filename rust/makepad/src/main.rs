use makepad_widgets::*;
use player_core::{Action as Command, Control, Frame, Player, State};

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::shaders::*;

    Control = <Button> {
        width: Fill, height: Fill, text:""
        margin: 0, padding: 0
        draw_text: {text_style: {font_size: 11}, color: #edf1f4}
    }

    Tool = <View> {
        width: 34, height: 36, flow: Overlay, align: {x:0.5, y:0.5}
        hit = <Control> {}
        glyph = <Image> {width:22, height:22, fit:Stretch}
    }
    Clock = <Label> {width:72, text:"", draw_text:{text_style:{font_size:10}, color:#eee}}
    Track = <View> {
        show_bg: true, width: Fill, height: 20
        draw_bg: {
            instance value: 0.0
            instance tint: #07c160
            fn pixel(self) -> vec4 {
                let p = self.pos * self.rect_size
                let h = self.rect_size.y * 0.5
                let sdf = Sdf2d::viewport(p)
                sdf.box(0., h - 2., self.rect_size.x, 4., 2.)
                sdf.fill(#50565d)
                sdf.box(0., h - 2., self.rect_size.x * self.value, 4., 2.)
                sdf.fill(self.tint)
                sdf.circle(self.rect_size.x * self.value, h, 5.)
                sdf.fill(self.tint)
                return sdf.result
            }
        }
    }

    App = {{App}} {
        ui: <Root> {
            main = <Window> {
                window: {title: "VideoPlayer · makepad", inner_size: vec2(1000,650)}
                body = <View> {
                    width: Fill, height: Fill, flow: Down
                    picture = <Image> {width: Fill, height: Fill, fit: Stretch}
                    panel = <SolidView> {
                        width: Fill, height: 82, flow: Down
                        padding: {left: 12, right: 12}
                        draw_bg: {color: #1a1c1f}
                        <View> {
                            width:Fill, height:38, flow:Right, align:{y:0.5}
                            elapsed = <Clock> {}
                            seek = <Track> {}
                            duration = <Clock> {align:{x:0.5}}
                        }
                        <View> {
                            width: Fill, height: 36, flow: Right
                            <View> {
                                width: Fill, height: 36, flow: Right, spacing: 2, align:{y:0.5}
                                stop = <Tool> {}
                                speed = <Tool> {width:54, glyph={visible:false}}
                                mute = <Tool> {}
                                volume = <Track> {width: 88}
                            }
                            <View> {
                                width: Fit, height: 36, flow: Right, spacing: 2
                                previous = <Tool> {}
                                back = <Tool> {}
                                play = <Tool> {width:50}
                                forward = <Tool> {}
                                next = <Tool> {}
                            }
                            <View> {
                                width: Fill, height: 36, flow: Right, spacing: 2, align:{x:1.0}
                                open = <Tool> {}
                                playlist = <Tool> {}
                                menu = <Tool> {}
                                toggle_fullscreen = <Tool> {}
                            }
                        }
                    }
                }
            }
        }
    }
}

app_main!(App);

#[derive(Clone, Copy)]
enum Track {
    Seek,
    Volume,
}

impl Track {
    fn area(self, ui: &WidgetRef, cx: &Cx) -> Rect {
        let bar = match self {
            Self::Seek => ui.view(id!(seek)),
            Self::Volume => ui.view(id!(volume)),
        };
        bar.area().rect(cx)
    }

    fn position(self, ui: &WidgetRef, cx: &Cx, x: f64) -> f64 {
        let rect = self.area(ui, cx);
        ((x - rect.pos.x) / rect.size.x.max(1.)).clamp(0., 1.)
    }

    fn action(self, ui: &WidgetRef, cx: &Cx, x: f64) -> Command {
        let value = self.position(ui, cx, x);
        match self {
            Self::Seek => Command::Seek(value),
            Self::Volume => Command::Volume((value * 150.).round() as u32),
        }
    }
}

#[derive(Live, LiveHook)]
struct App {
    #[live]
    ui: WidgetRef,
    #[rust(Player::new("makepad"))]
    player: Player,
    #[rust]
    timer: Timer,
    #[rust]
    texture: Option<Texture>,
    #[rust]
    drag: Option<Track>,
    #[rust]
    preview: bool,
    #[rust]
    fullscreen: bool,
    #[rust]
    top: bool,
    #[rust]
    theme: String,
    #[rust]
    previous: State,
    #[rust]
    hint: Option<Control>,
    #[rust]
    last_click: Option<(f64, DVec2)>,
}

impl LiveRegister for App {
    fn live_register(cx: &mut Cx) {
        makepad_widgets::live_design(cx);
    }
}

impl AppMain for App {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event) {
        self.ui.handle_event(cx, event, &mut Scope::empty());
        match event {
            Event::Startup => self.timer = cx.start_interval(0.033),
            Event::Actions(actions) => self.buttons(actions),
            Event::KeyDown(key) => self.player.dispatch(Command::Key(key_name(key))),
            Event::TextInput(text) => self.player.dispatch(Command::Text(text.input.clone())),
            Event::MouseDown(down) if down.button.is_primary() => self.mouse_down(cx, down),
            Event::MouseUp(up) => {
                if let Some(track) = self.drag.take() {
                    self.player.dispatch(track.action(&self.ui, cx, up.abs.x));
                }
            }
            Event::MouseMove(motion) => self.motion(cx, motion.abs),
            Event::Scroll(s) => self.player.dispatch(Command::Scroll(-s.scroll.y)),
            Event::Drag(drag) => {
                if let Ok(mut response) = drag.response.lock() {
                    *response = DragResponse::Copy;
                }
            }
            Event::Drop(drop) => {
                let paths = drop
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        DragItem::FilePath { path, .. } => Some(path.into()),
                        _ => None,
                    })
                    .collect();
                self.player.dispatch(Command::Files(paths));
            }
            _ => {}
        }
        if self.timer.is_event(event).is_some() {
            self.refresh(cx);
        }
    }
}

impl App {
    fn buttons(&mut self, actions: &Actions) {
        for (id, command) in Self::controls() {
            if self.ui.view(id).button(id!(hit)).clicked(actions)
                && command.enabled(self.player.state())
            {
                self.player.dispatch(command.into());
                break;
            }
        }
    }
    fn controls() -> [(&'static [LiveId], Control); 12] {
        [
            (id!(open), Control::Open),
            (id!(previous), Control::Previous),
            (id!(back), Control::Back),
            (id!(play), Control::Toggle),
            (id!(forward), Control::Forward),
            (id!(next), Control::Next),
            (id!(stop), Control::Stop),
            (id!(mute), Control::Mute),
            (id!(speed), Control::Speed),
            (id!(playlist), Control::Playlist),
            (id!(menu), Control::Menu),
            (id!(toggle_fullscreen), Control::Fullscreen),
        ]
    }

    fn apply_theme(&self, cx: &mut Cx) {
        let (bg, fg, accent, _) = player_core::palette(&self.theme);
        let [bg, fg, accent] = [bg, fg, accent].map(|v| Vec4::from_u32((v << 8) | 255));
        self.ui
            .view(id!(panel))
            .apply_over(cx, live! {draw_bg:{color:(bg)}});
        for id in [id!(elapsed), id!(duration)] {
            self.ui
                .label(id)
                .apply_over(cx, live! {draw_text:{color:(fg)}});
        }
        for bar in [id!(seek), id!(volume)] {
            self.ui
                .view(bar)
                .apply_over(cx, live! {draw_bg:{tint:(accent)}});
        }
    }

    fn update_buttons(&self, cx: &mut Cx, state: &State) {
        let colors = state.colors();
        let [bg, fg, accent, hover] = [
            colors.background,
            colors.text,
            colors.accent,
            colors.selected,
        ]
        .map(|v| Vec4::from_u32((v << 8) | 255));
        for (id, c) in Self::controls() {
            let tool = self.ui.view(id);
            let button = tool.button(id!(hit));
            let fill = if c == Control::Toggle && c.enabled(state) {
                accent
            } else if state.focus == Some(c) {
                hover
            } else {
                bg
            };
            let over = if c == Control::Toggle { fill } else { hover };
            button.set_enabled(cx, c.enabled(state));
            button.apply_over(
                cx,
                live! {
                    draw_bg:{color:(fill),color_focus:(fill),color_hover:(over)}
                    draw_text:{color:(fg),color_focus:(fg),color_hover:(fg)}
                },
            );
            if let Some(icon) = c.icon(state) {
                if self.previous.theme.is_empty() || c.icon(&self.previous) != Some(icon) {
                    let pixels = icon
                        .rgba(22)
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|p| u32::from_le_bytes([p[2], p[1], p[0], p[3]]))
                        .collect();
                    let texture = Texture::new_with_format(
                        cx,
                        TextureFormat::VecBGRAu8_32 {
                            width: 22,
                            height: 22,
                            data: Some(pixels),
                            updated: TextureUpdated::Full,
                        },
                    );
                    tool.image(id!(glyph)).set_texture(cx, Some(texture));
                }
            } else {
                button.set_text(cx, &state.rate);
            }
        }
    }

    fn mouse_down(&mut self, cx: &Cx, down: &MouseDownEvent) {
        let picture = self.ui.image(id!(picture)).area().rect(cx);
        if picture.contains(down.abs) {
            if self.last_click.take().is_some_and(|(time, point)| {
                down.time - time < 0.35 && (point - down.abs).length() < 6.
            }) {
                self.player.dispatch(Command::Fullscreen);
            } else {
                self.last_click = Some((down.time, down.abs));
                let local = down.abs - picture.pos;
                self.player.dispatch(Command::Pointer(
                    local.x / picture.size.x,
                    local.y / picture.size.y,
                ));
            }
        } else if self.player.state().controls {
            self.drag = [Track::Seek, Track::Volume]
                .into_iter()
                .find(|track| track.area(&self.ui, cx).contains(down.abs));
        }
    }

    fn motion(&mut self, cx: &Cx, point: DVec2) {
        self.player.dispatch(Command::Motion);
        if let Some(track) = self.drag {
            self.player.dispatch(track.action(&self.ui, cx, point.x));
        }
        let preview =
            self.player.state().controls && Track::Seek.area(&self.ui, cx).contains(point);
        if preview {
            self.player
                .dispatch(Command::Hover(Track::Seek.position(&self.ui, cx, point.x)));
        } else if self.preview {
            self.player.dispatch(Command::Leave);
        }
        self.preview = preview;
        let hint = Self::controls()
            .into_iter()
            .find(|(id, _)| self.ui.view(id).area().rect(cx).contains(point))
            .map(|(_, c)| c);
        if self.hint != hint && self.player.state().controls {
            self.hint = hint;
            if let Some(c) = hint {
                self.player.dispatch(Command::Hint(c));
            }
        }
    }

    fn refresh(&mut self, cx: &mut Cx) {
        let size = self.ui.image(id!(picture)).area().rect(cx).size;
        if size.x > 0. && size.y > 0. {
            self.player.resize(size.x as u32, size.y as u32);
        }
        self.player.tick();
        match self.player.take_window_request() {
            Some(player_core::WindowRequest::Raise) => {
                #[cfg(target_os = "linux")]
                {
                    use makepad_widgets::makepad_platform::os::linux::x11::xlib_app::get_xlib_app_global;
                    if let Some(&id) = get_xlib_app_global().window_map.keys().next() {
                        let _ = player_x11::activate(id as u32);
                    }
                }
            }
            Some(player_core::WindowRequest::Quit) => {
                cx.quit();
                return;
            }
            None => {}
        }
        if let Some(frame) = self.player.frame() {
            self.upload(cx, frame);
        }
        let state = self.player.state();
        if self.top != state.on_top || self.fullscreen != state.fullscreen {
            self.top = state.on_top;
            self.fullscreen = state.fullscreen;
            self.window_mode(cx);
        }
        let state = self.player.state();
        if self.theme != state.theme {
            self.theme.clone_from(&state.theme);
            self.apply_theme(cx);
        }
        let panel = self.ui.view(id!(panel));
        if panel.visible() != state.controls {
            panel.set_visible(cx, state.controls);
            self.ui.redraw(cx);
        }
        if !state.controls {
            return;
        }
        if self.previous.compact != state.compact {
            self.ui.view(id!(volume)).set_visible(cx, !state.compact);
            self.ui.redraw(cx);
        }
        let (start, end) = state.times();
        self.ui.label(id!(elapsed)).set_text(cx, start);
        self.ui.label(id!(duration)).set_text(cx, end);
        if state.toolbar_changed(&self.previous) {
            self.update_buttons(cx, state);
        }
        self.previous.clone_from(state);
        let progress = state.progress;
        let volume = state.volume as f64 / 150.;
        self.ui
            .view(id!(seek))
            .apply_over(cx, live! {draw_bg:{value:(progress)}});
        self.ui
            .view(id!(volume))
            .apply_over(cx, live! {draw_bg:{value:(volume)}});
        panel.redraw(cx);
    }

    fn upload(&mut self, cx: &mut Cx, frame: Frame) {
        let width = frame.width as usize;
        let height = frame.height as usize;
        let picture = self.ui.image(id!(picture));
        if picture.size_in_pixels(cx) != Some((width, height)) || self.texture.is_none() {
            self.texture = Some(Texture::new_with_format(
                cx,
                TextureFormat::VecBGRAu8_32 {
                    width,
                    height,
                    data: Some(Vec::with_capacity(width * height)),
                    updated: TextureUpdated::Full,
                },
            ));
            picture.set_texture(cx, self.texture.clone());
        }
        if let Some(texture) = &self.texture {
            let mut pixels = texture.take_vec_u32(cx);
            pixels.clear();
            pixels.extend(
                frame
                    .rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| u32::from_le_bytes([p[2], p[1], p[0], p[3]])),
            );
            texture.put_back_vec_u32(cx, pixels, None);
            picture.redraw(cx);
        }
    }

    // Makepad 1.0 的 Linux 后端未处理 FullscreenWindow 和 SetTopmost。
    #[cfg(target_os = "linux")]
    fn window_mode(&self, _cx: &mut Cx) {
        use makepad_widgets::makepad_platform::os::linux::x11::xlib_app::get_xlib_app_global;
        let Some(xid) = get_xlib_app_global().window_map.keys().next().copied() else {
            return;
        };
        if let Err(error) = player_x11::set_fullscreen_xid(xid as u32, self.fullscreen)
            .and_then(|()| player_x11::set_above_xid(xid as u32, self.top))
        {
            eprintln!("窗口状态更新失败 {error}");
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn window_mode(&self, cx: &mut Cx) {
        let id = CxWindowPool::id_zero();
        cx.push_unique_platform_op(CxOsOp::SetTopmost(id, self.top));
        cx.push_unique_platform_op(if self.fullscreen {
            CxOsOp::FullscreenWindow(id)
        } else {
            CxOsOp::NormalizeWindow(id)
        });
    }
}

fn key_name(key: &KeyEvent) -> String {
    let mut name = match key.key_code {
        KeyCode::LBracket => "[".into(),
        KeyCode::RBracket => "]".into(),
        KeyCode::Tab if key.modifiers.shift => "Shift+Tab".into(),
        KeyCode::ReturnKey => "Enter".into(),
        KeyCode::Comma => ",".into(),
        KeyCode::Period => ".".into(),
        KeyCode::Slash if key.modifiers.shift => "?".into(),
        code => format!("{code:?}")
            .trim_start_matches("Arrow")
            .trim_start_matches("Key")
            .to_string(),
    };
    if key.modifiers.control || key.modifiers.logo {
        if key.modifiers.shift {
            name.insert_str(0, "Shift+");
        }
        name.insert_str(0, "Ctrl+");
    }
    name
}
fn main() {
    app_main()
}
