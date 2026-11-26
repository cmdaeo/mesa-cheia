use crate::commands as cmd;
use crate::db::DbError;
use crate::server::auth;
use crate::server::state::ServerState;
use axum::{
    extract::{connect_info::ConnectInfo, ws::{Message, WebSocket, WebSocketUpgrade}, Path as AxumPath, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use rusqlite::Connection;
use serde::Deserialize;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct LoginLimiter { attempts: Mutex<HashMap<IpAddr, Vec<Instant>>> }
impl LoginLimiter {
    pub fn new() -> Self { Self { attempts: Mutex::new(HashMap::new()) } }
    pub fn check(&self, ip: IpAddr) -> Result<(), u64> {
        let mut map = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let window = Duration::from_secs(300);
        let e = map.entry(ip).or_default();
        e.retain(|t| now.duration_since(*t) < window);
        if e.len() >= 5 {
            let oldest = e.iter().min().copied().unwrap_or(now);
            return Err(window.saturating_sub(now.duration_since(oldest)).as_secs().max(1));
        }
        e.push(now);
        Ok(())
    }
}
impl Default for LoginLimiter { fn default() -> Self { Self::new() } }

#[derive(Clone)]
pub struct AppState {
    pub server: Arc<ServerState>,
    pub db: Arc<Mutex<Connection>>,
    pub data_dir: PathBuf,
    pub login_limiter: Arc<LoginLimiter>,
    pub secure_cookies: bool,
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/presets", get(api_presets))
        .route("/api/tournaments", get(api_tournaments))
        .route("/api/tournaments/:id", get(api_tournament))
        .route("/api/tournaments/:id/matches", get(api_matches))
        .route("/api/tournaments/:id/teams", get(api_teams).post(api_add_team))
        .route("/api/tournaments/:id/players", get(api_players).post(api_add_player))
        .route("/api/tournaments/:id/team_pairs", post(api_add_team))
        .route("/api/tournaments/:id/plan", post(api_plan))
        .route("/api/tournaments/:id/update", post(api_update))
        .route("/api/tournaments/:id/start", post(api_start))
        .route("/api/tournaments/:id/next_round", post(api_next_round))
        .route("/api/tournaments/:id/restart", post(api_restart))
        .route("/api/tournaments/:id/delete", post(api_delete))
        .route("/api/tournaments/:id/export.csv", get(api_csv))
        .route("/api/tournaments/:id/export.json", get(api_json))
        .route("/api/teams/:id/update", post(api_update_team))
        .route("/api/teams/:id/remove", post(api_remove_team))
        .route("/api/players/:id/remove", post(api_remove_player))
        .route("/api/matches/:id/assign", post(api_assign))
        .route("/api/matches/:id/unassign", post(api_unassign))
        .route("/api/matches/:id/start", post(api_start_match))
        .route("/api/matches/:id/result", post(api_result))
        .route("/api/matches/:id/revert", post(api_revert))
        .route("/api/audit", get(api_audit))
        .route("/api/backup", post(api_backup))
        .route("/api/session/info", get(api_session))
        .route("/api/auth/login", post(api_login))
        .route("/api/auth/logout", post(api_logout))
        .route("/api/auth/me", get(api_me))
        .route("/api/ws", get(ws_handler))
        .fallback(get(crate::server::embedded::static_handler))
        .with_state(state)
}

const COOKIE: &str = "mc_session";

fn token(headers: &HeaderMap) -> Option<String> {
    if let Some(v) = headers.get("x-session").and_then(|v| v.to_str().ok()) {
        if !v.is_empty() { return Some(v.to_string()); }
    }
    let raw = headers.get(header::COOKIE).and_then(|v| v.to_str().ok())?;
    for part in raw.split(';') {
        if let Some(v) = part.trim().strip_prefix(&format!("{}=", COOKIE)) {
            if !v.is_empty() { return Some(v.to_string()); }
        }
    }
    None
}
fn set_cookie(t: &str, secure: bool) -> String {
    let mut c = format!("{}={}; HttpOnly; SameSite=Strict; Path=/; Max-Age=43200", COOKIE, t);
    if secure { c.push_str("; Secure"); }
    c
}
fn clear_cookie(secure: bool) -> String {
    let mut c = format!("{}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0", COOKIE);
    if secure { c.push_str("; Secure"); }
    c
}
async fn admin(s: &AppState, h: &HeaderMap) -> Result<(), Response> {
    let t = token(h).ok_or_else(|| StatusCode::UNAUTHORIZED.into_response())?;
    let sess = s.server.validate(&t).await.ok_or_else(|| StatusCode::UNAUTHORIZED.into_response())?;
    if sess.role != "admin" { return Err(StatusCode::FORBIDDEN.into_response()); }
    Ok(())
}
fn cerr(e: DbError) -> Response {
    match e {
        DbError::NotFound => (StatusCode::NOT_FOUND, "Não encontrado").into_response(),
        DbError::Validation(m) => (StatusCode::BAD_REQUEST, m).into_response(),
        o => (StatusCode::INTERNAL_SERVER_ERROR, o.to_string()).into_response(),
    }
}
fn lerr<E: std::fmt::Display>(e: E) -> Response { (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response() }
fn ok<T: serde::Serialize>(v: T) -> Result<Json<serde_json::Value>, Response> {
    Ok(Json(serde_json::to_value(v).unwrap_or_default()))
}
fn field<'a>(v: &'a serde_json::Value, k: &str) -> Result<&'a str, Response> {
    v.get(k).and_then(|x| x.as_str()).ok_or_else(|| (StatusCode::BAD_REQUEST, format!("{} obrigatório", k)).into_response())
}

async fn api_presets() -> Json<serde_json::Value> { Json(serde_json::to_value(crate::presets::all()).unwrap_or(serde_json::json!([]))) }

async fn api_tournaments(State(s): State<AppState>) -> Result<Json<serde_json::Value>, Response> {
    let c = s.db.lock().map_err(lerr)?; ok(cmd::list_tournaments_impl(&c).map_err(cerr)?)
}
async fn api_tournament(State(s): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<serde_json::Value>, Response> {
    let c = s.db.lock().map_err(lerr)?; ok(cmd::get_tournament_impl(&c, id).map_err(cerr)?)
}
async fn api_matches(State(s): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<serde_json::Value>, Response> {
    let c = s.db.lock().map_err(lerr)?; ok(cmd::list_matches_impl(&c, id).map_err(cerr)?)
}
async fn api_teams(State(s): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<serde_json::Value>, Response> {
    let c = s.db.lock().map_err(lerr)?; ok(cmd::list_teams_impl(&c, id).map_err(cerr)?)
}
async fn api_players(State(s): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Json<serde_json::Value>, Response> {
    let c = s.db.lock().map_err(lerr)?; ok(cmd::load_players(&c, id).map_err(cerr)?)
}
async fn api_csv(State(s): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Response, Response> {
    let c = s.db.lock().map_err(lerr)?;
    Ok(([(header::CONTENT_TYPE, "text/csv; charset=utf-8")], cmd::export_tournament_csv_impl(&c, id).map_err(cerr)?).into_response())
}
async fn api_json(State(s): State<AppState>, AxumPath(id): AxumPath<i64>) -> Result<Response, Response> {
    let c = s.db.lock().map_err(lerr)?;
    Ok(([(header::CONTENT_TYPE, "application/json; charset=utf-8")], cmd::export_tournament_json_impl(&c, id).map_err(cerr)?).into_response())
}

#[derive(Deserialize)] struct AuditQ { limit: Option<i64> }
async fn api_audit(State(s): State<AppState>, h: HeaderMap, Query(q): Query<AuditQ>) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let c = s.db.lock().map_err(lerr)?; ok(cmd::list_audit_log_impl(&c, q.limit).map_err(cerr)?)
}
async fn api_backup(State(s): State<AppState>, h: HeaderMap) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let p = cmd::manual_backup_impl(&s.data_dir).map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e).into_response())?;
    Ok(Json(serde_json::json!({ "path": p })))
}
async fn api_session(State(s): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "ip": local_ip_address::local_ip().map(|i| i.to_string()).unwrap_or_else(|_| "127.0.0.1".into()),
        "has_password": auth::has_password(&s.data_dir),
    }))
}

#[derive(Deserialize)] struct Login { password: String }
async fn api_login(State(s): State<AppState>, ConnectInfo(a): ConnectInfo<SocketAddr>, Json(i): Json<Login>) -> Response {
    if let Err(sec) = s.login_limiter.check(a.ip()) {
        return (StatusCode::TOO_MANY_REQUESTS, format!("Demasiadas tentativas. Tenta em {}s.", sec)).into_response();
    }
    if !auth::verify_password(&s.data_dir, &i.password) {
        return (StatusCode::UNAUTHORIZED, "Password incorreta").into_response();
    }
    let t = s.server.create_session().await;
    ([(header::SET_COOKIE, set_cookie(&t, s.secure_cookies))], Json(serde_json::json!({ "token": t, "ok": true }))).into_response()
}
async fn api_logout(State(s): State<AppState>, h: HeaderMap) -> Response {
    if let Some(t) = token(&h) { s.server.remove_session(&t).await; }
    ([(header::SET_COOKIE, clear_cookie(s.secure_cookies))], StatusCode::NO_CONTENT).into_response()
}
async fn api_me(State(s): State<AppState>, h: HeaderMap) -> Json<serde_json::Value> {
    let role = match token(&h) { Some(t) => s.server.validate(&t).await.map(|x| x.role), None => None }
        .unwrap_or_else(|| "public".into());
    Json(serde_json::json!({ "role": role }))
}

async fn api_add_player(State(s): State<AppState>, h: HeaderMap, AxumPath(tid): AxumPath<i64>, Json(v): Json<serde_json::Value>)
    -> Result<Json<serde_json::Value>, Response>
{
    admin(&s, &h).await?;
    let name = field(&v, "name")?.to_string();
    let c = s.db.lock().map_err(lerr)?;
    let p = cmd::add_player_impl(&c, tid, name).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(Some(tid)); ok(p)
}

async fn api_add_team(State(s): State<AppState>, h: HeaderMap, AxumPath(tid): AxumPath<i64>, Json(v): Json<serde_json::Value>)
    -> Result<Json<serde_json::Value>, Response>
{
    admin(&s, &h).await?;
    let names: Vec<String> = if let Some(a) = v.get("player_names").and_then(|x| x.as_array()) {
        a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()
    } else {
        vec![field(&v, "player_a_name")?.to_string(), field(&v, "player_b_name")?.to_string()]
    };
    let label = v.get("team_name").and_then(|x| x.as_str()).map(|s| s.to_string());
    let c = s.db.lock().map_err(lerr)?;
    let t = cmd::add_team_impl(&c, tid, names, label).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(Some(tid)); ok(t)
}

async fn api_update_team(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>, Json(v): Json<serde_json::Value>)
    -> Result<Json<serde_json::Value>, Response>
{
    admin(&s, &h).await?;
    let name = v.get("name").and_then(|x| x.as_str()).map(|s| s.to_string());
    let names = v.get("player_names").and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect::<Vec<String>>());
    let c = s.db.lock().map_err(lerr)?;
    let t = cmd::update_team_impl(&c, id, name, names).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(None); ok(t)
}

#[derive(Deserialize)] struct UpdateBody { patch: cmd::TournamentPatch, #[serde(default)] reset: Option<String> }
async fn api_plan(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>, Json(v): Json<serde_json::Value>)
    -> Result<Json<serde_json::Value>, Response>
{
    admin(&s, &h).await?;
    let patch: cmd::TournamentPatch = serde_json::from_value(v.get("patch").cloned().unwrap_or(serde_json::json!({})))
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()).into_response())?;
    let c = s.db.lock().map_err(lerr)?;
    ok(cmd::plan_tournament_update_impl(&c, id, &patch).map_err(cerr)?)
}
async fn api_update(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>, Json(b): Json<UpdateBody>)
    -> Result<Json<serde_json::Value>, Response>
{
    admin(&s, &h).await?;
    let c = s.db.lock().map_err(lerr)?;
    let t = cmd::update_tournament_impl(&c, id, b.patch, b.reset).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(Some(id)); ok(t)
}

async fn api_start(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let c = s.db.lock().map_err(lerr)?;
    let m = cmd::start_tournament_impl(&c, id).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(Some(id)); ok(m)
}
async fn api_next_round(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let c = s.db.lock().map_err(lerr)?;
    let m = cmd::next_round_impl(&c, id).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(Some(id)); ok(m)
}
async fn api_restart(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>, Json(v): Json<serde_json::Value>)
    -> Result<Json<serde_json::Value>, Response>
{
    admin(&s, &h).await?;
    let shuffle = v.get("shuffle_seed").and_then(|x| x.as_bool()).unwrap_or(false);
    let c = s.db.lock().map_err(lerr)?;
    cmd::restart_tournament_impl(&c, id, shuffle).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(Some(id)); Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_delete(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let c = s.db.lock().map_err(lerr)?;
    cmd::delete_tournament_impl(&c, id).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(None); Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_remove_team(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let c = s.db.lock().map_err(lerr)?;
    cmd::remove_team_impl(&c, id).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(None); Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_remove_player(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let c = s.db.lock().map_err(lerr)?;
    cmd::remove_player_impl(&c, id).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(None); Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_assign(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>, Json(v): Json<serde_json::Value>)
    -> Result<Json<serde_json::Value>, Response>
{
    admin(&s, &h).await?;
    let table = v.get("table_no").and_then(|x| x.as_i64())
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "table_no obrigatório").into_response())?;
    let c = s.db.lock().map_err(lerr)?;
    cmd::assign_table_impl(&c, id, table).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(None); Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_unassign(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let c = s.db.lock().map_err(lerr)?;
    cmd::unassign_table_impl(&c, id).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(None); Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_start_match(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let c = s.db.lock().map_err(lerr)?;
    cmd::start_match_impl(&c, id).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(None); Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_result(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>, Json(v): Json<serde_json::Value>)
    -> Result<Json<serde_json::Value>, Response>
{
    admin(&s, &h).await?;
    let input = cmd::RegisterResultInput {
        match_id: id,
        result_type: field(&v, "result_type")?.to_string(),
        winner: v.get("winner").and_then(|x| x.as_str()).map(|s| s.to_string()),
        score_a: v.get("score_a").and_then(|x| x.as_u64()).map(|x| x as u32),
        score_b: v.get("score_b").and_then(|x| x.as_u64()).map(|x| x as u32),
    };
    let c = s.db.lock().map_err(lerr)?;
    cmd::register_result_impl(&c, input).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(None); Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_revert(State(s): State<AppState>, h: HeaderMap, AxumPath(id): AxumPath<i64>) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let c = s.db.lock().map_err(lerr)?;
    cmd::revert_result_impl(&c, id).map_err(cerr)?;
    drop(c); s.server.broadcast_refresh(None); Ok(Json(serde_json::json!({ "ok": true })))
}

async fn ws_handler(State(s): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |sock| handle_ws(sock, s))
}
async fn handle_ws(mut sock: WebSocket, state: AppState) {
    let mut rx = state.server.subscribe_events();
    let _ = sock.send(Message::Text(serde_json::json!({ "type": "hello" }).to_string().into())).await;
    loop {
        tokio::select! {
            ev = rx.recv() => match ev {
                Ok(e) => {
                    let Ok(j) = serde_json::to_string(&e) else { continue };
                    if sock.send(Message::Text(j.into())).await.is_err() { break; }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            },
            inc = sock.recv() => match inc {
                Some(Ok(Message::Text(t))) => {
                    if t.contains("ping") && sock.send(Message::Text(serde_json::json!({ "type": "pong" }).to_string().into())).await.is_err() { break; }
                }
                Some(Ok(Message::Ping(p))) => { if sock.send(Message::Pong(p)).await.is_err() { break; } }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                _ => {}
            }
        }
    }
}