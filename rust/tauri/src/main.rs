#[path = "../../web.rs"]
mod web;

use player_core::{Action, Player, State};
use std::sync::Mutex;
use tauri::{Manager, WindowEvent, ipc::Response};
use tauri_runtime::window::DragDropEvent;

#[derive(serde::Deserialize)]
enum Command {
    Open,
    Previous,
    Back,
    Toggle,
    Forward,
    Next,
    Stop,
    Mute,
    Speed,
    Playlist,
    Menu,
    Fullscreen,
    Seek(f64),
    Volume(u32),
}

type Session<'a> = tauri::State<'a, Mutex<Player>>;

#[tauri::command]
fn command(session: Session<'_>, action: Command) {
    let action = match action {
        Command::Open => Action::Open,
        Command::Previous => Action::Previous,
        Command::Back => Action::Back,
        Command::Toggle => Action::Toggle,
        Command::Forward => Action::Forward,
        Command::Next => Action::Next,
        Command::Stop => Action::Stop,
        Command::Mute => Action::Mute,
        Command::Speed => Action::Speed,
        Command::Playlist => Action::Playlist,
        Command::Menu => Action::Menu,
        Command::Fullscreen => Action::Fullscreen,
        Command::Seek(x) => Action::Seek(x.clamp(0., 1.)),
        Command::Volume(x) => Action::Volume(x.min(150)),
    };
    session.lock().unwrap().dispatch(action);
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
fn frame(session: Session<'_>) -> Response {
    Response::new(web::pixels(session.lock().unwrap().frame()))
}

#[tauri::command]
fn state(session: Session<'_>, window: tauri::Window) -> State {
    let (state, request) = {
        let mut player = session.lock().unwrap();
        player.tick();
        (player.state().clone(), player.take_window_request())
    };
    match request {
        Some(player_core::WindowRequest::Raise) => {
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
        Some(player_core::WindowRequest::Quit) => {
            let _ = window.close();
            return state;
        }
        None => {}
    }
    if window.is_fullscreen().ok() != Some(state.fullscreen) {
        let _ = window.set_fullscreen(state.fullscreen);
    }
    if window.is_always_on_top().ok() != Some(state.on_top) {
        let _ = window.set_always_on_top(state.on_top);
    }
    state
}

fn main() -> tauri::Result<()> {
    tauri::Builder::default()
        .manage(Mutex::new(Player::new("tauri")))
        .invoke_handler(tauri::generate_handler![
            command, input, frame, state, theme
        ])
        .on_window_event(|window, event| {
            if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
                window
                    .state::<Mutex<Player>>()
                    .lock()
                    .unwrap()
                    .dispatch(Action::Files(paths.clone()));
            }
        })
        .run(tauri_macros::generate_context!())
}
