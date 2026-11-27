mod accounts;
mod assets;
mod catalog;
mod categories;
mod commands;
mod contracts;
mod db;
mod depot_import;
mod detect;
mod error;
mod i18n;
mod import;
mod mcp;
mod mcp_setup;
mod migrations;
mod networth;
mod quotes;
mod rules;
mod schedule;
mod settings;
mod transactions;
mod updater;
mod util;

use tauri::Manager;

pub fn run_mcp() {
    if let Err(e) = mcp::serve_stdio() {
        eprintln!("[mcp] {e}");
        std::process::exit(1);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default().plugin(tauri_plugin_opener::init());
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    builder
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let conn = db::open(&dir.join("midas.db"))?;
            i18n::set_language(&settings::get_settings(&conn)?.language);
            app.manage(db::AppState::new(conn));
            app.manage(updater::UpdateState::default());
            updater::spawn(app.handle().clone());
            Ok(())
        })
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!())
        .expect("error while running Midas");
}
