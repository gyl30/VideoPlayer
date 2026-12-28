#[path = "../../web.rs"]
mod web;

use player_core::{Action, Player, State};
use std::sync::Mutex;
use tauri::{Manager, WindowEvent, ipc::Response};
use tauri_runtime::window::DragDropEvent;

type Session<'a> = tauri::State<'a, Mutex<Player>>;

#[tauri::command]
fn command(session: Session<'_>, action: player_core::Control) {
    let mut player = session.lock().unwrap();
    if action.enabled(player.state()) {
        player.dispatch(action.into());
    }
}

#[tauri::command]
fn toolbar(session: Session<'_>) -> [Vec<web::Button>; 3] {
    web::toolbar(session.lock().unwrap().state())
}

#[tauri::command]
fn input(session: Session<'_>, input: web::Input) {
    input.apply(&mut session.lock().unwrap());
}

#[tauri::command]
fn theme(name: &str) -> String {
    web::theme(name)
}

#[tauri::command]
fn marks(session: Session<'_>) -> String {
    web::marks(session.lock().unwrap().state())
}

#[tauri::command]
fn frame(session: Session<'_>) -> Response {
    Response::new(web::pixels(session.lock().unwrap().frame()))
}

#[tauri::command]
fn chrome(name: &str, maximized: bool) -> web::Caption {
    web::caption(name, maximized)
}

#[tauri::command]
fn window_action(window: tauri::Window, action: web::WindowAction) -> Result<(), String> {
    use web::WindowAction::*;
    match action {
        Drag => window.start_dragging(),
        Minimize => window.minimize(),
        Maximize if window.is_maximized().unwrap_or(false) => window.unmaximize(),
        Maximize => window.maximize(),
        Close => window.close(),
    }
    .map_err(|error| error.to_string())
}

#[tauri::command]
fn state(session: Session<'_>, window: tauri::Window) -> (State, bool, u64) {
    let (state, request, interval) = {
        let mut player = session.lock().unwrap();
        player.attach_x11_window_with_size(player_core::x11_id(&window), Some(web::WINDOW_SIZE));
        player.tick();
        if player.state().on_top && player_core::is_wayland(&window) {
            player.on_top_failed();
        }
        (
            player.state().clone(),
            player.take_window_request(),
            player.refresh_interval().as_millis() as u64,
        )
    };
    match request {
        Some(player_core::WindowRequest::Raise) => {
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
        Some(player_core::WindowRequest::Quit) => {
            let _ = window.destroy();
            return (state, false, interval);
        }
        None => {}
    }
    let title = state.window_title();
    if window.title().as_ref().ok() != Some(&title) {
        let _ = window.set_title(&title);
    }
    if window.is_fullscreen().ok() != Some(state.fullscreen) {
        let _ = window.set_fullscreen(state.fullscreen);
    }
    if window.is_always_on_top().ok() != Some(state.on_top) {
        let _ = window.set_always_on_top(state.on_top);
    }
    (state, window.is_maximized().unwrap_or(false), interval)
}

fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        .manage(Mutex::new(Player::new("tauri")))
        .invoke_handler(tauri::generate_handler![
            command,
            toolbar,
            input,
            frame,
            state,
            theme,
            marks,
            chrome,
            window_action
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && window
                    .state::<Mutex<Player>>()
                    .lock()
                    .unwrap()
                    .handle_close_request()
            {
                api.prevent_close();
            }
            if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
                window
                    .state::<Mutex<Player>>()
                    .lock()
                    .unwrap()
                    .dispatch(Action::DropFiles(paths.clone()));
            }
        })
        .run(tauri_macros::generate_context!())
}
