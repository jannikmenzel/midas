mod accounts;
mod assets;
mod categories;
mod commands;
mod contracts;
mod db;
mod detect;
mod error;
mod i18n;
mod import;
mod networth;
mod quotes;
mod rules;
mod schedule;
mod settings;
mod transactions;
mod util;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let conn = db::open(&dir.join("midas.db"))?;
            i18n::set_language(&settings::get_settings(&conn)?.language);
            app.manage(db::AppState::new(conn));
            Ok(())
        })
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!())
        .expect("error while running Midas");
}
