mod behavior;
mod branding;
mod commands;
mod db;
mod engine;
mod presets;
mod scoring;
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
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join(branding::APP_DATA_FOLDER);
    fs::create_dir_all(dir.join("backups"))?;
    Ok(dir)
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.set_title(branding::PRODUCT_NAME);
            }
            let data_dir = resolve_data_dir()?;
            let db_path = data_dir.join("data.sqlite3");
            let app_db = AppDb::init(&db_path).map_err(|e| e.to_string())?;
            app.manage(app_db.clone());
            app.manage(commands::DataDir(data_dir.clone()));
            app.manage(Arc::new(AppRuntime {
                db: app_db,
                data_dir: data_dir.clone(),
                remote: AsyncMutex::new(None),
            }));
            let backups = data_dir.join("backups");
            let path = db_path.clone();
            tauri::async_runtime::spawn(async move {
                db::backup::run(path, backups).await;
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_presets,
            commands::create_tournament,
            commands::get_tournament,
            commands::list_tournaments,
            commands::delete_tournament,
            commands::plan_tournament_update,
            commands::update_tournament,
            commands::set_tournament_pipeline,
            commands::get_tournament_pipeline,
            commands::add_player,
            commands::list_players,
            commands::remove_player,
            commands::withdraw_player,
            commands::set_player_pot,
            commands::list_player_preferences,
            commands::set_player_preference,
            commands::remove_player_preference,
            commands::add_team,
            commands::add_team_pair,
            commands::update_team,
            commands::list_teams,
            commands::remove_team,
            commands::withdraw_team,
            commands::substitute_player,
            commands::start_tournament,
            commands::next_round,
            commands::advance_stage,
            commands::check_team_readiness,
            commands::list_matches,
            commands::register_result,
            commands::revert_result,
            commands::assign_table,
            commands::unassign_table,
            commands::start_match,
            commands::restart_tournament,
            commands::export_tournament_csv,
            commands::export_tournament_json,
            commands::manual_backup,
            commands::list_audit_log,
            commands::start_remote_server,
            commands::stop_remote_server,
            commands::get_remote_info,
            commands::set_admin_password,
            commands::has_admin_password,
            commands::create_table,
            commands::list_tables,
            commands::update_table,
            commands::delete_table,
            commands::preview_auto_assign,
            commands::auto_assign_next,
            commands::generate_referee_pin,
            commands::get_table_pin,
            commands::get_table_referee_claim,
            commands::release_table_referee,
            commands::claim_referee,
            commands::release_referee,
            commands::get_referee_context,
            commands::request_referee_start,
            commands::request_referee_result,
            commands::submit_referee_result,
            commands::get_referee_request_status,
            commands::list_referee_requests,
            commands::respond_referee_request,
            commands::heartbeat_admin_presence,
            commands::leave_admin_presence,
            commands::tv_dashboard,
            commands::get_standings,
            commands::apply_penalty,
            commands::promote_to_knockout_cmd,
        ])
        .build(tauri::generate_context!())
        .expect("erro ao construir Mesa Cheia");

    app.run(|handle, event| {
        if let tauri::RunEvent::ExitRequested { .. } = event {
            if let Some(db) = handle.try_state::<AppDb>() {
                if let Ok(conn) = db.conn.lock() {
                    db::checkpoint(&conn);
                }
            }
        }
    });
}
