use crate::server::state::ServerState;
use crate::server::auth;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path as AxumPath, Query, State,
    },
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct AppState {
    pub server: Arc<ServerState>,
    pub db: Arc<Mutex<Connection>>,
    pub data_dir: PathBuf,
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(|| async { "ok" }))
        // public
        .route("/api/presets", get(api_list_presets))
        .route("/api/tournaments", get(api_list_tournaments))
        .route("/api/tournaments/:id", get(api_get_tournament))
        .route("/api/tournaments/:id/matches", get(api_list_matches))
        .route("/api/tournaments/:id/teams", get(api_list_teams))
        .route("/api/tournaments/:id/players", get(api_list_players))
        .route("/api/session/info", get(api_session_info))
        // auth
        .route("/api/auth/login", post(api_login))
        .route("/api/auth/logout", post(api_logout))
        .route("/api/auth/me", get(api_me))
        //table
        .route("/api/matches/:id/assign", post(api_assign_table))
        .route("/api/matches/:id/unassign", post(api_unassign_table))
        .route("/api/matches/:id/start", post(api_start_match))
        .route("/api/tournaments/:id/restart", post(api_restart_tournament))
        .route("/api/teams/:id/remove", post(api_remove_team))
        .route("/api/players/:id/remove", post(api_remove_player))
        // admin
        .route("/api/tournaments/:id/players", post(api_add_player))
        .route("/api/tournaments/:id/team_pairs", post(api_add_team_pair))
        .route("/api/tournaments/:id/start", post(api_start_tournament))
        .route("/api/tournaments/:id/next_round", post(api_next_round))
        .route("/api/tournaments/:id/delete", post(api_delete_tournament))
        .route("/api/matches/:id/result", post(api_register_result))
        .route("/api/matches/:id/revert", post(api_revert_result))
        // ws
        .route("/api/ws", get(ws_handler))
        .fallback(get(crate::server::embedded::static_handler))
        .with_state(state)
}

// ---------- helpers ----------

async fn require_admin(state: &AppState, headers: &HeaderMap) -> Result<(), Response> {
    let token = headers
        .get("x-session")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| StatusCode::UNAUTHORIZED.into_response())?;
    let s = state
        .server
        .validate(token)
        .await
        .ok_or_else(|| StatusCode::UNAUTHORIZED.into_response())?;
    if s.role != "admin" {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    Ok(())
}

fn db_error<E: std::fmt::Display>(e: E) -> Response {
    (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response()
}

// ---------- public ----------

async fn api_list_presets() -> Json<serde_json::Value> {
    let presets = crate::presets::all();
    Json(serde_json::to_value(presets).unwrap_or(serde_json::json!([])))
}

async fn api_list_tournaments(State(s): State<AppState>) -> Result<Json<serde_json::Value>, Response> {
    let conn = s.db.lock().map_err(db_error)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, preset_id, name, mode, status, config_json, created_at, finished_at
             FROM tournaments ORDER BY created_at DESC LIMIT 200",
        )
        .map_err(db_error)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, i64>(0)?,
                "preset_id": r.get::<_, String>(1)?,
                "name": r.get::<_, String>(2)?,
                "mode": r.get::<_, String>(3)?,
                "status": r.get::<_, String>(4)?,
                "config_json": r.get::<_, String>(5)?,
                "created_at": r.get::<_, i64>(6)?,
                "finished_at": r.get::<_, Option<i64>>(7)?,
            }))
        })
        .map_err(db_error)?;
    let v: Vec<_> = rows.filter_map(|r| r.ok()).collect();
    Ok(Json(serde_json::json!(v)))
}

async fn api_get_tournament(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    let conn = s.db.lock().map_err(db_error)?;
    let t = conn
        .query_row(
            "SELECT id, preset_id, name, mode, status, config_json, created_at, finished_at
             FROM tournaments WHERE id = ?1",
            params![id],
            |r| {
                Ok(serde_json::json!({
                    "id": r.get::<_, i64>(0)?,
                    "preset_id": r.get::<_, String>(1)?,
                    "name": r.get::<_, String>(2)?,
                    "mode": r.get::<_, String>(3)?,
                    "status": r.get::<_, String>(4)?,
                    "config_json": r.get::<_, String>(5)?,
                    "created_at": r.get::<_, i64>(6)?,
                    "finished_at": r.get::<_, Option<i64>>(7)?,
                }))
            },
        )
        .optional()
        .map_err(db_error)?;
    match t {
        Some(v) => Ok(Json(v)),
        None => Err(StatusCode::NOT_FOUND.into_response()),
    }
}

async fn api_list_matches(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    let conn = s.db.lock().map_err(db_error)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, tournament_id, round, table_no, team_a_id, team_b_id,
                    score_a, score_b, result_type, status, started_at, finished_at
             FROM matches WHERE tournament_id = ?1 ORDER BY round, table_no",
        )
        .map_err(db_error)?;
    let rows = stmt
        .query_map(params![id], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, i64>(0)?,
                "tournament_id": r.get::<_, i64>(1)?,
                "round": r.get::<_, i64>(2)?,
                "table_no": r.get::<_, i64>(3)?,
                "team_a_id": r.get::<_, i64>(4)?,
                "team_b_id": r.get::<_, Option<i64>>(5)?,
                "score_a": r.get::<_, Option<i64>>(6)?,
                "score_b": r.get::<_, Option<i64>>(7)?,
                "result_type": r.get::<_, Option<String>>(8)?,
                "status": r.get::<_, String>(9)?,
                "started_at": r.get::<_, Option<i64>>(10)?,
                "finished_at": r.get::<_, Option<i64>>(11)?,
            }))
        })
        .map_err(db_error)?;
    let v: Vec<_> = rows.filter_map(|r| r.ok()).collect();
    Ok(Json(serde_json::json!(v)))
}

async fn api_list_teams(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    let conn = s.db.lock().map_err(db_error)?;
    let mut stmt = conn
        .prepare(
            "SELECT t.id, t.tournament_id, t.player_a_id, t.player_b_id, t.round_formed,
                    t.wins, t.losses, t.points_for, t.points_against, pa.name, pb.name
             FROM teams t
             JOIN players pa ON pa.id = t.player_a_id
             LEFT JOIN players pb ON pb.id = t.player_b_id
             WHERE t.tournament_id = ?1
             ORDER BY t.wins DESC, (t.points_for - t.points_against) DESC",
        )
        .map_err(db_error)?;
    let rows = stmt
        .query_map(params![id], |r| {
            Ok(serde_json::json!({
                "team": {
                    "id": r.get::<_, i64>(0)?,
                    "tournament_id": r.get::<_, i64>(1)?,
                    "player_a_id": r.get::<_, i64>(2)?,
                    "player_b_id": r.get::<_, Option<i64>>(3)?,
                    "round_formed": r.get::<_, Option<i64>>(4)?,
                    "wins": r.get::<_, i64>(5)?,
                    "losses": r.get::<_, i64>(6)?,
                    "points_for": r.get::<_, i64>(7)?,
                    "points_against": r.get::<_, i64>(8)?,
                },
                "player_a_name": r.get::<_, String>(9)?,
                "player_b_name": r.get::<_, Option<String>>(10)?,
            }))
        })
        .map_err(db_error)?;
    let v: Vec<_> = rows.filter_map(|r| r.ok()).collect();
    Ok(Json(serde_json::json!(v)))
}

async fn api_list_players(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    let conn = s.db.lock().map_err(db_error)?;
    let mut stmt = conn
        .prepare(
            "SELECT id, tournament_id, name, wins, losses, points_for, points_against
             FROM players WHERE tournament_id = ?1 ORDER BY name",
        )
        .map_err(db_error)?;
    let rows = stmt
        .query_map(params![id], |r| {
            Ok(serde_json::json!({
                "id": r.get::<_, i64>(0)?,
                "tournament_id": r.get::<_, i64>(1)?,
                "name": r.get::<_, String>(2)?,
                "wins": r.get::<_, i64>(3)?,
                "losses": r.get::<_, i64>(4)?,
                "points_for": r.get::<_, i64>(5)?,
                "points_against": r.get::<_, i64>(6)?,
            }))
        })
        .map_err(db_error)?;
    let v: Vec<_> = rows.filter_map(|r| r.ok()).collect();
    Ok(Json(serde_json::json!(v)))
}

async fn api_session_info(State(s): State<AppState>) -> Json<serde_json::Value> {
    let has_pw = auth::has_password(&s.data_dir);
    let ip = local_ip_address::local_ip()
        .map(|i| i.to_string())
        .unwrap_or_else(|_| "127.0.0.1".into());
    Json(serde_json::json!({
        "ip": ip,
        "has_password": has_pw,
    }))
}

// ---------- auth ----------

#[derive(Deserialize)]
struct LoginInput {
    password: String,
}

async fn api_login(
    State(s): State<AppState>,
    Json(input): Json<LoginInput>,
) -> Result<Json<serde_json::Value>, Response> {
    if !auth::verify_password(&s.data_dir, &input.password) {
        return Err((StatusCode::UNAUTHORIZED, "Password incorreta").into_response());
    }
    let token = s.server.create_session().await;
    Ok(Json(serde_json::json!({ "token": token })))
}

async fn api_logout(State(s): State<AppState>, headers: HeaderMap) -> StatusCode {
    if let Some(t) = headers.get("x-session").and_then(|v| v.to_str().ok()) {
        s.server.remove_session(t).await;
    }
    StatusCode::NO_CONTENT
}

async fn api_me(State(s): State<AppState>, headers: HeaderMap) -> Json<serde_json::Value> {
    let role = match headers.get("x-session").and_then(|v| v.to_str().ok()) {
        Some(t) => s.server.validate(t).await.map(|s| s.role),
        None => None,
    }
    .unwrap_or_else(|| "public".into());
    Json(serde_json::json!({ "role": role }))
}

// ---------- admin ----------

#[derive(Deserialize)]
struct AddPlayerInput {
    name: String,
}

async fn api_add_player(
    State(s): State<AppState>,
    headers: HeaderMap,
    AxumPath(tid): AxumPath<i64>,
    Json(input): Json<AddPlayerInput>,
) -> Result<Json<serde_json::Value>, Response> {
    require_admin(&s, &headers).await?;
    let name = input.name.trim();
    if name.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Nome vazio").into_response());
    }
    let conn = s.db.lock().map_err(db_error)?;
    let tx = conn.unchecked_transaction().map_err(db_error)?;
    tx.execute(
        "INSERT INTO players (tournament_id, name) VALUES (?1, ?2)",
        params![tid, name],
    )
    .map_err(db_error)?;
    let id = tx.last_insert_rowid();
    tx.commit().map_err(db_error)?;
    drop(conn);
    s.server.broadcast_refresh(Some(tid));
    Ok(Json(serde_json::json!({
        "id": id,
        "tournament_id": tid,
        "name": name,
        "wins": 0,
        "losses": 0,
        "points_for": 0,
        "points_against": 0,
    })))
}

#[derive(Deserialize)]
struct AddPairInput {
    player_a_name: String,
    player_b_name: String,
}

async fn api_add_team_pair(
    State(s): State<AppState>,
    headers: HeaderMap,
    AxumPath(tid): AxumPath<i64>,
    Json(input): Json<AddPairInput>,
) -> Result<Json<serde_json::Value>, Response> {
    require_admin(&s, &headers).await?;
    let a = input.player_a_name.trim();
    let b = input.player_b_name.trim();
    if a.is_empty() || b.is_empty() || a.eq_ignore_ascii_case(b) {
        return Err((StatusCode::BAD_REQUEST, "Nomes inválidos").into_response());
    }
    let conn = s.db.lock().map_err(db_error)?;
    let tx = conn.unchecked_transaction().map_err(db_error)?;

    tx.execute(
        "INSERT INTO players (tournament_id, name) VALUES (?1, ?2)",
        params![tid, a],
    )
    .map_err(db_error)?;
    let pa = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO players (tournament_id, name) VALUES (?1, ?2)",
        params![tid, b],
    )
    .map_err(db_error)?;
    let pb = tx.last_insert_rowid();
    tx.execute(
        "INSERT INTO teams (tournament_id, player_a_id, player_b_id, round_formed)
         VALUES (?1, ?2, ?3, 1)",
        params![tid, pa, pb],
    )
    .map_err(db_error)?;
    let team_id = tx.last_insert_rowid();
    tx.commit().map_err(db_error)?;
    drop(conn);

    s.server.broadcast_refresh(Some(tid));
    Ok(Json(serde_json::json!({
        "team": {
            "id": team_id,
            "tournament_id": tid,
            "player_a_id": pa,
            "player_b_id": pb,
            "round_formed": 1,
            "wins": 0,
            "losses": 0,
            "points_for": 0,
            "points_against": 0,
        },
        "player_a_name": a,
        "player_b_name": b,
    })))
}

async fn api_start_tournament(
    State(s): State<AppState>,
    headers: HeaderMap,
    AxumPath(tid): AxumPath<i64>,
) -> Result<StatusCode, Response> {
    require_admin(&s, &headers).await?;
    crate::server::engine_bridge::start_tournament(&s.db, tid).map_err(db_error)?;
    s.server.broadcast_refresh(Some(tid));
    Ok(StatusCode::NO_CONTENT)
}

async fn api_next_round(
    State(s): State<AppState>,
    headers: HeaderMap,
    AxumPath(tid): AxumPath<i64>,
) -> Result<StatusCode, Response> {
    require_admin(&s, &headers).await?;
    crate::server::engine_bridge::next_round(&s.db, tid).map_err(db_error)?;
    s.server.broadcast_refresh(Some(tid));
    Ok(StatusCode::NO_CONTENT)
}

async fn api_delete_tournament(
    State(s): State<AppState>,
    headers: HeaderMap,
    AxumPath(tid): AxumPath<i64>,
) -> Result<StatusCode, Response> {
    require_admin(&s, &headers).await?;
    let conn = s.db.lock().map_err(db_error)?;
    let tx = conn.unchecked_transaction().map_err(db_error)?;
    tx.execute("DELETE FROM tournaments WHERE id = ?1", params![tid])
        .map_err(db_error)?;
    tx.commit().map_err(db_error)?;
    drop(conn);
    s.server.broadcast_refresh(None);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ResultInput {
    result_type: String,
    winner: Option<String>,
    score_a: Option<u32>,
    score_b: Option<u32>,
}

async fn api_register_result(
    State(s): State<AppState>,
    headers: HeaderMap,
    AxumPath(mid): AxumPath<i64>,
    Json(input): Json<ResultInput>,
) -> Result<StatusCode, Response> {
    require_admin(&s, &headers).await?;
    crate::server::engine_bridge::register_result(
        &s.db,
        mid,
        &input.result_type,
        input.winner.as_deref(),
        input.score_a,
        input.score_b,
    )
    .map_err(db_error)?;
    s.server.broadcast_refresh(None);
    Ok(StatusCode::NO_CONTENT)
}

async fn api_revert_result(
    State(s): State<AppState>,
    headers: HeaderMap,
    AxumPath(mid): AxumPath<i64>,
) -> Result<StatusCode, Response> {
    require_admin(&s, &headers).await?;
    crate::server::engine_bridge::revert_result(&s.db, mid).map_err(db_error)?;
    s.server.broadcast_refresh(None);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct AssignTableInput {
    table_no: i64,
}

async fn api_assign_table(
    State(s): State<AppState>,
    headers: HeaderMap,
    AxumPath(mid): AxumPath<i64>,
    Json(input): Json<AssignTableInput>,
) -> Result<StatusCode, Response> {
    require_admin(&s, &headers).await?;
    crate::server::engine_bridge::assign_table(&s.db, mid, input.table_no).map_err(db_error)?;
    s.server.broadcast_refresh(None);
    Ok(StatusCode::NO_CONTENT)
}

async fn api_unassign_table(
    State(s): State<AppState>,
    headers: HeaderMap,
    AxumPath(mid): AxumPath<i64>,
) -> Result<StatusCode, Response> {
    require_admin(&s, &headers).await?;
    crate::server::engine_bridge::unassign_table(&s.db, mid).map_err(db_error)?;
    s.server.broadcast_refresh(None);
    Ok(StatusCode::NO_CONTENT)
}

async fn api_start_match(
    State(s): State<AppState>,
    headers: HeaderMap,
    AxumPath(mid): AxumPath<i64>,
) -> Result<StatusCode, Response> {
    require_admin(&s, &headers).await?;
    crate::server::engine_bridge::start_match(&s.db, mid).map_err(db_error)?;
    s.server.broadcast_refresh(None);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct RestartInput {
    #[serde(default)]
    shuffle_seed: bool,
}

async fn api_restart_tournament(
    State(s): State<AppState>,
    headers: HeaderMap,
    AxumPath(tid): AxumPath<i64>,
    Json(input): Json<RestartInput>,
) -> Result<StatusCode, Response> {
    require_admin(&s, &headers).await?;
    crate::server::engine_bridge::restart_tournament(&s.db, tid, input.shuffle_seed)
        .map_err(db_error)?;
    s.server.broadcast_refresh(Some(tid));
    Ok(StatusCode::NO_CONTENT)
}

async fn api_remove_team(
    State(s): State<AppState>,
    headers: HeaderMap,
    AxumPath(team_id): AxumPath<i64>,
) -> Result<StatusCode, Response> {
    require_admin(&s, &headers).await?;
    crate::server::engine_bridge::remove_team(&s.db, team_id).map_err(db_error)?;
    s.server.broadcast_refresh(None);
    Ok(StatusCode::NO_CONTENT)
}

async fn api_remove_player(
    State(s): State<AppState>,
    headers: HeaderMap,
    AxumPath(player_id): AxumPath<i64>,
) -> Result<StatusCode, Response> {
    require_admin(&s, &headers).await?;
    crate::server::engine_bridge::remove_player(&s.db, player_id).map_err(db_error)?;
    s.server.broadcast_refresh(None);
    Ok(StatusCode::NO_CONTENT)
}

// ---------- ws ----------

async fn ws_handler(
    ws: WebSocketUpgrade,
    State(s): State<AppState>,
) -> Response {
    ws.on_upgrade(move |socket| handle_ws(socket, s))
}

async fn handle_ws(mut socket: WebSocket, s: AppState) {
    let mut rx = s.server.events.subscribe();
    let mut shutdown_rx = s.server.shutdown.subscribe();

    loop {
        tokio::select! {
            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
            evt = rx.recv() => {
                if let Ok(e) = evt {
                    if let Ok(json) = serde_json::to_string(&e) {
                        if socket.send(Message::Text(json.into())).await.is_err() {
                            break;
                        }
                    }
                }
            }
            _ = shutdown_rx.recv() => {
                let _ = socket.send(Message::Close(None)).await;
                break;
            }
        }
    }
}

// keep Query import used (avoids unused warning if we remove it later)
#[allow(dead_code)]
fn _unused(_: Option<Query<()>>) {}