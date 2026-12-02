mod accounts;
mod adapters;
mod assets;
mod bank;
mod benchmarks;
mod catalog;
mod categories;
mod commands;
mod contracts;
mod db;
mod depot_import;
mod detect;
mod error;
mod fints;
mod i18n;
mod import;
mod lock;
mod matching;
mod mcp;
mod mcp_setup;
mod migrations;
mod names;
mod networth;
mod quotes;
mod refunds;
mod reserve;
mod review;
mod rules;
mod schedule;
mod secrets;
mod settings;
mod sync;
mod transactions;
mod transfers;
mod updater;
mod util;
mod wealthfolio;

use tauri::Manager;

pub fn run_mcp() {
    if let Err(e) = mcp::serve_stdio() {
        eprintln!("[mcp] {e}");
        std::process::exit(1);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_biometric::init());
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    builder
        .setup(|app| {
            let dir = sync::data_dir(app.handle())?;
            std::fs::create_dir_all(&dir)?;
            let conn = db::open(&dir.join("midas.db"))?;
            i18n::set_language(&settings::get_settings(&conn)?.language);
            app.manage(db::AppState::new(conn));
            app.manage(updater::UpdateState::default());
            app.manage(fints::Runs::default());
            updater::spawn(app.handle().clone());
            Ok(())
        })
        .invoke_handler(commands::handler())
        .build(tauri::generate_context!())
        .expect("error while running Midas")
        .run(|app, event| {
            #[cfg(desktop)]
            if let tauri::RunEvent::ExitRequested {
                api, code: None, ..
            } = &event
            {
                let state = app.state::<db::AppState>();
                let Ok(dir) = sync::data_dir(app) else { return };
                if sync::has_changes(&state, &dir) {
                    api.prevent_exit();
                    let app = app.clone();
                    std::thread::spawn(move || {
                        let _ = sync::run(&app.state::<db::AppState>(), &dir, sync::Mode::Auto);
                        app.exit(0);
                    });
                }
            }
            #[cfg(mobile)]
            if let tauri::RunEvent::WindowEvent { event, .. } = &event {
                lock::on_window_event(app, event);
            }
        });
}
