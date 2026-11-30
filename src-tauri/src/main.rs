// Hide the console window on Windows release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod secrets;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(commands::AppState::default())
        .invoke_handler(tauri::generate_handler![
            commands::list_collections,
            commands::create_collection,
            commands::open_collection,
            commands::tree,
            commands::load_request,
            commands::save_request,
            commands::create_request,
            commands::create_folder,
            commands::delete_node,
            commands::list_environments,
            commands::load_environment,
            commands::save_environment,
            commands::create_environment,
            commands::delete_environment,
            commands::import_postman,
            commands::export_collection,
            commands::export_environment,
            commands::send_request,
            commands::clear_cookies,
        ])
        .run(tauri::generate_context!())
        .expect("failed to start soapi");
}
