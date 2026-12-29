#[path = "../../desktop/caption.rs"]
mod caption;
#[cfg(target_os = "linux")]
mod close;
#[cfg(target_os = "linux")]
mod idle;
#[path = "../../desktop/pointer.rs"]
mod pointer;
#[path = "../../desktop/track.rs"]
mod track;
use caption::Appearance;
#[cfg(target_os = "linux")]
use idle::IdleWait;
use makepad_widgets::*;
use player_accessibility::{Bridge, Command as Accessible};
use player_core::{
    Action as Command, Control, Frame, Player, State,
    ui::{SurfaceEvent, layout, title},
};
use player_core::{TitleBar, ui::title::WindowFrame};
#[cfg(target_os = "linux")]
use player_x11::xdnd;
use pointer::Pointer;
use track::SeekTrack;

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::shaders::*;

    Control = <Button> {
        width: Fill, height: Fill, text:""
        margin: 0, padding: 0
        draw_bg: {border_size: 0., border_radius: 6.}
        draw_text: {text_style: {font_size: 11}, color: #edf1f4}
    }

    Tool = <View> {
        width: 38, height: 38, flow: Overlay, align: {x:0.5, y:0.5}
        hit = <Control> {}
        glyph = <Image> {width:20, height:20, fit:Stretch}
    }
    Clock = <Label> {width:72, padding:0, text:"", draw_text:{text_style:{font_size:10}, color:#eee}}
    Track = <View> {
        show_bg: true, width: Fill, height: 32
        draw_bg: {
            instance value: 0.0
            instance radius: 5.0
            instance handle: #fff
            instance tint: #07c160
            instance track: #777f85
            fn pixel(self) -> vec4 {
                let p = self.pos * self.rect_size
                let h = self.rect_size.y * 0.5
                let sdf = Sdf2d::viewport(p)
                let w = self.rect_size.x - 14.
                sdf.box(7., h - 2., w, 4., 2.)
                sdf.fill(self.track)
                sdf.box(7., h - 2., w * self.value, 4., 2.)
                sdf.fill(self.tint)
                sdf.circle(7. + w * self.value, h, self.radius)
                sdf.fill(self.handle)
                return sdf.result
            }
        }
    }

    App = {{App}} {
        ui: <Root> {
            main = <Window> {
                window: {title: "VideoPlayer · 视频播放器", inner_size: vec2(1000,650)}
                body = <View> {
                    width: Fill, height: Fill, flow: Down
                    title_area = <View> {
                        width: Fill, height: 0, visible: false
                        title_image = <Image> {width:Fill,height:Fill,fit:Stretch}
                    }
                    surface = <SolidView> {
                        width: Fill, height: Fill, flow: Overlay, align:{y:1.0}
                        picture = <Image> {width: Fill, height: Fill, fit: Stretch, margin:{bottom:96}}
                        panel = <SolidView> {
                            width: Fill, height: 96, flow: Down, spacing: 9, padding: 0
                            draw_bg: {
                                instance bottom_color: #191c21
                                instance edge_color: #2a3038
                                fn pixel(self) -> vec4 {
                                    if self.pos.y * self.rect_size.y < 1.0 { return self.edge_color }
                                    return mix(self.color, self.bottom_color, self.pos.y)
                                }
                            }
                            seek_row = <View> {
                                width:Fill, height:28, flow:Right, align:{y:0.5}
                                padding: {left: 16, right: 16}
                                elapsed = <Clock> {align:{x:0.25}}
                                seek = <Image> {width: Fill, height: 22, fit: Stretch}
                                duration = <Clock> {align:{x:0.75}}
                            }
                            <View> {
                                width: Fill, height: 48, flow: Right
                                padding: {left: 10, right: 10}
                                <View> {
                                    width: Fill, height: 48, flow: Right, spacing: 4, align:{y:0.5}
                                    mute = <Tool> {width:34,height:36}
                                    volume = <Track> {width:108}
                                    percent = <Clock> {width:42,align:{x:0.5}}
                                }
                                <View> {
                                    width: Fit, height: 48, flow: Right, align:{y:0.5},padding:{left:10}
                                    stop = <Tool> {}
                                    previous = <Tool> {}
                                    back = <Tool> {}
                                    play = <Tool> {width:48,height:48}
                                    forward = <Tool> {}
                                    next = <Tool> {}
                                    speed = <Tool> {width:58, align:{x:1.0,y:0.5}, hit={padding:{right:12}}, glyph={margin:{right:6}}}
                                }
                                <View> {
                                    width: Fill, height: 48, flow: Right, spacing: 6, align:{x:1.0,y:0.5}
                                    open = <Tool> {}
                                    playlist = <Tool> {}
                                }
                            }
                        }
                        title_tip = <View> {
                            visible: false, width: Fill, height: Fill
                            align:{x:1.0,y:0.0}, padding:{top:4,right:8}
                            <SolidView> {
                                width: 60, height: 26, align:{x:0.5,y:0.5}
                                draw_bg: {color: #2a2a2a}
                                tip_text = <Label> {draw_text:{text_style:{font_size:10}, color:#fff}}
                            }
                        }
                    }
                }
            }
        }
    }
}

app_main!(App);

#[derive(Live, LiveHook)]
struct App {
    #[live]
    ui: WidgetRef,
    #[rust(Player::new("makepad"))]
    player: Player,
    #[rust]
    access: Bridge,
    #[cfg(target_os = "linux")]
    #[rust]
    window_events: Option<player_x11::WindowEvents>,
    #[cfg(target_os = "linux")]
    #[rust]
    drop_target: Option<xdnd::Target>,
    #[rust]
    timer: Timer,
    #[cfg(target_os = "linux")]
    #[rust]
    idle: IdleWait,
    #[rust]
    texture: Option<Texture>,
    #[rust]
    seek_texture: Option<Texture>,
    #[rust]
    adjusting_volume: bool,
    #[rust]
    bar_width: u32,
    #[rust]
    cursor_visible: bool,
    #[rust]
    pointer: Pointer,
    #[rust]
    track: SeekTrack,
    #[rust]
    title: String,
    #[rust]
    custom_title: bool,
    #[rust]
    title_bar: TitleBar,
    #[rust]
    frame: WindowFrame,
    #[rust]
    title_texture: Option<Texture>,
    #[rust]
    caption: Appearance,
    #[rust(1.0)]
    scale: f64,
    #[rust]
    fullscreen: bool,
    #[rust]
    top: bool,
    #[rust]
    theme: String,
    #[rust]
    previous: State,
}

impl LiveRegister for App {
    fn live_register(cx: &mut Cx) {
        makepad_widgets::live_design(cx);
    }
}

impl AppMain for App {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event) {
        #[cfg(target_os = "linux")]
        if matches!(
            event,
            Event::Timer(_) | Event::MouseDown(_) | Event::MouseUp(_)
        ) {
            self.sync_window_events();
        }
        self.ui.handle_event(cx, event, &mut Scope::empty());
        match event {
            Event::Startup => {
                #[cfg(target_os = "linux")]
                self.idle.install();
                self.timer = cx.start_timeout(0.001);
            }
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            Event::WindowCloseRequested(request) if self.player.handle_close_request() => {
                request.accept_close.set(false);
            }
            Event::Actions(actions) => self.buttons(actions),
            Event::KeyDown(key) => self.player.dispatch(Command::Key(key_name(key))),
            // X11 用 XK_question 表示问号，Makepad 1.0 只在文本事件中给出该字符。
            #[cfg(target_os = "linux")]
            Event::TextInput(text)
                if !text.was_paste && text.input == "?" && !self.player.text_input() =>
            {
                self.player.dispatch(Command::Key(text.input.clone()))
            }
            Event::TextInput(text) => self.player.dispatch(Command::Text(text.input.clone())),
            #[cfg(target_os = "linux")]
            Event::WindowDragQuery(event) if self.custom_title && !self.fullscreen => {
                // Makepad 1.0 的 X11 后端在更新指针位置之前询问上个位置是否可拖动。
                if let Some(id) = main_xid()
                    && let Ok((x, y)) = player_x11::query_pointer_xid(id)
                {
                    let width = self.ui.view(id!(title_area)).area().rect(cx).size.x;
                    let layout = title::Layout::for_theme(&self.theme);
                    if f64::from(y) / self.scale < f64::from(layout.height)
                        && layout.button_at(f64::from(x) / self.scale, width).is_none()
                    {
                        event.response.set(WindowDragQueryResponse::Caption);
                    }
                }
            }
            Event::WindowGeomChange(event) => {
                self.scale = event.new_geom.dpi_factor;
                self.caption.window.maximized = event.new_geom.is_fullscreen;
            }
            Event::MouseDown(down) => self.mouse_down(cx, down),
            Event::MouseUp(up) if up.button.is_primary() => {
                if let Some(key) = self.caption.window.pressed.take() {
                    if self.title_button(cx, up.abs) == Some(key) {
                        self.title_action(cx, key);
                    }
                    return;
                }
                let (view, p) = self.local(cx, up.abs);
                self.pointer
                    .release(view, p.x, p.y, |a| self.player.dispatch(a));
                self.volume(cx, up.abs.x);
                self.adjusting_volume = false;
            }
            Event::MouseMove(motion) => {
                let (view, p) = self.local(cx, motion.abs);
                if self.custom_title && !self.fullscreen {
                    self.caption.motion(view, motion.abs.x, motion.abs.y);
                    if p.y < 0. && !self.pointer.dragging() {
                        self.pointer.leave(|a| self.player.dispatch(a));
                        return;
                    }
                }
                self.pointer
                    .motion(view, p.x, p.y, |a| self.player.dispatch(a));
                let meter = self.ui.view(id!(volume));
                let radius = if meter.area().rect(cx).contains(motion.abs) {
                    6.5
                } else {
                    5.
                };
                meter.apply_over(cx, live! {draw_bg:{radius:(radius)}});
                self.volume(cx, motion.abs.x);
            }
            Event::MouseLeave(_) => {
                self.caption.window.hover = None;
                self.pointer.leave(|a| self.player.dispatch(a));
            }
            Event::AppGotFocus => self.platform_focus(true),
            Event::AppLostFocus => self.platform_focus(false),
            Event::Scroll(s)
                if !self.custom_title
                    || self.fullscreen
                    || s.abs.y >= f64::from(title::Layout::for_theme(&self.theme).height) =>
            {
                let state = self.player.state();
                if state.controls
                    && !state.compact
                    && self.ui.view(id!(volume)).area().rect(cx).contains(s.abs)
                {
                    self.player.dispatch(Command::VolumeStep(-s.scroll.y));
                } else {
                    self.player.dispatch(Command::Scroll(-s.scroll.y));
                }
            }
            #[cfg(not(target_os = "linux"))]
            Event::Drag(drag) => {
                if let Ok(mut response) = drag.response.lock() {
                    *response = DragResponse::Copy;
                }
            }
            #[cfg(not(target_os = "linux"))]
            Event::Drop(drop) => {
                let paths = drop
                    .items
                    .iter()
                    .filter_map(|item| match item {
                        DragItem::FilePath { path, .. } => Some(path.into()),
                        _ => None,
                    })
                    .collect();
                self.player.dispatch(Command::DropFiles(paths));
            }
            _ => {}
        }
        if self.timer.is_event(event).is_some() {
            #[cfg(target_os = "linux")]
            let start = std::time::Instant::now();
            self.refresh(cx);
            let interval = self.player.refresh_interval();
            #[cfg(target_os = "linux")]
            self.idle.refresh_at(start + interval);
            self.timer = cx.start_timeout(interval.as_secs_f64());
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
    fn controls() -> [(&'static [LiveId], Control); 10] {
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
        ]
    }

    fn apply_theme(&self, cx: &mut Cx) {
        let layout = title::Layout::for_theme(&self.theme);
        let height = f64::from(layout.height);
        let align = if layout.left { 0.0 } else { 1.0 };
        self.ui
            .view(id!(title_area))
            .apply_over(cx, live! {height:(height)});
        self.ui
            .view(id!(title_tip))
            .apply_over(cx, live! {align:{x:(align)}, padding:{left:8}});
        let colors = self.player.state().colors();
        let style = self.player.state().controls_style();
        let [top, bottom, edge, fg, track] = [
            style.top,
            style.bottom,
            style.edge,
            colors.text,
            colors.slider_groove,
        ]
        .map(|v| Vec4::from_u32((v << 8) | 255));
        self.ui.view(id!(panel)).apply_over(
            cx,
            live! {draw_bg:{color:(top), bottom_color:(bottom), edge_color:(edge)}},
        );
        for id in [id!(elapsed), id!(duration)] {
            self.ui
                .label(id)
                .apply_over(cx, live! {draw_text:{color:(fg)}});
        }
        self.ui
            .view(id!(volume))
            .apply_over(cx, live! {draw_bg:{track:(track)}});
    }

    fn update_buttons(&self, cx: &mut Cx, state: &State) {
        let colors = state.colors();
        let bg = Vec4::default();
        let [fg, accent, hover, over] = [
            colors.text,
            colors.accent,
            colors.selected,
            state.controls_style().hover,
        ]
        .map(|v| Vec4::from_u32((v << 8) | 255));
        for (id, c) in Self::controls() {
            let tool = self.ui.view(id);
            let button = tool.button(id!(hit));
            let fill = if state.focus == Some(c) || (c == Control::Playlist && state.playlist_open)
            {
                hover
            } else {
                bg
            };
            let border = if state.focus == Some(c) { 1. } else { 0. };
            let ring = accent;
            button.set_enabled(cx, c.enabled(state));
            button.apply_over(
                cx,
                live! {
                    draw_bg:{
                        color:(fill),color_focus:(fill),color_hover:(over),color_disabled:(bg)
                        border_size:(border),border_color_1:(ring),border_color_2:(ring)
                    }
                    draw_text:{color:(fg),color_focus:(fg),color_hover:(fg)}
                },
            );
            let icon = c.glyph(state);
            if self.previous.theme.is_empty() || c.glyph(&self.previous) != icon {
                let size = c.icon_size();
                let pixels = icon
                    .rgba(size)
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| u32::from_le_bytes([p[2], p[1], p[0], p[3]]))
                    .collect();
                let texture = Texture::new_with_format(
                    cx,
                    TextureFormat::VecBGRAu8_32 {
                        width: size as usize,
                        height: size as usize,
                        data: Some(pixels),
                        updated: TextureUpdated::Full,
                    },
                );
                let glyph = tool.image(id!(glyph));
                let logical = f64::from(size);
                glyph.apply_over(cx, live! {width:(logical), height:(logical)});
                glyph.set_texture(cx, Some(texture));
            }
            if c == Control::Speed {
                button.set_text(cx, &state.rate);
            }
        }
    }

    fn local(&self, cx: &Cx, point: DVec2) -> (pointer::Viewport, DVec2) {
        let body = self.ui.view(id!(surface)).area().rect(cx);
        let state = self.player.state();
        let view = pointer::Viewport::new(body.size.x, body.size.y, state, self.frame);
        (view, point - body.pos)
    }

    fn volume(&mut self, cx: &Cx, x: f64) {
        if self.adjusting_volume {
            let rect = self.ui.view(id!(volume)).area().rect(cx);
            let value = layout::volume_at(x - rect.pos.x, rect.size.x);
            self.player.dispatch(Command::Volume(value));
        }
    }

    fn title_button(&self, cx: &Cx, pos: DVec2) -> Option<title::Button> {
        let area = self.ui.view(id!(title_area)).area().rect(cx);
        if self.custom_title && !self.fullscreen && area.contains(pos) {
            title::Layout::for_theme(&self.theme).button_at(pos.x - area.pos.x, area.size.x)
        } else {
            None
        }
    }

    fn close_main_window(cx: &mut Cx) {
        // Makepad 1.0 的 X11 事件循环在 Quit 关闭显示连接后还会绘制一次。
        // CloseWindow 会先移除对应的 OpenGL 窗口。
        #[cfg(target_os = "linux")]
        cx.push_unique_platform_op(CxOsOp::CloseWindow(CxWindowPool::id_zero()));
        #[cfg(not(target_os = "linux"))]
        cx.quit();
    }

    fn title_action(&mut self, cx: &mut Cx, button: title::Button) {
        let id = CxWindowPool::id_zero();
        match button {
            title::Button::Minimize => cx.push_unique_platform_op(CxOsOp::MinimizeWindow(id)),
            title::Button::Maximize if self.caption.window.maximized => {
                cx.push_unique_platform_op(CxOsOp::RestoreWindow(id))
            }
            title::Button::Maximize => cx.push_unique_platform_op(CxOsOp::MaximizeWindow(id)),
            title::Button::Close if !self.player.handle_close_request() => {
                Self::close_main_window(cx)
            }
            title::Button::Close => {}
        }
    }

    fn mouse_down(&mut self, cx: &Cx, down: &MouseDownEvent) {
        if self.custom_title
            && !self.fullscreen
            && down.abs.y < f64::from(title::Layout::for_theme(&self.theme).height)
        {
            if down.button.is_primary() {
                self.caption.window.pressed = self.title_button(cx, down.abs);
            }
            return;
        }
        let press = if down.button.is_secondary() {
            SurfaceEvent::Context
        } else if !down.button.is_primary() {
            return;
        } else if down.modifiers.control || down.modifiers.logo {
            SurfaceEvent::Toggle
        } else if down.modifiers.shift {
            SurfaceEvent::Range
        } else {
            SurfaceEvent::Down
        };
        let (view, p) = self.local(cx, down.abs);
        self.pointer
            .press(view, p.x, p.y, press, |a| self.player.dispatch(a));
        self.adjusting_volume = down.button.is_primary()
            && view.controls
            && !self.player.state().compact
            && self.ui.view(id!(volume)).area().rect(cx).contains(down.abs);
        self.volume(cx, down.abs.x);
    }

    #[cfg(target_os = "linux")]
    fn sync_window_events(&mut self) {
        if close::take_request() {
            self.player.handle_close_request();
        }
        if let Some(target) = &mut self.drop_target {
            match target.poll(player_core::accepts_drop) {
                Ok(Some(paths)) => self.player.dispatch(Command::DropFiles(paths)),
                Ok(None) => {}
                Err(error) => eprintln!("读取拖放文件失败 {error}"),
            }
        }
        while let Some(events) = &mut self.window_events {
            match events.poll() {
                Ok(Some(player_x11::WindowEvent::Focus(active))) => self.set_focus(active),
                Ok(Some(player_x11::WindowEvent::MediaKey(key))) => {
                    self.player.dispatch(Command::Key(key.into()))
                }
                Ok(None) => break,
                Err(error) => {
                    self.window_events = None;
                    eprintln!("读取窗口事件失败 {error}");
                }
            }
        }
    }

    fn platform_focus(&mut self, active: bool) {
        #[cfg(target_os = "linux")]
        if self.window_events.is_some() {
            return;
        }
        self.set_focus(active);
    }

    fn set_focus(&mut self, active: bool) {
        if self.caption.window.active == active {
            return;
        }
        self.caption.window.active = active;
        self.access.focus(active);
        if !active {
            self.caption.cancel();
            self.adjusting_volume = false;
            self.pointer.cancel(|a| self.player.dispatch(a));
        }
    }

    fn update_title(&mut self, cx: &mut Cx) {
        let title = self.player.state().window_title();
        if self.title == title {
            return;
        }
        #[cfg(target_os = "linux")]
        {
            let Some(id) = main_xid() else {
                return;
            };
            if self.title.is_empty() {
                self.player.attach_x11_window_with_minimum(id);
                match xdnd::Target::new(id) {
                    Ok(target) => self.drop_target = Some(target),
                    Err(error) => eprintln!("初始化拖放失败 {error}"),
                }
                match player_x11::WindowEvents::watch_xid(id) {
                    Ok(events) => self.window_events = Some(events),
                    Err(error) => eprintln!("监听窗口事件失败 {error}"),
                }
                match player_x11::set_decorated_xid(id, false) {
                    Ok(()) => self.custom_title = true,
                    Err(e) => eprintln!("切换自绘标题栏失败 {e}"),
                }
            }
            if let Err(error) = player_x11::set_title_xid(id, &title) {
                eprintln!("窗口标题更新失败 {error}");
            }
        }
        self.ui
            .label(id!(caption_bar.caption_label.label))
            .set_text(cx, &title);
        self.title = title;
    }

    fn refresh(&mut self, cx: &mut Cx) {
        let size = self.ui.image(id!(picture)).area().rect(cx).size;
        if size.x > 0. && size.y > 0. {
            let width = self.ui.view(id!(surface)).area().rect(cx).size.x;
            self.player
                .resize_in_window(size.x as u32, size.y as u32, width as u32);
        }
        let title =
            (self.custom_title && !self.fullscreen).then_some(self.caption.window.maximized);
        match self.access.update(self.player.state(), title) {
            Some(Accessible::Player(action)) => self.player.dispatch(action),
            Some(Accessible::Window(button)) => self.title_action(cx, button),
            None => {}
        }
        self.player.tick();
        match self.player.take_window_request() {
            Some(player_core::WindowRequest::Raise) =>
            {
                #[cfg(target_os = "linux")]
                if let Some(id) = main_xid() {
                    let _ = player_x11::activate(id);
                }
            }
            Some(player_core::WindowRequest::Quit) => {
                Self::close_main_window(cx);
                return;
            }
            None => {}
        }
        if let Some(frame) = self.player.frame() {
            upload(cx, self.ui.image(id!(picture)), &mut self.texture, frame);
        }
        self.update_title(cx);
        let bar = self.ui.view(id!(title_area));
        let state = self.player.state();
        let visible = self.custom_title && !state.fullscreen;
        let frame = self.caption.window.frame(&state.theme, !visible);
        if self.frame != frame {
            self.frame = frame;
            let edge = f64::from(frame.width);
            let color = Vec4::from_u32((frame.color << 8) | 255);
            self.ui.view(id!(surface)).apply_over(
                cx,
                live! {
                    draw_bg: {color:(color)}, padding:{left:(edge),right:(edge),bottom:(edge)}
                },
            );
            self.ui.redraw(cx);
        }
        if bar.visible() != visible {
            self.caption.cancel();
            bar.set_visible(cx, visible);
            self.ui.redraw(cx);
        }
        let hint = self.ui.view(id!(title_tip));
        let text = self.caption.tooltip();
        let show_hint = !text.is_empty();
        if hint.visible() != show_hint {
            hint.set_visible(cx, show_hint);
            self.ui.redraw(cx);
        }
        if show_hint {
            hint.label(id!(tip_text)).set_text(cx, text);
        }
        if visible
            && let Some(frame) = self.title_bar.update(
                state,
                bar.area().rect(cx).size.x as u32,
                self.caption.window,
            )
        {
            upload(
                cx,
                self.ui.image(id!(title_image)),
                &mut self.title_texture,
                frame,
            );
        }
        if self.fullscreen != self.player.state().fullscreen {
            // Makepad 的 X11 后端在鼠标移出旧窗口时不一定发送 MouseLeave。
            self.pointer.cancel(|a| self.player.dispatch(a));
            self.adjusting_volume = false;
            let bottom = if self.player.state().fullscreen {
                0.
            } else {
                layout::BAR_HEIGHT as f64
            };
            self.ui
                .image(id!(picture))
                .apply_over(cx, live! {margin:{bottom:(bottom)}});
            self.ui.redraw(cx);
        }
        let state = self.player.state();
        #[cfg(target_os = "linux")]
        close::intercept(state.intercepts_close());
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
        let controls = self.ui.view(id!(surface)).area().rect(cx).size;
        let view = pointer::Viewport::new(controls.x, controls.y, state, self.frame);
        if self.cursor_visible != view.cursor_visible {
            self.cursor_visible = view.cursor_visible;
            // Makepad 1.0 的 X11 后端直接忽略 MouseCursor::Hidden。
            #[cfg(target_os = "linux")]
            if let Some(id) = main_xid()
                && let Err(error) = player_x11::set_cursor_visible_xid(id, view.cursor_visible)
            {
                eprintln!("鼠标指针显隐失败 {error}");
            }
        }
        if panel.visible() != state.controls {
            panel.set_visible(cx, state.controls);
            self.ui.redraw(cx);
        }
        if !state.controls {
            return;
        }
        if self.previous.compact != state.compact {
            self.ui.view(id!(volume)).set_visible(cx, !state.compact);
            self.ui.label(id!(percent)).set_visible(cx, !state.compact);
            self.ui.redraw(cx);
        }
        let width = view.inner_width() as u32;
        if width != self.bar_width {
            self.bar_width = width;
            let meter_width = f64::from(layout::volume_width(width));
            self.ui
                .view(id!(volume))
                .apply_over(cx, live! {width:(meter_width)});
            let items = [
                id!(stop),
                id!(previous),
                id!(back),
                id!(play),
                id!(forward),
                id!(next),
                id!(speed),
            ];
            for (id, gap) in items.into_iter().zip(layout::transport_gaps(width)) {
                let left = f64::from(gap);
                self.ui
                    .view(id)
                    .apply_over(cx, live! {margin:{left:(left)}});
            }
        }
        let seek = self.ui.image(id!(seek));
        let width = seek.area().rect(cx).size.x as u32;
        if width > 0
            && let Some(frame) = self.track.update(width, state)
        {
            upload(cx, seek, &mut self.seek_texture, frame);
        }
        if state.times() != self.previous.times() {
            let (start, end) = state.times();
            self.ui.label(id!(elapsed)).set_text(cx, start);
            self.ui.label(id!(duration)).set_text(cx, end);
        }
        if state.toolbar_changed(&self.previous)
            || state.playlist_open != self.previous.playlist_open
        {
            self.update_buttons(cx, state);
            self.update_volume(cx, state);
            panel.redraw(cx);
        }
        self.previous.clone_from(state);
    }

    fn update_volume(&self, cx: &mut Cx, state: &State) {
        let volume = state.slider_volume() as f64 / 100.;
        let tint = Vec4::from_u32((state.volume_fill() << 8) | 255);
        let handle = Vec4::from_u32((state.volume_handle() << 8) | 255);
        let ink = Vec4::from_u32((state.volume_text_color() << 8) | 255);
        let percent = self.ui.label(id!(percent));
        percent.set_text(cx, &format!("{}%", state.volume));
        percent.apply_over(cx, live! { draw_text:{color:(ink)} });
        self.ui.view(id!(volume)).apply_over(
            cx,
            live! {draw_bg:{value:(volume),tint:(tint),handle:(handle)}},
        );
    }

    // Makepad 1.0 的 Linux 后端未处理 FullscreenWindow 和 SetTopmost。
    #[cfg(target_os = "linux")]
    fn window_mode(&self, _cx: &mut Cx) {
        let Some(xid) = main_xid() else {
            return;
        };
        if let Err(error) = player_x11::set_fullscreen_xid(xid, self.fullscreen)
            .and_then(|()| player_x11::set_above_xid(xid, self.top))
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

#[cfg(target_os = "linux")]
fn main_xid() -> Option<u32> {
    use makepad_widgets::makepad_platform::os::linux::x11::xlib_app::get_xlib_app_global;
    let mut ids = get_xlib_app_global().window_map.keys();
    let id = u32::try_from(*ids.next()?).ok()?;
    ids.next().is_none().then_some(id)
}

fn upload(cx: &mut Cx, picture: ImageRef, texture: &mut Option<Texture>, frame: Frame) {
    let width = frame.width as usize;
    let height = frame.height as usize;
    if picture.size_in_pixels(cx) != Some((width, height)) || texture.is_none() {
        *texture = Some(Texture::new_with_format(
            cx,
            TextureFormat::VecBGRAu8_32 {
                width,
                height,
                data: Some(Vec::with_capacity(width * height)),
                updated: TextureUpdated::Full,
            },
        ));
        picture.set_texture(cx, texture.clone());
    }
    if let Some(texture) = texture {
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

fn key_name(key: &KeyEvent) -> String {
    let name = match key.key_code {
        KeyCode::LBracket => "[".into(),
        KeyCode::RBracket => "]".into(),
        KeyCode::ReturnKey => "Enter".into(),
        KeyCode::Comma => ",".into(),
        KeyCode::Period => ".".into(),
        #[cfg(not(target_os = "linux"))]
        KeyCode::Slash if key.modifiers.shift => "?".into(),
        code => format!("{code:?}")
            .trim_start_matches("Arrow")
            .trim_start_matches("Key")
            .to_string(),
    };
    player_core::ui::shortcuts::chord(
        &name,
        key.modifiers.control || key.modifiers.logo,
        key.modifiers.shift,
        key.modifiers.alt,
    )
}
fn main() -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    if std::env::var_os("DISPLAY").is_none_or(|display| display.is_empty()) {
        eprintln!("Makepad 需要 X11 或 XWayland。当前未设置 DISPLAY。");
        return std::process::ExitCode::FAILURE;
    }
    app_main();
    std::process::ExitCode::SUCCESS
}
