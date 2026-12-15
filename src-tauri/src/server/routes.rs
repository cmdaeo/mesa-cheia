use crate::commands::{
    self as cmd, ApplyPenaltyInput, CreateTableInput, CreateTournamentInput, PromoteToKnockoutInput,
    RefereeSubmitInput, RegisterResultInput, TournamentPatch, UpdateTableInput,
};
use crate::db::DbError;
use crate::engine::{PriorityCriterion, StageConfig};
use crate::server::{
    auth, embedded,
    state::{ServerEvent, ServerState},
};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, Path, Query, State,
    },
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
    Json, Router,
};
use rusqlite::Connection;
use serde::Deserialize;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const COOKIE: &str = "mc_session";

pub struct LoginLimiter {
    attempts: Mutex<HashMap<IpAddr, Vec<Instant>>>,
}

impl LoginLimiter {
    pub fn new() -> Self {
        Self {
            attempts: Mutex::new(HashMap::new()),
        }
    }

    pub fn check_and_record(&self, ip: IpAddr) -> Result<(), u64> {
        let now = Instant::now();
        let window = Duration::from_secs(300);
        let mut map = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        let list = map.entry(ip).or_default();
        list.retain(|t| now.duration_since(*t) < window);
        if list.len() >= 5 {
            let oldest = list[0];
            let wait = (window - now.duration_since(oldest)).as_secs().max(1);
            return Err(wait);
        }
        list.push(now);
        Ok(())
    }
}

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
        .route("/api/health", get(health))
        .route("/api/presets", get(api_presets))
        .route("/api/session/info", get(api_session_info))
        .route("/api/auth/me", get(api_me))
        .route("/api/auth/login", post(api_login))
        .route("/api/auth/logout", post(api_logout))
        .route("/api/auth/password", post(api_set_password))
        .route("/api/tournaments", get(api_tournaments).post(api_create_tournament))
        .route("/api/tournaments/:id", get(api_tournament).patch(api_update_tournament).delete(api_delete_tournament))
        .route("/api/tournaments/:id/update", post(api_update_tournament_post))
        .route("/api/tournaments/:id/delete", post(api_delete_tournament))
        .route("/api/tournaments/:id/plan", post(api_plan_update))
        .route("/api/tournaments/:id/start", post(api_start))
        .route("/api/tournaments/:id/next-round", post(api_next_round))
        .route("/api/tournaments/:id/next_round", post(api_next_round))
        .route("/api/tournaments/:id/restart", post(api_restart))
        .route("/api/tournaments/:id/players", get(api_players).post(api_add_player))
        .route("/api/players/:id", delete(api_remove_player))
        .route("/api/players/:id/remove", post(api_remove_player))
        .route("/api/players/:id/withdraw", post(api_withdraw_player))
        .route("/api/players/:id/pot", post(api_set_player_pot))
        .route("/api/tournaments/:id/preferences", get(api_list_preferences))
        .route("/api/players/:id/preferences", post(api_set_preference).delete(api_remove_preference))
        .route("/api/tournaments/:id/teams", get(api_teams).post(api_add_team))
        .route("/api/tournaments/:id/team_pairs", post(api_add_team))
        .route("/api/teams/:id", delete(api_remove_team).patch(api_update_team))
        .route("/api/teams/:id/update", post(api_update_team))
        .route("/api/teams/:id/remove", post(api_remove_team))
        .route("/api/teams/:id/withdraw", post(api_withdraw_team))
        .route("/api/teams/:id/substitute", post(api_substitute_player))
        .route("/api/teams/:id/readiness", post(api_check_readiness_post))
        .route("/api/tournaments/:id/matches", get(api_matches))
        .route("/api/matches/:id/result", post(api_register_result))
        .route("/api/matches/:id/revert", post(api_revert_result))
        .route("/api/matches/:id/table", post(api_assign_table).delete(api_unassign_table))
        .route("/api/matches/:id/assign", post(api_assign_table))
        .route("/api/matches/:id/unassign", post(api_unassign_table))
        .route("/api/matches/:id/start", post(api_start_match))
        .route("/api/tournaments/:id/tables", get(api_list_tables).post(api_create_table))
        .route("/api/tables/:id", axum::routing::patch(api_update_table).put(api_update_table).delete(api_delete_table))
        .route("/api/tables/:id/pin", get(api_get_pin).post(api_generate_pin))
        .route("/api/tables/:id/referee_claim", get(api_get_table_claim))
        .route("/api/tables/:id/referee_release", post(api_release_table_claim))
        .route("/api/referee/claim", post(api_referee_claim))
        .route("/api/referee/release", post(api_referee_release))
        .route("/api/tournaments/:id/auto-assign", post(api_auto_assign))
        .route("/api/tournaments/:id/auto_assign", post(api_auto_assign))
        .route("/api/tournaments/:id/auto-assign/preview", post(api_preview_auto_assign))
        .route("/api/tournaments/:id/auto_assign/preview", post(api_preview_auto_assign))
        .route("/api/referee/context", get(api_referee_context))
        .route("/api/referee/request_status", get(api_referee_request_status))
        .route("/api/referee/request_start", post(api_referee_request_start))
        .route("/api/referee/request_result", post(api_referee_request_result))
        .route("/api/referee/submit", post(api_referee_submit))
        .route("/api/admin/presence", post(api_admin_presence_heartbeat).delete(api_admin_presence_leave))
        .route("/api/referee_requests", get(api_list_referee_requests))
        .route("/api/referee_requests/:id/respond", post(api_respond_referee_request))
        .route("/api/tournaments/:id/tv", get(api_tv_dashboard))
        .route("/api/tv/:id", get(api_tv_dashboard))
        .route("/api/tournaments/:id/tv/ws", get(api_tv_ws))
        .route("/api/tv/:id/ws", get(api_tv_ws))
        .route("/api/tournaments/:id/standings", get(api_standings))
        .route("/api/tournaments/:id/penalties", post(api_apply_penalty))
        .route("/api/penalties", post(api_apply_penalty_body))
        .route("/api/tournaments/:id/promote", post(api_promote_to_knockout))
        .route("/api/tournaments/:id/promote_knockout", post(api_promote_to_knockout))
        .route("/api/tournaments/promote_knockout", post(api_promote_to_knockout_body))
        .route("/api/tournaments/:id/pipeline", get(api_get_pipeline).put(api_set_pipeline).post(api_set_pipeline))
        .route("/api/tournaments/:id/stages/:stage_index/advance", post(api_advance_stage))
        .route("/api/tournaments/:id/advance_stage", post(api_advance_stage_body))
        .route("/api/stages/:stage_id/teams/:team_id/readiness", get(api_check_readiness))
        .route("/api/tournaments/:id/export/csv", get(api_export_csv))
        .route("/api/tournaments/:id/export.csv", get(api_export_csv))
        .route("/api/tournaments/:id/export/json", get(api_export_json))
        .route("/api/tournaments/:id/export.json", get(api_export_json))
        .route("/api/audit", get(api_audit))
        .route("/api/backup", post(api_backup))
        .route("/api/ws", get(api_ws))
        .fallback(embedded::static_handler)
        .with_state(state)
}

fn cerr(e: DbError) -> Response {
    match e {
        DbError::NotFound => (StatusCode::NOT_FOUND, "Não encontrado".to_string()).into_response(),
        DbError::Validation(m) => (StatusCode::BAD_REQUEST, m).into_response(),
        DbError::Unauthorized(m) => (StatusCode::UNAUTHORIZED, m).into_response(),
        DbError::InvalidPin => (StatusCode::UNAUTHORIZED, "PIN inválido ou expirado".to_string()).into_response(),
        DbError::Conflict(m) => (StatusCode::CONFLICT, m).into_response(),
        other => (StatusCode::INTERNAL_SERVER_ERROR, other.to_string()).into_response(),
    }
}

fn token(h: &HeaderMap) -> Option<String> {
    if let Some(t) = h.get("x-session").and_then(|v| v.to_str().ok()).map(str::trim).filter(|s| !s.is_empty()) {
        return Some(t.to_string());
    }
    if let Some(auth_hdr) = h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(bearer) = auth_hdr.trim().strip_prefix("Bearer ") {
            let trimmed = bearer.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    h.get(header::COOKIE)?.to_str().ok()?.split(';').find_map(|p| {
        let kv = p.trim();
        kv.strip_prefix(&format!("{}=", COOKIE)).filter(|v| !v.is_empty()).map(str::to_string)
    })
}

async fn admin(s: &AppState, h: &HeaderMap) -> Result<(), Response> {
    if !auth::has_password(&s.data_dir) {
        return Ok(());
    }
    let t = token(h).ok_or_else(|| (StatusCode::UNAUTHORIZED, "Sessão de administrador necessária.").into_response())?;
    s.server.validate(&t).await.ok_or_else(|| (StatusCode::UNAUTHORIZED, "Sessão expirada.").into_response())?;
    Ok(())
}

async fn health() -> &'static str { "ok" }
async fn api_presets() -> Json<Vec<crate::presets::Preset>> { Json(crate::presets::all()) }

#[derive(serde::Serialize)]
struct SessionInfo {
    ip: String,
    has_password: bool,
}

async fn api_session_info(State(s): State<AppState>) -> Json<SessionInfo> {
    let ip = local_ip_address::local_ip()
        .map(|i| i.to_string())
        .unwrap_or_else(|_| "127.0.0.1".into());
    Json(SessionInfo {
        ip,
        has_password: auth::has_password(&s.data_dir),
    })
}

async fn api_me(State(s): State<AppState>, h: HeaderMap) -> Json<serde_json::Value> {
    if !auth::has_password(&s.data_dir) {
        return Json(serde_json::json!({ "role": "admin" }));
    }
    let role = match token(&h) {
        Some(t) => s.server.validate(&t).await.map(|x| x.role).unwrap_or_else(|| "public".into()),
        None => "public".into(),
    };
    Json(serde_json::json!({ "role": role }))
}

#[derive(Deserialize)] struct LoginIn { password: String }

async fn api_login(
    State(s): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(b): Json<LoginIn>,
) -> Response {
    if let Err(wait) = s.login_limiter.check_and_record(addr.ip()) {
        return (StatusCode::TOO_MANY_REQUESTS, format!("Demasiadas tentativas. Tenta em {}s.", wait)).into_response();
    }
    if !auth::has_password(&s.data_dir) || !auth::verify_password(&s.data_dir, &b.password) {
        return (StatusCode::UNAUTHORIZED, "Password incorreta").into_response();
    }
    let t = s.server.create_session().await;
    let secure = if s.secure_cookies { "; Secure" } else { "" };
    let cookie = format!("{}={}; HttpOnly; SameSite=Lax; Path=/; Max-Age=43200{}", COOKIE, t, secure);
    let mut r = Json(serde_json::json!({ "token": t, "ok": true })).into_response();
    if let Ok(v) = HeaderValue::from_str(&cookie) { r.headers_mut().insert(header::SET_COOKIE, v); }
    r
}

async fn api_logout(State(s): State<AppState>, h: HeaderMap) -> Response {
    if let Some(t) = token(&h) { s.server.remove_session(&t).await; }
    let mut r = StatusCode::NO_CONTENT.into_response();
    if let Ok(v) = HeaderValue::from_str(&format!("{}=; HttpOnly; Path=/; Max-Age=0", COOKIE)) {
        r.headers_mut().insert(header::SET_COOKIE, v);
    }
    r
}

#[derive(Deserialize)] struct SetPasswordIn { password: String }

async fn api_set_password(State(s): State<AppState>, h: HeaderMap, Json(b): Json<SetPasswordIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    let trimmed = b.password.trim();
    if trimmed.is_empty() {
        if let Err(e) = auth::clear_password(&s.data_dir) {
            return (StatusCode::INTERNAL_SERVER_ERROR, e).into_response();
        }
        s.server.clear_sessions().await;
        let mut r = Json(serde_json::json!({ "ok": true, "has_password": false })).into_response();
        if let Ok(v) = HeaderValue::from_str(&format!("{}=; HttpOnly; Path=/; Max-Age=0", COOKIE)) {
            r.headers_mut().insert(header::SET_COOKIE, v);
        }
        return r;
    }
    if let Err(e) = auth::set_password(&s.data_dir, &b.password) {
        return (StatusCode::BAD_REQUEST, e).into_response();
    }
    s.server.clear_sessions().await;
    let t = s.server.create_session().await;
    let secure = if s.secure_cookies { "; Secure" } else { "" };
    let cookie = format!("{}={}; HttpOnly; SameSite=Lax; Path=/; Max-Age=43200{}", COOKIE, t, secure);
    let mut r = Json(serde_json::json!({ "ok": true, "has_password": true, "token": t })).into_response();
    if let Ok(v) = HeaderValue::from_str(&cookie) { r.headers_mut().insert(header::SET_COOKIE, v); }
    r
}

fn db_read<F, R>(s: &AppState, f: F) -> Result<Json<R>, Response>
where F: FnOnce(&Connection) -> Result<R, DbError> {
    let c = s.db.lock().map_err(|_| cerr(DbError::LockPoisoned))?;
    f(&c).map(Json).map_err(cerr)
}

fn db_write<F, R>(s: &AppState, tid: Option<i64>, f: F) -> Result<Json<R>, Response>
where F: FnOnce(&mut Connection) -> Result<R, DbError> {
    let mut c = s.db.lock().map_err(|_| cerr(DbError::LockPoisoned))?;
    let res = f(&mut c).map_err(cerr)?;
    s.server.broadcast_refresh(tid);
    Ok(Json(res))
}

async fn api_tournaments(State(s): State<AppState>) -> Response { db_read(&s, cmd::list_tournaments_impl).into_response() }
async fn api_tournament(State(s): State<AppState>, Path(id): Path<i64>) -> Response { db_read(&s, |c| cmd::get_tournament_impl(c, id)).into_response() }

async fn api_create_tournament(State(s): State<AppState>, h: HeaderMap, Json(b): Json<CreateTournamentInput>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::create_tournament_impl(c, b)).into_response()
}

#[derive(Deserialize)] struct ResetQuery { #[serde(default)] reset: Option<String> }

#[derive(Deserialize)]
#[serde(untagged)]
enum PlanPatchIn {
    Wrapped { patch: TournamentPatch },
    Direct(TournamentPatch),
}

#[derive(Deserialize)]
struct UpdateBodyIn {
    #[serde(default)] patch: Option<TournamentPatch>,
    #[serde(default)] reset: Option<String>,
    #[serde(flatten)] direct: TournamentPatch,
}

async fn api_plan_update(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<PlanPatchIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    let p = match b {
        PlanPatchIn::Wrapped { patch } => patch,
        PlanPatchIn::Direct(patch) => patch,
    };
    db_read(&s, |c| cmd::plan_tournament_update_impl(c, id, &p)).into_response()
}

async fn api_update_tournament(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Query(q): Query<ResetQuery>, Json(b): Json<TournamentPatch>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, Some(id), |c| cmd::update_tournament_impl(c, id, b, q.reset)).into_response()
}

async fn api_update_tournament_post(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Query(q): Query<ResetQuery>, Json(b): Json<UpdateBodyIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    let patch = b.patch.unwrap_or(b.direct);
    let reset = b.reset.or(q.reset);
    db_write(&s, Some(id), |c| cmd::update_tournament_impl(c, id, patch, reset)).into_response()
}

async fn api_delete_tournament(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, Some(id), |c| cmd::delete_tournament_impl(c, id)).into_response()
}

async fn api_start(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, Some(id), |c| cmd::start_tournament_impl(c, id)).into_response()
}

async fn api_next_round(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, Some(id), |c| cmd::next_round_impl(c, id)).into_response()
}

#[derive(Deserialize)] struct RestartIn { #[serde(default)] shuffle_seed: bool }
async fn api_restart(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, body: Option<Json<RestartIn>>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, Some(id), |c| cmd::restart_tournament_impl(c, id, body.map(|b| b.shuffle_seed).unwrap_or(false))).into_response()
}

async fn api_players(State(s): State<AppState>, Path(id): Path<i64>) -> Response { db_read(&s, |c| cmd::list_players_impl(c, id)).into_response() }
#[derive(Deserialize)] struct NameIn { name: String }
async fn api_add_player(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<NameIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, Some(id), |c| cmd::add_player_impl(c, id, b.name)).into_response()
}
async fn api_remove_player(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::remove_player_impl(c, id)).into_response()
}
async fn api_withdraw_player(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::withdraw_player_impl(c, id)).into_response()
}

#[derive(Deserialize)] struct PotIn { pot: u32 }
async fn api_set_player_pot(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<PotIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::set_player_pot_impl(c, id, b.pot)).into_response()
}

async fn api_list_preferences(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    db_read(&s, |c| cmd::list_player_preferences_impl(c, id)).into_response()
}

#[derive(Deserialize)] struct PrefIn { pref_type: String, target_id: i64 }
async fn api_set_preference(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<PrefIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::set_player_preference_impl(c, id, &b.pref_type, b.target_id)).into_response()
}
async fn api_remove_preference(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<PrefIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::remove_player_preference_impl(c, id, &b.pref_type, b.target_id)).into_response()
}

async fn api_teams(State(s): State<AppState>, Path(id): Path<i64>) -> Response { db_read(&s, |c| cmd::list_teams_impl(c, id)).into_response() }
#[derive(Deserialize)]
struct AddTeamIn {
    #[serde(default)] player_names: Vec<String>,
    #[serde(default)] player_a_name: Option<String>,
    #[serde(default)] player_b_name: Option<String>,
    #[serde(default)] team_name: Option<String>,
}
async fn api_add_team(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<AddTeamIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    let names = if !b.player_names.is_empty() { b.player_names } else {
        [b.player_a_name, b.player_b_name].into_iter().flatten().collect()
    };
    db_write(&s, Some(id), |c| cmd::add_team_impl(c, id, names, b.team_name)).into_response()
}

#[derive(Deserialize)] struct UpdateTeamIn { #[serde(default)] name: Option<String>, #[serde(default)] player_names: Option<Vec<String>> }
async fn api_update_team(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<UpdateTeamIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::update_team_impl(c, id, b.name, b.player_names)).into_response()
}
async fn api_remove_team(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::remove_team_impl(c, id)).into_response()
}
async fn api_withdraw_team(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::withdraw_team_impl(c, id)).into_response()
}
#[derive(Deserialize)] struct SubIn { old_player_id: i64, new_player_name: String }
async fn api_substitute_player(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<SubIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::substitute_player_impl(c, id, b.old_player_id, b.new_player_name)).into_response()
}

async fn api_matches(State(s): State<AppState>, Path(id): Path<i64>) -> Response { db_read(&s, |c| cmd::list_matches_impl(c, id)).into_response() }
#[derive(Deserialize)]
struct ResultIn {
    #[serde(default = "def_manual")] result_type: String,
    #[serde(default)] winner: Option<String>,
    #[serde(default)] score_a: Option<u32>,
    #[serde(default)] score_b: Option<u32>,
    #[serde(default)] sets: Option<Vec<cmd::SetScore>>,
}
fn def_manual() -> String { "manual".into() }
async fn api_register_result(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<ResultIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::register_result_impl(c, RegisterResultInput {
        match_id: id, result_type: b.result_type, winner: b.winner, score_a: b.score_a, score_b: b.score_b, sets: b.sets,
    })).into_response()
}
async fn api_revert_result(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::revert_result_impl(c, id)).into_response()
}
#[derive(Deserialize)] struct TableIn { table_no: i64 }
async fn api_assign_table(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<TableIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::assign_table_impl(c, id, b.table_no)).into_response()
}
async fn api_unassign_table(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::unassign_table_impl(c, id)).into_response()
}
async fn api_start_match(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::start_match_impl(c, id)).into_response()
}

async fn api_list_tables(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    db_read(&s, |c| cmd::list_tables_impl(c, id)).into_response()
}
async fn api_create_table(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(mut b): Json<CreateTableInput>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    b.tournament_id = id;
    db_write(&s, Some(id), |c| cmd::create_table_impl(c, b)).into_response()
}
async fn api_update_table(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<UpdateTableInput>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::update_table_impl(c, id, b)).into_response()
}
async fn api_delete_table(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::delete_table_impl(c, id)).into_response()
}

#[derive(Deserialize)] struct PinIn { #[serde(default)] duration_secs: Option<u64> }
async fn api_generate_pin(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, body: Option<Json<PinIn>>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    let dur = body.and_then(|b| b.duration_secs).unwrap_or(3600);
    let mut conn = match s.db.lock() {
        Ok(conn) => conn,
        Err(_) => return cerr(DbError::LockPoisoned),
    };
    match cmd::generate_referee_pin_impl(&mut conn, id, dur) {
        Ok(pin) => {
            s.server.broadcast_refresh(None);
            Json(serde_json::json!({ "pin": pin, "table_id": id })).into_response()
        }
        Err(e) => cerr(e),
    }
}

async fn api_get_pin(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_read(&s, |c| cmd::get_active_table_pin_impl(c, id)).into_response()
}

async fn api_get_table_claim(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_read(&s, |c| cmd::get_table_referee_claim_impl(c, id)).into_response()
}

async fn api_release_table_claim(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, None, |c| cmd::release_table_referee_impl(c, id)).into_response()
}

#[derive(Deserialize)]
struct RefereeClientIn {
    pin: String,
    #[serde(default)]
    client_id: Option<String>,
}

async fn api_referee_claim(State(s): State<AppState>, Json(b): Json<RefereeClientIn>) -> Response {
    let cid = b.client_id.unwrap_or_default();
    let mut conn = match s.db.lock() {
        Ok(g) => g,
        Err(_) => return cerr(DbError::LockPoisoned),
    };
    match cmd::claim_referee_with_flag(&mut conn, &b.pin, &cid) {
        Ok((view, changed)) => {
            if changed {
                s.server.broadcast_refresh(Some(view.tournament_id));
            }
            Json(view).into_response()
        }
        Err(e) => cerr(e),
    }
}

async fn api_referee_release(State(s): State<AppState>, Json(b): Json<RefereeClientIn>) -> Response {
    let cid = b.client_id.unwrap_or_default();
    let mut conn = match s.db.lock() {
        Ok(g) => g,
        Err(_) => return cerr(DbError::LockPoisoned),
    };
    match cmd::release_referee_impl(&mut conn, &b.pin, &cid) {
        Ok(()) => {
            s.server.broadcast_refresh(None);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => cerr(e),
    }
}

async fn api_preview_auto_assign(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_read(&s, |c| cmd::preview_auto_assign_impl(c, id)).into_response()
}

async fn api_auto_assign(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, Some(id), |c| cmd::auto_assign_next_impl(c, id)).into_response()
}

#[derive(Deserialize)] struct PinQuery { #[serde(default)] pin: String }
async fn api_referee_context(State(s): State<AppState>, Query(q): Query<PinQuery>) -> Response {
    db_read(&s, |c| cmd::get_referee_context_impl(c, &q.pin)).into_response()
}

async fn api_referee_request_status(State(s): State<AppState>, Query(q): Query<PinQuery>) -> Response {
    db_read(&s, |c| cmd::get_referee_request_status_impl(c, &q.pin)).into_response()
}

#[derive(Deserialize)]
struct PinBodyIn {
    pin: String,
    #[serde(default)]
    client_id: Option<String>,
}
async fn api_referee_request_start(State(s): State<AppState>, Json(b): Json<PinBodyIn>) -> Response {
    let mut c = match s.db.lock() {
        Ok(g) => g,
        Err(_) => return cerr(DbError::LockPoisoned),
    };
    match cmd::request_referee_start_impl(&mut c, &b.pin, b.client_id.as_deref()) {
        Ok(req) => {
            s.server.broadcast_refresh(Some(req.tournament_id));
            Json(req).into_response()
        }
        Err(e) => cerr(e),
    }
}

async fn api_referee_request_result(State(s): State<AppState>, Json(b): Json<RefereeSubmitInput>) -> Response {
    let mut c = match s.db.lock() {
        Ok(g) => g,
        Err(_) => return cerr(DbError::LockPoisoned),
    };
    match cmd::request_referee_result_impl(&mut c, b) {
        Ok(req) => {
            s.server.broadcast_refresh(Some(req.tournament_id));
            Json(req).into_response()
        }
        Err(e) => cerr(e),
    }
}

async fn api_referee_submit(State(s): State<AppState>, Json(b): Json<RefereeSubmitInput>) -> Response {
    let mut c = match s.db.lock() {
        Ok(g) => g,
        Err(_) => return cerr(DbError::LockPoisoned),
    };
    match cmd::request_referee_result_impl(&mut c, b) {
        Ok(req) => {
            s.server.broadcast_refresh(Some(req.tournament_id));
            Json(serde_json::json!({ "ok": true, "request": req })).into_response()
        }
        Err(e) => cerr(e),
    }
}

#[derive(Deserialize)]
struct AdminClientQuery {
    #[serde(default)] client_id: Option<String>,
}

fn extract_client_id(h: &HeaderMap, q_client: Option<&str>, b_client: Option<&str>) -> String {
    b_client
        .or(q_client)
        .or_else(|| h.get("x-client-id").and_then(|v| v.to_str().ok()))
        .map(str::trim)
        .unwrap_or("")
        .to_string()
}

#[derive(Deserialize)]
struct PresenceBodyIn {
    #[serde(default)] client_id: Option<String>,
}

async fn api_admin_presence_heartbeat(
    State(s): State<AppState>,
    h: HeaderMap,
    body: Option<Json<PresenceBodyIn>>,
) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    let cid = extract_client_id(&h, None, body.as_ref().and_then(|b| b.client_id.as_deref()));
    if cid.is_empty() {
        return (StatusCode::BAD_REQUEST, "client_id obrigatório").into_response();
    }
    s.server.touch_admin(&cid).await;
    let count = s.server.active_admin_ids().await.len();
    Json(serde_json::json!({ "ok": true, "active_admins": count })).into_response()
}

async fn api_admin_presence_leave(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<AdminClientQuery>,
    body: Option<Json<PresenceBodyIn>>,
) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    let cid = extract_client_id(&h, q.client_id.as_deref(), body.as_ref().and_then(|b| b.client_id.as_deref()));
    if !cid.is_empty() {
        s.server.remove_admin(&cid).await;
        s.server.broadcast_refresh(None);
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn api_list_referee_requests(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<AdminClientQuery>,
) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    let cid = extract_client_id(&h, q.client_id.as_deref(), None);
    if !cid.is_empty() {
        s.server.touch_admin(&cid).await;
    }
    let active_ids = s.server.active_admin_ids().await;
    let cur = if cid.is_empty() { None } else { Some(cid) };
    db_read(&s, |c| cmd::list_referee_requests_impl(c, &active_ids, cur.as_deref())).into_response()
}

#[derive(Deserialize)]
struct RespondRequestIn {
    action: String,
    #[serde(default)] client_id: Option<String>,
    #[serde(default)] note: Option<String>,
}

async fn api_respond_referee_request(
    State(s): State<AppState>,
    h: HeaderMap,
    Path(id): Path<i64>,
    Json(b): Json<RespondRequestIn>,
) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    let cid = extract_client_id(&h, None, b.client_id.as_deref());
    if !cid.is_empty() {
        s.server.touch_admin(&cid).await;
    }
    let active_ids = s.server.active_admin_ids().await;
    let mut c = match s.db.lock() {
        Ok(g) => g,
        Err(_) => return cerr(DbError::LockPoisoned),
    };
    match cmd::respond_referee_request_impl(&mut c, id, &b.action, &cid, &active_ids, b.note.as_deref()) {
        Ok(updated) => {
            s.server.broadcast_refresh(Some(updated.tournament_id));
            Json(updated).into_response()
        }
        Err(e) => cerr(e),
    }
}

async fn api_tv_dashboard(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    db_read(&s, |c| cmd::tv_dashboard_impl(c, id)).into_response()
}
async fn api_standings(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    db_read(&s, |c| cmd::get_standings_impl(c, id)).into_response()
}

#[derive(Deserialize)]
struct PenaltyIn {
    target_type: String,
    target_id: i64,
    points: i32,
    #[serde(default)] reason: Option<String>,
}
async fn api_apply_penalty(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<PenaltyIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, Some(id), |c| cmd::apply_penalty_impl(c, ApplyPenaltyInput {
        tournament_id: id,
        target_type: b.target_type,
        target_id: b.target_id,
        points: b.points,
        reason: b.reason,
    })).into_response()
}

async fn api_apply_penalty_body(State(s): State<AppState>, h: HeaderMap, Json(b): Json<ApplyPenaltyInput>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    let tid = b.tournament_id;
    db_write(&s, Some(tid), |c| cmd::apply_penalty_impl(c, b)).into_response()
}

#[derive(Deserialize)]
struct PromoteIn {
    #[serde(default)] top_per_group: u32,
    #[serde(default)] tiebreakers: Vec<crate::engine::Tiebreaker>,
}
async fn api_promote_to_knockout(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<PromoteIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, Some(id), |c| cmd::promote_to_knockout_impl(c, PromoteToKnockoutInput {
        tournament_id: id,
        top_per_group: b.top_per_group.max(1),
        tiebreakers: b.tiebreakers,
    })).into_response()
}
async fn api_promote_to_knockout_body(State(s): State<AppState>, h: HeaderMap, Json(b): Json<PromoteToKnockoutInput>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    let tid = b.tournament_id;
    db_write(&s, Some(tid), |c| cmd::promote_to_knockout_impl(c, b)).into_response()
}

#[derive(Deserialize)]
struct PipelineIn {
    stages: Vec<StageConfig>,
    #[serde(default)] priority_rules: Vec<PriorityCriterion>,
}
async fn api_get_pipeline(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    db_read(&s, |c| cmd::get_tournament_pipeline_impl(c, id)).into_response()
}
async fn api_set_pipeline(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<PipelineIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, Some(id), |c| cmd::set_tournament_pipeline_impl(c, id, b.stages, b.priority_rules)).into_response()
}
async fn api_advance_stage(State(s): State<AppState>, h: HeaderMap, Path((id, stage_index)): Path<(i64, usize)>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, Some(id), |c| cmd::advance_stage_impl(c, id, stage_index)).into_response()
}
#[derive(Deserialize)] struct AdvanceStageIn { stage_index: usize }
async fn api_advance_stage_body(State(s): State<AppState>, h: HeaderMap, Path(id): Path<i64>, Json(b): Json<AdvanceStageIn>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_write(&s, Some(id), |c| cmd::advance_stage_impl(c, id, b.stage_index)).into_response()
}
async fn api_check_readiness(State(s): State<AppState>, Path((stage_id, team_id)): Path<(i64, i64)>) -> Response {
    db_read(&s, |c| cmd::check_team_readiness_impl(c, team_id, stage_id)).into_response()
}
#[derive(Deserialize)] struct ReadinessIn { stage_id: i64 }
async fn api_check_readiness_post(State(s): State<AppState>, Path(team_id): Path<i64>, Json(b): Json<ReadinessIn>) -> Response {
    db_read(&s, |c| cmd::check_team_readiness_impl(c, team_id, b.stage_id)).into_response()
}

#[derive(Deserialize)] struct AuditQuery { #[serde(default)] limit: Option<u32> }
async fn api_audit(State(s): State<AppState>, h: HeaderMap, Query(q): Query<AuditQuery>) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    db_read(&s, |c| cmd::list_audit_log_impl(c, q.limit)).into_response()
}

async fn api_backup(State(s): State<AppState>, h: HeaderMap) -> Response {
    if let Err(r) = admin(&s, &h).await { return r; }
    let res = match s.db.lock() {
        Ok(c) => cmd::manual_backup_impl(&c, &s.data_dir),
        Err(_) => return cerr(DbError::LockPoisoned),
    };
    match res {
        Ok(path) => Json(serde_json::json!({ "path": path })).into_response(),
        Err(e) => cerr(e),
    }
}

async fn api_export_csv(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    let csv = {
        let Ok(c) = s.db.lock() else { return cerr(DbError::LockPoisoned); };
        match cmd::export_tournament_csv_impl(&c, id) { Ok(v) => v, Err(e) => return cerr(e) }
    };
    ([(header::CONTENT_TYPE, "text/csv; charset=utf-8")], csv).into_response()
}

async fn api_export_json(State(s): State<AppState>, Path(id): Path<i64>) -> Response {
    let j = {
        let Ok(c) = s.db.lock() else { return cerr(DbError::LockPoisoned); };
        match cmd::export_tournament_json_impl(&c, id) { Ok(v) => v, Err(e) => return cerr(e) }
    };
    ([(header::CONTENT_TYPE, "application/json; charset=utf-8")], j).into_response()
}

async fn api_ws(ws: WebSocketUpgrade, State(s): State<AppState>) -> Response {
    ws.on_upgrade(|sock| ws_loop(sock, s))
}

#[derive(Deserialize)]
struct WsInMsg {
    #[serde(rename = "type")]
    msg_type: Option<String>,
    client_id: Option<String>,
    token: Option<String>,
}

async fn ws_loop(mut sock: WebSocket, s: AppState) {
    let mut rx = s.server.subscribe_events();
    let mut registered_admin_id: Option<String> = None;
    let _ = sock.send(Message::Text(r#"{"type":"hello"}"#.into())).await;
    loop {
        tokio::select! {
            ev = rx.recv() => {
                let Ok(ServerEvent::Refresh { tournament_id }) = ev else { break; };
                let payload = serde_json::json!({ "type": "refresh", "tournament_id": tournament_id }).to_string();
                if sock.send(Message::Text(payload)).await.is_err() { break; }
            }
            msg = sock.recv() => {
                match msg {
                    Some(Ok(Message::Text(t))) => {
                        if let Ok(parsed) = serde_json::from_str::<WsInMsg>(&t) {
                            match parsed.msg_type.as_deref() {
                                Some("admin_hello") => {
                                    if let Some(cid) = parsed.client_id.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
                                        let allowed = !auth::has_password(&s.data_dir)
                                            || match parsed.token.as_deref() {
                                                Some(tok) => s.server.validate(tok).await.is_some(),
                                                None => false,
                                            };
                                        if allowed {
                                            s.server.touch_admin(cid).await;
                                            registered_admin_id = Some(cid.to_string());
                                        }
                                    }
                                }
                                Some("ping") => {
                                    if let Some(ref cid) = registered_admin_id {
                                        s.server.touch_admin(cid).await;
                                    }
                                    let _ = sock.send(Message::Text(r#"{"type":"pong"}"#.into())).await;
                                }
                                _ => {}
                            }
                        } else if t.contains("ping") {
                            if let Some(ref cid) = registered_admin_id {
                                s.server.touch_admin(cid).await;
                            }
                            let _ = sock.send(Message::Text(r#"{"type":"pong"}"#.into())).await;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
    if let Some(cid) = registered_admin_id {
        s.server.remove_admin(&cid).await;
        s.server.broadcast_refresh(None);
    }
}

async fn api_tv_ws(ws: WebSocketUpgrade, Path(id): Path<i64>, State(s): State<AppState>) -> Response {
    ws.on_upgrade(move |sock| tv_ws_loop(sock, id, s))
}

async fn tv_ws_loop(mut sock: WebSocket, tid: i64, s: AppState) {
    let mut rx = s.server.subscribe_events();
    let initial = {
        s.db.lock().ok().and_then(|c| cmd::tv_dashboard_impl(&c, tid).ok())
    };
    if let Some(dash) = initial {
        if let Ok(txt) = serde_json::to_string(&dash) {
            let _ = sock.send(Message::Text(txt)).await;
        }
    }
    loop {
        tokio::select! {
            ev = rx.recv() => {
                let Ok(ServerEvent::Refresh { tournament_id }) = ev else { break; };
                if tournament_id.is_none() || tournament_id == Some(tid) {
                    let dash = s.db.lock().ok().and_then(|c| cmd::tv_dashboard_impl(&c, tid).ok());
                    if let Some(d) = dash {
                        if let Ok(txt) = serde_json::to_string(&d) {
                            if sock.send(Message::Text(txt)).await.is_err() { break; }
                        }
                    }
                }
            }
            msg = sock.recv() => {
                match msg {
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}
