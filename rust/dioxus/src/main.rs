#[path = "../../web.rs"]
mod web;

use dioxus::html::HasFileData;
use dioxus::{desktop, prelude::*};
use player_core::{Action, Player};
use std::time::Duration;

fn main() {
    let window = desktop::WindowBuilder::new()
        .with_title("VideoPlayer · dioxus")
        .with_decorations(false)
        .with_min_inner_size(desktop::LogicalSize::new(
            player_core::ui::layout::MIN_WIDTH as f64,
            player_core::ui::layout::MIN_HEIGHT as f64,
        ))
        .with_inner_size(desktop::LogicalSize::new(
            web::WINDOW_SIZE.0,
            web::WINDOW_SIZE.1,
        ));
    LaunchBuilder::desktop()
        .with_cfg(
            desktop::Config::new()
                .with_disable_dma_buf_on_wayland(false)
                .with_window(window)
                .with_menu(None),
        )
        .launch(app);
}

#[cfg(target_os = "linux")]
fn use_player_loop<F: Future<Output = ()> + 'static>(start: impl FnOnce() -> F) {
    // 最小化后 WebKit 可能暂停确认 DOM 更新，媒体命令仍须由桌面事件循环处理。
    dioxus::core::use_hook_with_cleanup(
        || std::rc::Rc::new(glib::MainContext::default().spawn_local(start())),
        |task| task.abort(),
    );
}

#[cfg(not(target_os = "linux"))]
use dioxus::prelude::use_future as use_player_loop;

fn app() -> Element {
    let mut player = use_signal(|| Player::new("dioxus"));
    let mut state = use_signal(|| player.peek().state().clone());
    let window = desktop::use_window();
    let title_window = window.clone();
    let closing = window.clone();
    desktop::use_wry_event_handler(move |event, _| {
        if let desktop::tao::event::Event::WindowEvent {
            window_id,
            event: desktop::WindowEvent::CloseRequested,
            ..
        } = event
            && *window_id == closing.id()
            && player.write().handle_close_request()
        {
            closing.set_close_behavior(desktop::WindowCloseBehaviour::WindowHides);
        }
    });
    let mut maximized = use_signal(|| false);
    desktop::use_asset_handler("frame", move |_, responder| {
        let data = web::pixels(player.write().frame());
        let response = desktop::wry::http::Response::builder()
            .header("Content-Type", "application/octet-stream")
            .header("Cache-Control", "no-store")
            .body(data)
            .unwrap();
        responder.respond(response);
    });

    use_player_loop(move || {
        let window = window.clone();
        async move {
            window.set_title(&state.peek().window_title());
            #[cfg(target_os = "linux")]
            let mut drop_target = player_core::x11_id(window.window.as_ref()).and_then(|id| {
                player_x11::xdnd::Target::new(id)
                    .map_err(|e| eprintln!("初始化拖放失败 {e}"))
                    .ok()
            });
            let period = Duration::from_millis(33);
            #[cfg(not(target_os = "linux"))]
            let mut timer = {
                let mut timer = tokio::time::interval(period);
                timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                timer
            };
            loop {
                #[cfg(target_os = "linux")]
                glib::timeout_future(period).await;
                #[cfg(not(target_os = "linux"))]
                timer.tick().await;
                let snapshot = {
                    let mut session = player.write();
                    session.attach_x11_window_with_size(
                        player_core::x11_id(window.window.as_ref()),
                        Some(web::WINDOW_SIZE),
                    );
                    #[cfg(target_os = "linux")]
                    if let Some(target) = &mut drop_target {
                        match target.poll(player_core::accepts_drop) {
                            Ok(Some(paths)) => session.dispatch(Action::DropFiles(paths)),
                            Ok(None) => {}
                            Err(error) => eprintln!("读取拖放文件失败 {error}"),
                        }
                    }
                    session.tick();
                    if session.state().on_top && player_core::is_wayland(window.window.as_ref()) {
                        session.on_top_failed();
                    }
                    match session.take_window_request() {
                        Some(player_core::WindowRequest::Raise) => {
                            window.set_minimized(false);
                            window.set_focus();
                        }
                        Some(player_core::WindowRequest::Quit) => {
                            window.close();
                            return;
                        }
                        None => {}
                    }
                    session.state().clone()
                };
                if window.is_maximized() != *maximized.peek() {
                    maximized.set(window.is_maximized());
                }
                if snapshot.title != state.peek().title {
                    window.set_title(&snapshot.window_title());
                }
                if snapshot.fullscreen != state.peek().fullscreen {
                    window.set_fullscreen(snapshot.fullscreen);
                }
                if (state.peek().modal && !snapshot.modal)
                    || (state.peek().fullscreen && !snapshot.fullscreen)
                {
                    window.set_close_behavior(desktop::WindowCloseBehaviour::WindowCloses);
                    window.set_visible(true);
                }
                if snapshot.on_top != state.peek().on_top {
                    window.set_always_on_top(snapshot.on_top);
                }
                if snapshot != *state.peek() {
                    state.set(snapshot);
                }
            }
        }
    });

    let theme = use_memo(move || state.read().theme.clone());
    let chrome = use_memo(move || web::caption(&theme.read(), maximized()));
    let caption = chrome.read();
    let status = state.read();
    let (elapsed, duration) = status.times();
    rsx! {
        style { {include_str!("../../web/player.css")} }
        main {
            style: "{caption.frame}",
            ondragover: move |event| event.prevent_default(),
            ondrop: move |event| {
                event.prevent_default();
                let files = event.files().into_iter().map(|f| f.path()).collect();
                player.write().dispatch(Action::DropFiles(files));
            },
            canvas {
                role: "img", "data-cursor": "{status.cursor_visible}", aria_live: "polite", aria_label: "{status.accessible_text}",
                onmounted: move |_| async move {
                    let mut eval = document::eval(concat!(
                        include_str!("../../web/canvas.js"),
                        r#"
                        attachCanvas(input => dioxus.send(input), async () => {
                            const response = await fetch("/frame", {cache:"no-store"});
                            return response.arrayBuffer();
                        });
                        await dioxus.recv();
                        "#
                    ));
                    while let Ok(input) = eval.recv::<web::Input>().await {
                        input.apply(&mut player.write());
                    }
                }
            }
            input {
                id: "name", r#type: "text", disabled: !status.editing,
                autocomplete: "off", maxlength: "64", aria_label: "播放列表名称",
            }
            footer {
                class: if status.controls { "" } else { "is-hidden" },
                style: web::theme(&status.theme),
                "data-menu": "{status.menu_open}",
                "data-boost": (status.volume > 100).to_string(),
                "data-fullscreen": "{status.fullscreen}",
                div { class: "timeline",
                    time { "{elapsed}" }
                    div { class: "track",
                        input {
                            id: "seek", r#type: "range", max: "1", step: "0.001",
                            style: format!("--fill:{}%",status.progress*100.),
                            disabled: !status.can_seek, aria_label: "播放进度", value: "{status.progress}",
                        }
                        span { background: web::marks(&status) }
                    }
                    time { "{duration}" }
                }
                nav {
                    for (index, group) in web::toolbar(&status).into_iter().enumerate() {
                        div { key: "{index}",
                            for item in group {
                                button {
                                    key: "{item.control:?}", "data-action": "{item.control:?}",
                                    aria_pressed: item.pressed.map(|pressed| pressed.to_string()),
                                    disabled: !item.enabled, title: "{item.title}", aria_label: "{item.title}",
                                    onclick: move |_| player.write().dispatch(item.control.into()),
                                    if let Some(svg) = item.svg {
                                        span { style: "--icon-size:{item.icon_size}px", dangerous_inner_html: svg }
                                    } else { "{status.rate}" }
                                }
                            }
                            if index == 0 {
                                input {
                                    id: "volume", r#type: "range", max: "150", aria_label: "音量",
                                    style: "--level:{status.volume}%",
                                    title: "音量 {status.volume}%", value: "{status.volume}",
                                }
                                span { class: "percent", "{status.volume}%" }
                            }
                        }
                    }
                }
            }
            header {
                hidden: status.fullscreen,
                style: "{caption.style}",
                "data-theme": "{status.theme}",
                onmounted: move |_| {
                    let window = title_window.clone();
                    async move {
                        let mut eval = document::eval(concat!(
                            include_str!("../../web/title.js"),
                            "attachTitle(action => dioxus.send(action)); await dioxus.recv();"
                        ));
                        while let Ok(action) = eval.recv::<web::WindowAction>().await {
                            match action {
                                web::WindowAction::Drag => window.drag(),
                                web::WindowAction::Minimize => window.set_minimized(true),
                                web::WindowAction::Maximize => window.toggle_maximized(),
                                web::WindowAction::Close => window.close(),
                            }
                        }
                    }
                },
                div { class: "caption",
                    span { class: "app",
                        canvas { "data-rgba": "{caption.app}", aria_hidden: "true" }
                        "视频播放器"
                    }
                    for button in &caption.buttons {
                        button {
                            key: "{button.action}", "data-window": "{button.action}",
                            aria_label: "{button.label}", title: "{button.label}",
                            canvas { "data-rgba": "{button.icon}", aria_hidden: "true" }
                        }
                    }
                }
                span { class: "filename", title: "{status.title}" }
            }
            if !status.fullscreen && !maximized() {
                ResizeHandles {}
            }
        }
    }
}

// WebKit 会先消费边缘按下事件，显式交给窗口管理器完成拖动缩放。
#[component]
fn ResizeHandles() -> Element {
    use desktop::tao::window::ResizeDirection::*;
    let window = desktop::use_window();
    rsx! {
        div { class: "edges", aria_hidden: "true",
            for (side, direction) in [("n",North),("s",South),("e",East),("w",West),
                ("nw",NorthWest),("ne",NorthEast),("sw",SouthWest),("se",SouthEast)] {
                div {
                    class: "{side}",
                    onmousedown: {
                        let window = window.clone();
                        move |event: MouseEvent| {
                            if event.trigger_button() == Some(dioxus::html::input_data::MouseButton::Primary) {
                                let _ = window.drag_resize_window(direction);
                            }
                        }
                    }
                }
            }
        }
    }
}
