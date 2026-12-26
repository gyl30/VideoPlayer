#[path = "../../web.rs"]
mod web;

use dioxus::html::HasFileData;
use dioxus::{desktop, prelude::*};
use player_core::{Action, Player};
use std::time::Duration;

fn main() {
    let window = desktop::WindowBuilder::new()
        .with_title("VideoPlayer · dioxus")
        .with_min_inner_size(desktop::LogicalSize::new(500., 320.))
        .with_inner_size(desktop::LogicalSize::new(1000., 650.));
    LaunchBuilder::desktop()
        .with_cfg(desktop::Config::new().with_window(window).with_menu(None))
        .launch(app);
}

fn app() -> Element {
    let mut player = use_signal(|| Player::new("dioxus"));
    let mut state = use_signal(|| player.peek().state().clone());
    let window = desktop::use_window();
    desktop::use_asset_handler("frame", move |_, responder| {
        let data = web::pixels(player.write().frame());
        let response = desktop::wry::http::Response::builder()
            .header("Content-Type", "application/octet-stream")
            .header("Cache-Control", "no-store")
            .body(data)
            .unwrap();
        responder.respond(response);
    });

    use_future(move || {
        let window = window.clone();
        async move {
            let mut timer = tokio::time::interval(Duration::from_millis(33));
            timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                timer.tick().await;
                let snapshot = {
                    let mut session = player.write();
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
                if snapshot.fullscreen != state.peek().fullscreen {
                    window.set_fullscreen(snapshot.fullscreen);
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

    let status = state.read();
    let (elapsed, duration) = status.times();
    rsx! {
        style { {include_str!("../../web/player.css")} }
        main {
            ondragover: move |event| event.prevent_default(),
            ondrop: move |event| {
                event.prevent_default();
                let files = event.files().into_iter().map(|f| f.path()).collect();
                player.write().dispatch(Action::Files(files));
            },
            canvas {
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
                div { class: "timeline",
                    time { "{elapsed}" }
                    input {
                        id: "seek", r#type: "range", max: "1", step: "0.001",
                        style: format!("--fill:{}%",status.progress*100.),
                        disabled: !status.can_seek, aria_label: "播放进度", value: "{status.progress}",
                        oninput: move |e| if let Ok(x) = e.value().parse() { web::Input::Seek(x).apply(&mut player.write()) }
                    }
                    time { "{duration}" }
                }
                nav {
                    for (index, group) in web::toolbar(&status).into_iter().enumerate() {
                        div { key: "{index}",
                            for item in group {
                                button {
                                    key: "{item.control:?}", "data-action": "{item.control:?}",
                                    disabled: !item.enabled, title: "{item.title}", aria_label: "{item.title}",
                                    onclick: move |_| player.write().dispatch(item.control.into()),
                                    if let Some(svg) = item.svg {
                                        span { dangerous_inner_html: svg }
                                    } else { "{status.rate}" }
                                }
                            }
                            if index == 0 {
                                input {
                                    id: "volume", r#type: "range", max: "150", aria_label: "音量",
                                    style: format!("--fill:{}%",status.volume as f64/1.5),
                                    title: "音量 {status.volume}%", value: "{status.volume}",
                                    oninput: move |e| if let Ok(x) = e.value().parse() { web::Input::Volume(x).apply(&mut player.write()) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
