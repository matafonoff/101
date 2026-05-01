mod game;

use std::sync::{Arc, Mutex};

use game::commands::{
    create_local_game, draw_card, end_turn, play_card, start_next_round, SharedRuntime,
};
use game::LocalGameRuntime;

#[tauri::command]
fn ping() -> String {
    "pong".to_string()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let runtime: SharedRuntime = Arc::new(Mutex::new(LocalGameRuntime::new()));
    let runtime_for_setup = Arc::clone(&runtime);

    tauri::Builder::default()
        .manage(runtime)
        .setup(move |app| {
            if let Ok(mut guard) = runtime_for_setup.lock() {
                guard.set_app_handle(app.handle().clone());
            }
            if cfg!(debug_assertions) {
                app.handle().plugin(
                    tauri_plugin_log::Builder::default()
                        .level(log::LevelFilter::Info)
                        .build(),
                )?;
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ping,
            create_local_game,
            play_card,
            draw_card,
            end_turn,
            start_next_round,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
