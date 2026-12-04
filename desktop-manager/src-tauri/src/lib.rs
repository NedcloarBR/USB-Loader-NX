mod art;
mod commands;
mod drives;
mod jobs;
mod settings;
mod transfer;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            commands::setup(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_drives,
            commands::keys_status,
            commands::set_keys_path,
            commands::get_language,
            commands::set_language,
            commands::scan,
            commands::scan_sources,
            commands::get_sources,
            commands::set_sources,
            commands::plan_transfer,
            commands::plan_convert,
            commands::start_jobs,
            commands::cancel_jobs,
            commands::get_output_dir,
            commands::set_output_dir,
            commands::remove_games,
            commands::write_art_to_drive,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the app");
}
