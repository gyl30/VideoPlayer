mod video;
mod video_gl;
mod winit_input;
use player_core::{Action, Control, Player, ui};
use slint::winit_030::winit;
use slint::{
    ComponentHandle, Image, SharedPixelBuffer, Timer, TimerMode,
    winit_030::{EventResult, WinitWindowAccessor},
};
use std::{cell::RefCell, rc::Rc, time::Duration};

slint::slint! {
    export global Palette {
        in property <color> bg;
        in property <color> fg;
        in property <color> accent;
        in property <color> edge;
        in property <color> hover;
        in property <color> track;
        in property <color> selected;
        in property <color> row;
    }
    export struct VideoOverlay {
        source: image, left: float, top: float, width: float, height: float,
    }
    export struct ButtonData {
        label: string, icon: image, text: string, height: int, active: bool,
        focused: bool, selected: bool, left: int, size: int, icon-size: int,
    }
    component Tool inherits Rectangle {
        in property <ButtonData> item;
        callback clicked;
        width: item.size * 1px;
        height: item.height * 1px;
        border-radius: 6px;
        border-width: item.focused ? 2px : 0px;
        border-color: Palette.accent;
        background: tap.has-hover && item.active ? Palette.hover : item.selected ? Palette.selected : transparent;
        accessible-role: button;
        accessible-label: item.label;
        accessible-enabled: item.active;
        accessible-action-default => { if root.item.active { root.clicked(); } }
        Image {
            source: root.item.icon;
            width: root.item.icon-size * 1px; height: self.width;
            x: root.item.text == "" ? (parent.width - self.width) / 2 : parent.width - self.width - 3px;
        }
        if item.text != "": Text {
            x: 1px; width: parent.width - root.item.icon-size * 1px - 4px;
            text: root.item.text;
            font-size: 13px;
            font-weight: 600;
            color: Palette.fg;
            horizontal-alignment: center;
            vertical-alignment: center;
        }
        tap := TouchArea {
            enabled:root.item.active;
            mouse-cursor: pointer;
            clicked => { root.clicked(); }
        }
    }

    component Track inherits Rectangle {
        in property<bool> enabled: true;
        in property <float> value;
        in property <float> maximum;
        in property <float> full: maximum;
        in property <color> fill-color: Palette.accent;
        in property <color> handle-color: white;
        private property <length> inset: continuous ? 7px : 0px;
        in property <float> step: 1;
        private property <float> fill: min(1, value * maximum / full);
        in property <[float]> chapters;
        in property <float> a: -1;
        in property <float> b: -1;
        accessible-role: slider;
        accessible-enabled: root.enabled;
        accessible-value-minimum: 0;
        accessible-value-maximum: root.maximum;
        accessible-value-step: root.step;
        accessible-value: root.value * root.maximum;
        accessible-action-set-value(v) => {
            if root.enabled && v.is-float() { root.seek(clamp(v.to-float() / root.maximum, 0, 1)); }
        }
        accessible-action-increment => { if root.enabled { root.seek(min(1, root.value + root.step / root.maximum)); } }
        accessible-action-decrement => { if root.enabled { root.seek(max(0, root.value - root.step / root.maximum)); } }
        callback seek(float);
        in property <bool> continuous: false;
        height: 22px;
        Rectangle {
            height: 4px; width: root.width - 2 * root.inset;
            background: Palette.track;
            border-radius: 3px;
            Rectangle {
                x: 0;
                width: root.fill * parent.width;
                border-radius: 3px;
                background: root.fill-color;
            }
        }
        Rectangle {
            width: root.continuous ? (hit.has-hover ? 13px : 10px) : 14px; height: self.width;
            x: root.continuous ? 7px + root.fill * (root.width - 14px) - self.width / 2 : root.fill * (root.width - self.width);
            border-radius: self.width / 2;
            background: root.handle-color;
            border-color: root.enabled ? Palette.accent : Palette.track;
            border-width: root.continuous ? 0px : 2px;
        }
        for chapter in root.chapters: Rectangle {
            visible: root.enabled && chapter > 0;
            x: min(root.width - 2px, chapter * root.width); y: root.height - 3px;
            width: 2px; height: 3px; background: Palette.fg;
        }
        if root.enabled && root.a >= 0 && root.b >= 0: Rectangle {
            x: root.a * root.width; y: 0;
            width: max(2px, (root.b - root.a) * root.width); height: 2px;
            background: Palette.accent;
        }
        for marker in [root.a, root.b]: Rectangle {
            visible: root.enabled && marker >= 0;
            x: min(root.width - 2px, marker * root.width);
            width: 2px; background: Palette.accent;
        }
        hit := TouchArea {
            enabled:root.enabled;
            mouse-cursor: pointer;
            private property <float> ratio: clamp((self.mouse-x - 7px) / (self.width - 14px), 0, 1);
            pointer-event(event) => {
                if root.continuous && ((event.kind == PointerEventKind.down && event.button == PointerEventButton.left)
                    || (event.kind == PointerEventKind.move && self.pressed)) {
                    root.seek(self.ratio * root.full / root.maximum);
                }
            }
        }
    }

    export struct TitleAction {
        label: string, offset: int, size: int,
    }

    export component Viewer inherits Window {
        title: root.caption;
        no-frame: true;
        in property <image> title-bar;
        in property <string> title-tip;
        in property <int> title-height;
        in property <bool> title-left;
        in property <[TitleAction]> window-actions;
        callback window-action(int);
        if !root.full: Rectangle {
            x: 0; y: 0; width: parent.width; height: root.title-height * 1px;
            Image { source:root.title-bar; width:parent.width; height:parent.height; image-fit:fill; }
            for command[i] in root.window-actions: Rectangle {
                x: (root.title-left ? 0px : parent.width) + command.offset * 1px;
                y: 0; width: command.size * 1px; height: parent.height;
                accessible-role: button;
                accessible-label: command.label;
                accessible-action-default => {root.window-action(i);}
                TouchArea { clicked => {root.window-action(i);} }
            }
        }
        in property <string> caption;
        in property <string> description;
        in property <[float]> chapters;
        in property <float> a;
        in property <float> b;
        preferred-width: 1000px;
        preferred-height: 650px;
        min-width: 680px;
        min-height: 420px;
        in property <length> frame-width;
        in property <color> frame-color;
        background: root.frame-color;
        in property <image> picture;
        in property <VideoOverlay> overlay;
        in property <string> elapsed;
        in property <string> duration;
        in property <[ButtonData]> buttons;
        in property <int> volume-left;
        in property <int> volume;
        in property <int> volume-width;
        in property <color> volume-fill;
        in property <color> volume-handle;
        in property <color> volume-text;
        in property <float> progress;
        in property <bool> can-seek;
        in property <bool> controls;
        in property <bool> full;
        in property <bool> top;

        out property <float> video-width: screen.width / 1px;
        out property <float> video-height: screen.height / 1px;

        always-on-top: top;
        callback preview-ready();
        callback wake-player();
        callback send(int);
        callback seek(float);
        callback set-volume(int);

        screen := Image {
            x: root.frame-width;
            width: parent.width - root.frame-width * 2;
            height: root.full ? parent.height : bar.y - self.y;
            y: root.full ? 0px : root.title-height * 1px;
            source: root.picture;
            image-fit: fill;
            accessible-role: image;
            accessible-label: root.description;
        }
        if root.overlay.width > 0: Image {
            x: screen.x + root.overlay.left * screen.width;
            y: screen.y + root.overlay.top * screen.height;
            width: root.overlay.width * screen.width;
            height: root.overlay.height * screen.height;
            source: root.overlay.source;
            image-fit: fill;
        }
        if !root.full && root.title-tip != "": Rectangle {
            x: root.title-left ? 8px : parent.width - self.width - 8px;
            y: root.title-height * 1px + 4px;
            width: 60px; height: 26px; background: #2a2a2a;
            Text {
                text: root.title-tip; font-size: 12px; color: white;
                horizontal-alignment: center; vertical-alignment: center;
            }
        }
        bar := Rectangle {
            x: root.frame-width;
            y: parent.height - self.height - root.frame-width;
            width: screen.width;
            height: root.controls ? 96px : 0px;
            visible: root.controls;
            background: @linear-gradient(180deg, Palette.row, Palette.bg);
            Rectangle { y:0; height:1px; background: Palette.edge; }
            HorizontalLayout {
                height:22px; y:3px; padding-left:16px; padding-right:16px;
                Text {text:root.elapsed; width:72px; color:Palette.fg; font-size:12px; vertical-alignment:center;}
                Track {
                    accessible-label: "播放进度（百分比）";
                    maximum:100;
                    enabled:root.can-seek;
                    horizontal-stretch:1;
                    value:root.progress;
                    chapters: root.chapters; a: root.a; b: root.b;
                    seek(pos) => {root.seek(pos);}
                }
                Text {text:root.duration; width:72px; color:Palette.fg; font-size:12px; horizontal-alignment:right; vertical-alignment:center;}
            }
            for b[i] in root.buttons: Tool {
                item:b; x:b.left * 1px; y:61px - self.height / 2;
                clicked => {root.send(i);}
            }
            if root.width >= 680px: Track {
                x:root.volume-left * 1px; y:45px; width:root.volume-width * 1px; height:32px;
                accessible-label: "音量";
                maximum:150; full:100; step:5; fill-color: root.volume-fill; handle-color: root.volume-handle;
                continuous:true;
                value:root.volume / 150;
                seek(pos) => {root.set-volume(round(pos * 150));}
            }
            if root.width >= 680px: Text {
                x:(root.volume-left + root.volume-width + 4) * 1px; y:45px; width:42px; height:32px;
                text: root.volume + "%"; color:root.volume-text; font-size:12px; horizontal-alignment:center; vertical-alignment:center;
            }
        }
    }
}

fn viewport(
    window: &slint::Window,
    state: &ui::State,
    visual: ui::title::WindowState,
) -> winit_input::Viewport {
    let scale = f64::from(window.scale_factor());
    let size = window.size();
    winit_input::Viewport::new(
        f64::from(size.width) / scale,
        f64::from(size.height) / scale,
        state,
        visual.frame(&state.theme, state.fullscreen),
    )
}

fn bind_input(viewer: &Viewer, player: Rc<RefCell<Player>>) -> Rc<RefCell<winit_input::Input>> {
    let send = |player: &Rc<RefCell<Player>>| {
        let player = player.clone();
        move |action| player.borrow_mut().dispatch(action)
    };
    let command = send(&player);
    viewer.on_send(move |i| {
        if let Some(c) = ui::controls().nth(i as usize) {
            command(c.into())
        }
    });
    let volume = send(&player);
    viewer.on_set_volume(move |v| volume(Action::Volume(v as u32)));
    let seek = send(&player);
    viewer.on_seek(move |v| seek(Action::Seek(v.into())));
    let input = Rc::new(RefCell::new(winit_input::Input::default()));
    let events = input.clone();
    viewer.window().on_winit_window_event(move |window, event| {
        let scale = f64::from(window.scale_factor());
        let mut player = player.borrow_mut();
        let mut events = events.borrow_mut();
        let view = viewport(window, player.state(), events.chrome.visual.window);
        if !events.chrome.handle(event, view, scale) {
            events.handle(event, view, scale, &mut player);
        }
        if let Some(drag) = events.chrome.take_drag() {
            window.with_winit_window(|w| drag.start(w));
        }
        EventResult::Propagate
    });
    input
}

fn main() -> Result<(), slint::PlatformError> {
    let prefer_gl = cfg!(windows) && std::env::var_os("SLINT_BACKEND").is_none();
    let output = video::VideoOutput::new();
    match run(output.clone(), prefer_gl) {
        Err(error) if prefer_gl && !output.rendering_started() => {
            eprintln!("OpenGL 窗口初始化失败，改用软件渲染重新启动：{error}");
            restart_with_software()
        }
        result => result,
    }
}

// Slint 在窗口首次显示时才创建上下文，已安装的后端不能在进程内替换。
// 仅给子进程指定后端，避免再次触发重试。
fn restart_with_software() -> Result<(), slint::PlatformError> {
    let exe = std::env::current_exe().map_err(|e| format!("无法定位播放器：{e}"))?;
    let status = std::process::Command::new(exe)
        .args(std::env::args_os().skip(1))
        .env("SLINT_BACKEND", "winit-software")
        .status()
        .map_err(|e| format!("无法启动软件渲染进程：{e}"))?;
    if !status.success() {
        return Err(format!("软件渲染进程异常退出：{status}").into());
    }
    Ok(())
}

fn run(output: Rc<video::VideoOutput>, prefer_gl: bool) -> Result<(), slint::PlatformError> {
    if prefer_gl {
        slint::BackendSelector::new()
            .renderer_name("femtovg".into())
            .require_opengl_with_version(3, 3)
            .select()?;
    }
    let viewer = Viewer::new()?;
    let player = Rc::new(RefCell::new(output.attach(&viewer)));
    let input = bind_input(&viewer, player.clone());
    // 预览解码完成时唤醒窗口，避免暂停时还要等下一次播放定时器。
    let weak = viewer.as_weak();
    player.borrow_mut().on_preview_ready(move || {
        let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_preview_ready());
    });
    let preview = player.clone();
    let display = output.clone();
    let weak = viewer.as_weak();
    viewer.on_preview_ready(move || {
        let mut player = preview.borrow_mut();
        if player.poll_preview()
            && let Some(ui) = weak.upgrade()
        {
            display.update(&ui, &mut player);
        }
    });
    let session = player.clone();
    viewer.window().on_close_requested(move || {
        if !session.borrow_mut().handle_close_request() {
            // 与标题栏关闭一致，先退出事件循环，避免隐藏窗口时清理纹理触发重入绘制。
            let _ = slint::quit_event_loop();
        }
        slint::CloseRequestResponse::KeepWindowShown
    });
    let timer = Rc::new(Timer::default());
    let wake = timer.clone();
    viewer.on_wake_player(move || {
        if wake.interval() > Duration::from_millis(1) {
            wake.set_interval(Duration::from_millis(1));
        }
    });
    let clock = Rc::downgrade(&timer);
    let weak = viewer.as_weak();
    let mut previous = player_core::State::default();
    let mut width = 0;
    let mut title_bar = player_core::TitleBar::default();
    let mut caption = None;
    let mut images = std::collections::HashMap::new();
    viewer.set_volume_left(ui::layout::VOLUME_LEFT as i32);
    timer.start(TimerMode::Repeated, Duration::from_millis(1), move || {
        let Some(ui) = weak.upgrade() else { return };
        let mut player = player.borrow_mut();
        player.resize(ui.get_video_width() as u32, ui.get_video_height() as u32);
        if let Some(action) = input.borrow_mut().dropped.take() {
            player.dispatch(action);
        }
        player.tick();
        let interval = player.refresh_interval();
        if let Some(timer) = clock.upgrade()
            && timer.interval() != interval
        {
            timer.set_interval(interval);
        }
        if ui.get_full() != player.state().fullscreen {
            input.borrow_mut().pointer.cancel(|a| player.dispatch(a));
        }
        ui.window().with_winit_window(|w| {
            player.attach_winit_window(player_core::x11_id(w));
            let state = player.state();
            let mut events = input.borrow_mut();
            let view = viewport(ui.window(), state, events.chrome.visual.window);
            if events.sync(w, player.text_input(), view) {
                let _ = slint::quit_event_loop();
            }
            if player.state().on_top && player_core::is_wayland(w) {
                player.on_top_failed();
            }
        });
        match player.take_window_request() {
            Some(player_core::WindowRequest::Raise) => {
                ui.window().with_winit_window(|w| {
                    w.set_minimized(false);
                    w.focus_window()
                });
            }
            Some(player_core::WindowRequest::Quit) => {
                let _ = slint::quit_event_loop();
                return;
            }
            None => {}
        }
        output.update(&ui, &mut player);
        let state = player.state().clone();
        drop(player);
        let visual = input.borrow().chrome.visual;
        let view = viewport(ui.window(), &state, visual.window);
        ui.set_frame_width(view.frame.width as f32);
        ui.set_frame_color(slint::Color::from_argb_encoded(
            0xff000000 | view.frame.color,
        ));
        if !state.fullscreen
            && let Some(frame) = title_bar.update(&state, view.width as u32, visual.window)
        {
            ui.set_title_bar(Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
                &frame.rgba,
                frame.width,
                frame.height,
            )));
        }
        let tip = visual.tooltip();
        if ui.get_title_tip() != tip {
            ui.set_title_tip(tip.into());
        }
        let layout = ui::title::Layout::for_theme(&state.theme);
        if caption != Some((layout, visual.window.maximized)) {
            caption = Some((layout, visual.window.maximized));
            ui.set_title_height(layout.height as i32);
            ui.set_title_left(layout.left);
            let mut x = layout.buttons_start(0.) as i32;
            let actions = layout.buttons.map(|key| {
                let size = layout.button_width(key) as i32;
                let offset = x;
                x += size;
                TitleAction {
                    label: key.label(visual.window.maximized).into(),
                    offset,
                    size,
                }
            });
            ui.set_window_actions(Rc::new(slint::VecModel::from(actions.to_vec())).into());
            let chrome = input.clone();
            ui.on_window_action(move |i| {
                chrome.borrow_mut().chrome.button = layout.buttons.get(i as usize).copied();
            });
        }
        let (start, end) = state.times();
        ui.set_elapsed(start.into());
        ui.set_duration(end.into());
        ui.set_can_seek(state.can_seek);
        if state.title != previous.title || ui.get_caption().is_empty() {
            ui.set_caption(state.window_title().into());
        }
        if state.accessible_text != previous.accessible_text {
            ui.set_description(state.accessible_text.as_str().into());
        }
        if state.timeline.chapters != previous.timeline.chapters {
            let chapters = state
                .timeline
                .chapters
                .iter()
                .map(|&v| v as f32)
                .collect::<Vec<_>>();
            ui.set_chapters(Rc::new(slint::VecModel::from(chapters)).into());
        }
        ui.set_a(state.timeline.a.unwrap_or(-1.) as f32);
        ui.set_b(state.timeline.b.unwrap_or(-1.) as f32);
        if state.toolbar_changed(&previous) || width != ui.get_video_width() as u32 {
            width = ui.get_video_width() as u32;
            let buttons = ui::layout::positions(width)
                .map(|(c, x)| ButtonData {
                    active: c.enabled(&state),
                    focused: state.focus == Some(c),
                    height: c.height() as i32,
                    selected: c == Control::Playlist && state.playlist_open,
                    left: x as i32,
                    size: c.width() as i32,
                    icon_size: c.icon_size() as i32,
                    label: c.tooltip(&state).into(),
                    icon: {
                        let icon = c.glyph(&state);
                        let size = c.icon_size();
                        images
                            .entry(icon)
                            .or_insert_with(|| {
                                Image::from_rgba8(SharedPixelBuffer::clone_from_slice(
                                    &icon.rgba(size),
                                    size,
                                    size,
                                ))
                            })
                            .clone()
                    },
                    text: if c == Control::Speed {
                        state.rate.as_str().into()
                    } else {
                        Default::default()
                    },
                })
                .collect::<Vec<_>>();
            ui.set_buttons(Rc::new(slint::VecModel::from(buttons)).into());
        }
        let rgb = |color| slint::Color::from_argb_encoded(0xff000000 | color);
        ui.set_volume(state.volume as i32);
        ui.set_volume_width(ui::layout::volume_width(width) as i32);
        ui.set_volume_fill(rgb(state.volume_fill()));
        ui.set_volume_handle(rgb(state.volume_handle()));
        ui.set_volume_text(rgb(state.volume_text_color()));
        ui.set_progress(state.progress as f32);

        ui.set_controls(state.controls);
        let (_, fg, accent, selected) = player_core::palette(&state.theme);
        let style = state.controls_style();
        let palette = ui.global::<Palette>();
        palette.set_bg(rgb(style.bottom));
        palette.set_fg(rgb(fg));
        palette.set_accent(rgb(accent));
        palette.set_edge(rgb(style.edge));
        palette.set_hover(rgb(style.hover));
        palette.set_track(rgb(state.colors().slider_groove));
        palette.set_selected(rgb(selected));
        palette.set_row(rgb(style.top));
        ui.set_top(state.on_top);
        if ui.get_full() != state.fullscreen {
            ui.set_full(state.fullscreen);
            ui.window().set_fullscreen(state.fullscreen);
        }
        previous = state;
    });
    let result = viewer.run();
    if prefer_gl && result.is_err() {
        // 异常退出也要解除窗口对回调和播放器单实例锁的引用。
        let _ = viewer.hide();
    }
    result
}
