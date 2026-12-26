use makepad_widgets::*;
use player_core::{Action as Command, Frame, Player};

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::shaders::*;

    Control = <Button> {
        width: Fit, height: 34
        margin: 0, padding: {left: 11, right: 11}
        draw_text: {text_style: {font_size: 11}, color: #edf1f4}
    }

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
                        width: Fill, height: 86, flow: Down, spacing: 8
                        padding: {left: 18, right: 18, top: 9}
                        draw_bg: {color: #1c1f23}
                        seek = <Track> {}
                        transport = <View> {
                            width: Fill, height: 36, flow: Right, spacing: 5
                            align: {x:0.5, y: 0.5}
                            <View> {
                                width: Fit, height: 36, flow: Right, spacing: 5, align:{y:0.5}
                                open = <Control> {text:"打开"}
                                previous = <Control> {text:"上一项"}
                                back = <Control> {text:"-15"}
                                play = <Control> {text:"播放", draw_text: {color: #3af598}}
                                forward = <Control> {text:"+15"}
                                next = <Control> {text:"下一项"}
                                stop = <Control> {text:"停止"}
                            }
                            time_box = <View> {
                                width: Fill, height: Fill, align: {x:0.5, y:0.5}
                                clock = <Label> {text:"", draw_text: {text_style:{font_size:10}, color:#d9e0ea}}
                            }
                            <View> {
                                width: Fit, height: 36, flow: Right, spacing: 5, align:{y:0.5}
                                mute = <Control> {text:"100%"}
                                volume = <Track> {width: 88}
                                speed = <Control> {text:"1x"}
                                playlist = <Control> {text:"列表"}
                                menu = <Control> {text:"更多"}
                                toggle_fullscreen = <Control> {text:"全屏"}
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
    compact: bool,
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
            if self.ui.button(id).clicked(actions) {
                self.player.dispatch(command);
                break;
            }
        }
    }
    fn controls() -> [(&'static [LiveId], Command); 12] {
        [
            (id!(open), Command::Open),
            (id!(previous), Command::Previous),
            (id!(back), Command::Back),
            (id!(play), Command::Toggle),
            (id!(forward), Command::Forward),
            (id!(next), Command::Next),
            (id!(stop), Command::Stop),
            (id!(mute), Command::Mute),
            (id!(speed), Command::Speed),
            (id!(playlist), Command::Playlist),
            (id!(menu), Command::Menu),
            (id!(toggle_fullscreen), Command::Fullscreen),
        ]
    }

    fn apply_theme(&self, cx: &mut Cx) {
        let (bg, fg, accent, hover) = player_core::palette(&self.theme);
        let [bg, fg, accent, hover] =
            [bg, fg, accent, hover].map(|v| Vec4::from_u32((v << 8) | 255));
        self.ui
            .view(id!(panel))
            .apply_over(cx, live! {draw_bg:{color:(bg)}});
        self.ui
            .label(id!(clock))
            .apply_over(cx, live! {draw_text:{color:(fg)}});
        for bar in [id!(seek), id!(volume)] {
            self.ui
                .view(bar)
                .apply_over(cx, live! {draw_bg:{tint:(accent)}});
        }
        for (id, command) in Self::controls() {
            let (fill, text) = if matches!(command, Command::Toggle) {
                (accent, bg)
            } else {
                (hover, fg)
            };
            self.ui.button(id).apply_over(
                cx,
                live! {
                    draw_bg:{color:(fill),color_focus:(fill),color_hover:(accent)}
                    draw_text:{color:(text),color_focus:(text),color_hover:(bg)}
                },
            );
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
    }

    fn layout(&mut self, cx: &mut Cx, compact: bool) {
        if self.compact == compact {
            return;
        }
        self.compact = compact;
        let transport = self.ui.view(id!(transport));
        let clock = self.ui.view(id!(time_box));
        let panel = self.ui.view(id!(panel));
        if compact {
            transport.apply_over(cx, live! {flow:Down, height:100.0});
            clock.apply_over(cx, live! {height:18.0});
            panel.apply_over(cx, live! {height:148.0});
        } else {
            transport.apply_over(cx, live! {flow:Right, height:36.0});
            clock.apply_over(cx, live! {height:Fill});
            panel.apply_over(cx, live! {height:86.0});
        }
        self.ui.redraw(cx);
    }

    fn refresh(&mut self, cx: &mut Cx) {
        let size = self.ui.image(id!(picture)).area().rect(cx).size;
        if size.x > 0. && size.y > 0. {
            self.layout(cx, size.x < 980.);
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
        self.ui.label(id!(clock)).set_text(cx, &state.time);
        self.ui.button(id!(play)).set_text(
            cx,
            if state.playing && !state.paused {
                "暂停"
            } else {
                "播放"
            },
        );
        self.ui.button(id!(toggle_fullscreen)).set_text(
            cx,
            if state.fullscreen {
                "退出全屏"
            } else {
                "全屏"
            },
        );
        self.ui
            .button(id!(mute))
            .set_text(cx, &format!("{}%", state.volume));
        self.ui.button(id!(speed)).set_text(cx, &state.rate);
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
