mod branding;
mod commands;
mod db;
mod engine;
mod presets;
mod server;

use db::AppDb;
use server::RunningServer;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::Manager;
use tokio::sync::Mutex as AsyncMutex;

pub struct AppRuntime {
    pub db: AppDb,
    pub data_dir: PathBuf,
    pub remote: AsyncMutex<Option<RunningServer>>,
}

fn resolve_data_dir() -> Result<PathBuf, std::io::Error> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let app_dir = base.join(branding::APP_DATA_FOLDER);
    let backups = app_dir.join("backups");
    fs::create_dir_all(&backups)?;
    Ok(app_dir)
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_title(branding::PRODUCT_NAME);
            }

            let data_dir = resolve_data_dir()?;
            let db_path = data_dir.join("data.sqlite3");
            let app_db = AppDb::init(&db_path).map_err(|e| e.to_string())?;

            app.manage(app_db.clone());
            app.manage(commands::DataDir(data_dir.clone()));

            let remote = Arc::new(AppRuntime {
                db: app_db,
                data_dir: data_dir.clone(),
                remote: AsyncMutex::new(None),
            });
            app.manage(remote);

            let backup_dir = data_dir.join("backups");
            let db_path_clone = db_path.clone();
            tauri::async_runtime::spawn(async move {
                db::backup::run(db_path_clone, backup_dir).await;
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_presets,
            commands::create_tournament,
            commands::get_tournament,
            commands::list_tournaments,
            commands::delete_tournament,
            commands::add_player,
            commands::add_team_pair,
            commands::revert_result,
            commands::list_players,
            commands::start_tournament,
            commands::register_result,
            commands::next_round,
            commands::list_matches,
            commands::list_teams,
            commands::assign_table,
            commands::unassign_table,
            commands::start_match,
            commands::start_remote_server,
            commands::stop_remote_server,
            commands::get_remote_info,
            commands::set_admin_password,
            commands::has_admin_password,
            commands::restart_tournament,
            commands::remove_team,
            commands::remove_player,
        ])
        .build(tauri::generate_context!())
        .expect("erro ao construir Mesa Cheia");

    app.run(|app_handle, event| {
        // Fecho gracioso: força o WAL a ser aplicado ao ficheiro principal.
        // Previne que a app feche com WAL grande (recupera no arranque, mas mais limpo assim).
        if let tauri::RunEvent::ExitRequested { .. } = event {
            if let Some(db) = app_handle.try_state::<AppDb>() {
                if let Ok(conn) = db.conn.lock() {
                    db::checkpoint(&conn);
                    eprintln!("[db] WAL checkpointed on exit");
                }
            }
        }
    });
}