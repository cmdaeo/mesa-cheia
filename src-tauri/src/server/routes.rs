use crate::commands as cmd;
use crate::db::DbError;
use crate::engine::{PriorityCriterion, StageConfig, Tiebreaker};
use crate::server::auth;
use crate::server::state::ServerState;
use axum::{
    extract::{
        connect_info::ConnectInfo,
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path as AxumPath, Query, State,
    },
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use rusqlite::Connection;
use serde::Deserialize;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct LoginLimiter {
    attempts: Mutex<HashMap<IpAddr, Vec<Instant>>>,
}
impl LoginLimiter {
    pub fn new() -> Self {
        Self {
            attempts: Mutex::new(HashMap::new()),
        }
    }
    pub fn check(&self, ip: IpAddr) -> Result<(), u64> {
        let mut map = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let window = Duration::from_secs(300);

        if let Some(e) = map.get_mut(&ip) {
            e.retain(|t| now.duration_since(*t) < window);
            if e.is_empty() {
                map.remove(&ip);
            }
        }

        let e = map.entry(ip).or_default();
        if e.len() >= 5 {
            let oldest = e.iter().min().copied().unwrap_or(now);
            return Err(window
                .saturating_sub(now.duration_since(oldest))
                .as_secs()
                .max(1));
        }
        e.push(now);
        Ok(())
    }
}
impl Default for LoginLimiter {
    fn default() -> Self {
        Self::new()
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

async fn db_blocking<F, T>(db: Arc<Mutex<Connection>>, f: F) -> Result<T, Response>
where
    F: FnOnce(&mut Connection) -> Result<T, DbError> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(move || {
        let mut conn = db.lock().map_err(|_| DbError::LockPoisoned)?;
        f(&mut conn)
    })
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response())?
    .map_err(cerr)
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/presets", get(api_presets))
        .route("/api/tournaments", get(api_tournaments))
        .route("/api/tournaments/:id", get(api_tournament))
        .route("/api/tournaments/:id/matches", get(api_matches))
        .route("/api/tournaments/:id/standings", get(api_standings))
        .route("/api/tournaments/:id/teams", get(api_teams).post(api_add_team))
        .route("/api/tournaments/:id/players", get(api_players).post(api_add_player))
        .route("/api/tournaments/:id/preferences", get(api_list_player_prefs))
        .route("/api/tournaments/:id/team_pairs", post(api_add_team))
        .route("/api/tournaments/:id/plan", post(api_plan))
        .route("/api/tournaments/:id/update", post(api_update))
        .route("/api/tournaments/:id/pipeline", get(api_get_pipeline).post(api_set_pipeline))
        .route("/api/tournaments/:id/advance_stage", post(api_advance_stage))
        .route("/api/tournaments/:id/start", post(api_start))
        .route("/api/tournaments/:id/next_round", post(api_next_round))
        .route("/api/tournaments/:id/restart", post(api_restart))
        .route("/api/tournaments/:id/delete", post(api_delete))
        .route("/api/tournaments/:id/export.csv", get(api_csv))
        .route("/api/tournaments/:id/export.json", get(api_json))
        .route("/api/tournaments/promote_knockout", post(api_promote_knockout))
        .route("/api/tournaments/:id/promote_knockout", post(api_promote_knockout_by_id))
        .route("/api/teams/:id/update", post(api_update_team))
        .route("/api/teams/:id/remove", post(api_remove_team))
        .route("/api/teams/:id/withdraw", post(api_withdraw_team))
        .route("/api/teams/:id/substitute", post(api_substitute_player))
        .route("/api/teams/:id/readiness", post(api_check_readiness))
        .route("/api/players/:id/remove", post(api_remove_player))
        .route("/api/players/:id/withdraw", post(api_withdraw_player))
        .route("/api/players/:id/pot", post(api_set_player_pot))
        .route("/api/players/:id/preferences", post(api_set_player_pref).delete(api_remove_player_pref))
        .route("/api/penalties", post(api_apply_penalty))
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
        .route("/api/tournaments/:id/tables", get(api_list_tables).post(api_create_table))
        .route("/api/tables/:id", put(api_update_table).delete(api_delete_table))
        .route("/api/tournaments/:id/auto_assign", post(api_auto_assign))
        .route("/api/tables/:id/pin", post(api_generate_pin))
        .route("/api/referee/submit", post(api_referee_submit))
        .route("/api/tv/:id", get(api_tv_dashboard))
        .route("/api/tv/:id/ws", get(ws_tv_handler))
        .fallback(get(crate::server::embedded::static_handler))
        .with_state(state)
}

const COOKIE: &str = "mc_session";
fn token(headers: &HeaderMap) -> Option<String> {
    if let Some(v) = headers.get("x-session").and_then(|v| v.to_str().ok()) {
        if !v.is_empty() {
            return Some(v.to_string());
        }
    }
    let raw = headers.get(header::COOKIE).and_then(|v| v.to_str().ok())?;
    for part in raw.split(';') {
        if let Some(v) = part.trim().strip_prefix(&format!("{}=", COOKIE)) {
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}
fn set_cookie(t: &str, secure: bool) -> String {
    let mut c = format!("{}={}; HttpOnly; SameSite=Strict; Path=/; Max-Age=43200", COOKIE, t);
    if secure {
        c.push_str("; Secure");
    }
    c
}
fn clear_cookie(secure: bool) -> String {
    let mut c = format!("{}=; HttpOnly; SameSite=Strict; Path=/; Max-Age=0", COOKIE);
    if secure {
        c.push_str("; Secure");
    }
    c
}
async fn admin(s: &AppState, h: &HeaderMap) -> Result<(), Response> {
    let t = token(h).ok_or_else(|| StatusCode::UNAUTHORIZED.into_response())?;
    let sess = s
        .server
        .validate(&t)
        .await
        .ok_or_else(|| StatusCode::UNAUTHORIZED.into_response())?;
    if sess.role != "admin" {
        return Err(StatusCode::FORBIDDEN.into_response());
    }
    Ok(())
}
fn cerr(e: DbError) -> Response {
    match e {
        DbError::NotFound => (StatusCode::NOT_FOUND, "Não encontrado").into_response(),
        DbError::Validation(m) => (StatusCode::BAD_REQUEST, m).into_response(),
        DbError::InvalidPin => (StatusCode::UNAUTHORIZED, "PIN inválido ou expirado").into_response(),
        o => (StatusCode::INTERNAL_SERVER_ERROR, o.to_string()).into_response(),
    }
}
fn ok<T: serde::Serialize>(v: T) -> Result<Json<serde_json::Value>, Response> {
    Ok(Json(serde_json::to_value(v).unwrap_or_default()))
}
fn field<'a>(v: &'a serde_json::Value, k: &str) -> Result<&'a str, Response> {
    v.get(k)
        .and_then(|x| x.as_str())
        .ok_or_else(|| (StatusCode::BAD_REQUEST, format!("{} obrigatório", k)).into_response())
}

async fn api_presets() -> Json<serde_json::Value> {
    Json(serde_json::to_value(crate::presets::all()).unwrap_or(serde_json::json!([])))
}
async fn api_tournaments(State(s): State<AppState>) -> Result<Json<serde_json::Value>, Response> {
    let res = db_blocking(s.db.clone(), |c| cmd::list_tournaments_impl(c)).await?;
    ok(res)
}
async fn api_tournament(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    let res = db_blocking(s.db.clone(), move |c| cmd::get_tournament_impl(c, id)).await?;
    ok(res)
}
async fn api_matches(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    let res = db_blocking(s.db.clone(), move |c| cmd::list_matches_impl(c, id)).await?;
    ok(res)
}
async fn api_standings(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    let res = db_blocking(s.db.clone(), move |c| cmd::get_standings_impl(c, id)).await?;
    ok(res)
}
async fn api_teams(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    let res = db_blocking(s.db.clone(), move |c| cmd::list_teams_impl(c, id)).await?;
    ok(res)
}
async fn api_players(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    let res = db_blocking(s.db.clone(), move |c| cmd::load_players(c, id)).await?;
    ok(res)
}
async fn api_list_player_prefs(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    let res = db_blocking(s.db.clone(), move |c| cmd::list_player_preferences_impl(c, id)).await?;
    ok(res)
}
async fn api_csv(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Response, Response> {
    let res = db_blocking(s.db.clone(), move |c| cmd::export_tournament_csv_impl(c, id)).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"torneio_{}.csv\"", id),
            ),
        ],
        res,
    )
        .into_response())
}
async fn api_json(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Response, Response> {
    let res = db_blocking(s.db.clone(), move |c| cmd::export_tournament_json_impl(c, id)).await?;
    Ok(([(header::CONTENT_TYPE, "application/json; charset=utf-8")], res).into_response())
}
#[derive(Deserialize)]
struct AuditQ {
    limit: Option<i64>,
}
async fn api_audit(
    State(s): State<AppState>,
    h: HeaderMap,
    Query(q): Query<AuditQ>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let res = db_blocking(s.db.clone(), move |c| cmd::list_audit_log_impl(c, q.limit)).await?;
    ok(res)
}
async fn api_backup(
    State(s): State<AppState>,
    h: HeaderMap,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let p = cmd::manual_backup_impl(&s.data_dir).map_err(cerr)?;
    Ok(Json(serde_json::json!({ "path": p })))
}
async fn api_session(State(s): State<AppState>) -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "ip": local_ip_address::local_ip().map(|i| i.to_string()).unwrap_or_else(|_| "127.0.0.1".into()),
        "has_password": auth::has_password(&s.data_dir),
    }))
}
#[derive(Deserialize)]
struct Login {
    password: String,
}
async fn api_login(
    State(s): State<AppState>,
    ConnectInfo(a): ConnectInfo<SocketAddr>,
    Json(i): Json<Login>,
) -> Response {
    if let Err(sec) = s.login_limiter.check(a.ip()) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            format!("Demasiadas tentativas. Tenta em {}s.", sec),
        )
            .into_response();
    }
    if !auth::verify_password(&s.data_dir, &i.password) {
        return (StatusCode::UNAUTHORIZED, "Password incorreta").into_response();
    }
    let t = s.server.create_session().await;
    (
        [(header::SET_COOKIE, set_cookie(&t, s.secure_cookies))],
        Json(serde_json::json!({ "token": t, "ok": true })),
    )
        .into_response()
}
async fn api_logout(State(s): State<AppState>, h: HeaderMap) -> Response {
    if let Some(t) = token(&h) {
        s.server.remove_session(&t).await;
    }
    (
        [(header::SET_COOKIE, clear_cookie(s.secure_cookies))],
        StatusCode::NO_CONTENT,
    )
        .into_response()
}
async fn api_me(State(s): State<AppState>, h: HeaderMap) -> Json<serde_json::Value> {
    let role = match token(&h) {
        Some(t) => s.server.validate(&t).await.map(|x| x.role),
        None => None,
    }
    .unwrap_or_else(|| "public".into());
    Json(serde_json::json!({ "role": role }))
}
async fn api_add_player(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(tid): AxumPath<i64>,
    Json(v): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let name = field(&v, "name")?.to_string();
    let res = db_blocking(s.db.clone(), move |c| cmd::add_player_impl(c, tid, name)).await?;
    s.server.broadcast_refresh(Some(tid));
    ok(res)
}
async fn api_add_team(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(tid): AxumPath<i64>,
    Json(v): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let names: Vec<String> = if let Some(a) = v.get("player_names").and_then(|x| x.as_array()) {
        a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect()
    } else {
        vec![
            field(&v, "player_a_name")?.to_string(),
            field(&v, "player_b_name")?.to_string(),
        ]
    };
    let label = v
        .get("team_name")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());
    let res = db_blocking(s.db.clone(), move |c| cmd::add_team_impl(c, tid, names, label)).await?;
    s.server.broadcast_refresh(Some(tid));
    ok(res)
}
async fn api_update_team(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
    Json(v): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let name = v.get("name").and_then(|x| x.as_str()).map(|s| s.to_string());
    let names = v.get("player_names").and_then(|x| x.as_array()).map(|a| {
        a.iter()
            .filter_map(|x| x.as_str().map(|s| s.to_string()))
            .collect::<Vec<String>>()
    });
    let res = db_blocking(s.db.clone(), move |c| cmd::update_team_impl(c, id, name, names)).await?;
    s.server.broadcast_refresh(None);
    ok(res)
}
async fn api_withdraw_team(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| cmd::withdraw_team_impl(c, id)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_withdraw_player(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| cmd::withdraw_player_impl(c, id)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
#[derive(Deserialize)]
struct SetPotBody {
    pot: u32,
}
async fn api_set_player_pot(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
    Json(b): Json<SetPotBody>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| cmd::set_player_pot_impl(c, id, b.pot)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
#[derive(Deserialize)]
struct PrefBody {
    pref_type: String,
    target_id: i64,
}
async fn api_set_player_pref(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
    Json(b): Json<PrefBody>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| {
        cmd::set_player_preference_impl(c, id, &b.pref_type, b.target_id)
    })
    .await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_remove_player_pref(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
    Json(b): Json<PrefBody>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| {
        cmd::remove_player_preference_impl(c, id, &b.pref_type, b.target_id)
    })
    .await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
#[derive(Deserialize)]
struct SubstituteBody {
    old_player_id: i64,
    new_player_name: String,
}
async fn api_substitute_player(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(team_id): AxumPath<i64>,
    Json(b): Json<SubstituteBody>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let res = db_blocking(s.db.clone(), move |c| {
        cmd::substitute_player_impl(c, team_id, b.old_player_id, b.new_player_name)
    })
    .await?;
    s.server.broadcast_refresh(None);
    ok(res)
}
async fn api_apply_penalty(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<cmd::ApplyPenaltyInput>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| cmd::apply_penalty_impl(c, input)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_promote_knockout(
    State(s): State<AppState>,
    h: HeaderMap,
    Json(input): Json<cmd::PromoteToKnockoutInput>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let tid = input.tournament_id;
    let res = db_blocking(s.db.clone(), move |c| cmd::promote_to_knockout_impl(c, input)).await?;
    s.server.broadcast_refresh(Some(tid));
    ok(res)
}
#[derive(Deserialize)]
struct PromoteByIdBody {
    top_per_group: u32,
    #[serde(default)]
    tiebreakers: Vec<Tiebreaker>,
}
async fn api_promote_knockout_by_id(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(tid): AxumPath<i64>,
    Json(b): Json<PromoteByIdBody>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let input = cmd::PromoteToKnockoutInput {
        tournament_id: tid,
        top_per_group: b.top_per_group,
        tiebreakers: b.tiebreakers,
    };
    let res = db_blocking(s.db.clone(), move |c| cmd::promote_to_knockout_impl(c, input)).await?;
    s.server.broadcast_refresh(Some(tid));
    ok(res)
}
#[derive(Deserialize)]
struct UpdateBody {
    patch: cmd::TournamentPatch,
    #[serde(default)]
    reset: Option<String>,
}
async fn api_plan(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
    Json(v): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let patch: cmd::TournamentPatch =
        serde_json::from_value(v.get("patch").cloned().unwrap_or(serde_json::json!({})))
            .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()).into_response())?;
    let res = db_blocking(s.db.clone(), move |c| cmd::plan_tournament_update_impl(c, id, &patch)).await?;
    ok(res)
}
async fn api_update(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
    Json(b): Json<UpdateBody>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let res = db_blocking(s.db.clone(), move |c| cmd::update_tournament_impl(c, id, b.patch, b.reset)).await?;
    s.server.broadcast_refresh(Some(id));
    ok(res)
}
#[derive(Deserialize)]
struct SetPipelineBody {
    stages: Vec<StageConfig>,
    #[serde(default)]
    priority_rules: Vec<PriorityCriterion>,
}
async fn api_get_pipeline(
    State(s): State<AppState>,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    let res = db_blocking(s.db.clone(), move |c| cmd::get_tournament_pipeline_impl(c, id)).await?;
    ok(res)
}
async fn api_set_pipeline(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
    Json(b): Json<SetPipelineBody>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| {
        cmd::set_tournament_pipeline_impl(c, id, b.stages, b.priority_rules)
    })
    .await?;
    s.server.broadcast_refresh(Some(id));
    Ok(Json(serde_json::json!({ "ok": true })))
}
#[derive(Deserialize)]
struct AdvanceStageBody {
    stage_index: usize,
}
async fn api_advance_stage(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
    Json(b): Json<AdvanceStageBody>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let res = db_blocking(s.db.clone(), move |c| cmd::advance_stage_impl(c, id, b.stage_index)).await?;
    s.server.broadcast_refresh(Some(id));
    ok(res)
}
#[derive(Deserialize)]
struct ReadinessBody {
    stage_id: i64,
}
async fn api_check_readiness(
    State(s): State<AppState>,
    AxumPath(team_id): AxumPath<i64>,
    Json(b): Json<ReadinessBody>,
) -> Result<Json<serde_json::Value>, Response> {
    let res = db_blocking(s.db.clone(), move |c| {
        cmd::check_team_readiness_impl(c, team_id, b.stage_id)
    })
    .await?;
    ok(res)
}
async fn api_start(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let res = db_blocking(s.db.clone(), move |c| cmd::start_tournament_impl(c, id)).await?;
    s.server.broadcast_refresh(Some(id));
    ok(res)
}
async fn api_next_round(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let res = db_blocking(s.db.clone(), move |c| cmd::next_round_impl(c, id)).await?;
    s.server.broadcast_refresh(Some(id));
    ok(res)
}
async fn api_restart(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
    Json(v): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let shuffle = v.get("shuffle_seed").and_then(|x| x.as_bool()).unwrap_or(false);
    db_blocking(s.db.clone(), move |c| cmd::restart_tournament_impl(c, id, shuffle)).await?;
    s.server.broadcast_refresh(Some(id));
    Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_delete(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| cmd::delete_tournament_impl(c, id)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_remove_team(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| cmd::remove_team_impl(c, id)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_remove_player(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| cmd::remove_player_impl(c, id)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_assign(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
    Json(v): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let table = v
        .get("table_no")
        .and_then(|x| x.as_i64())
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "table_no obrigatório").into_response())?;
    db_blocking(s.db.clone(), move |c| cmd::assign_table_impl(c, id, table)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_unassign(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| cmd::unassign_table_impl(c, id)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_start_match(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| cmd::start_match_impl(c, id)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_result(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
    Json(v): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let input = cmd::RegisterResultInput {
        match_id: id,
        result_type: v
            .get("result_type")
            .and_then(|x| x.as_str())
            .unwrap_or("manual")
            .to_string(),
        winner: v.get("winner").and_then(|x| x.as_str()).map(|s| s.to_string()),
        score_a: v.get("score_a").and_then(|x| x.as_u64()).map(|x| x as u32),
        score_b: v.get("score_b").and_then(|x| x.as_u64()).map(|x| x as u32),
        sets: v
            .get("sets")
            .and_then(|x| serde_json::from_value(x.clone()).ok()),
    };
    db_blocking(s.db.clone(), move |c| cmd::register_result_impl(c, input)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
async fn api_revert(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| cmd::revert_result_impl(c, id)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}
async fn ws_handler(State(s): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |sock| handle_ws(sock, s))
}
async fn handle_ws(mut sock: WebSocket, state: AppState) {
    let mut rx = state.server.subscribe_events();
    let _ = sock
        .send(Message::Text(serde_json::json!({ "type": "hello" }).to_string().into()))
        .await;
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

async fn api_list_tables(
    State(s): State<AppState>,
    AxumPath(tid): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    let res = db_blocking(s.db.clone(), move |c| cmd::list_tables_impl(c, tid)).await?;
    ok(res)
}

async fn api_create_table(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(tid): AxumPath<i64>,
    Json(mut input): Json<cmd::CreateTableInput>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    input.tournament_id = tid;
    let res = db_blocking(s.db.clone(), move |c| cmd::create_table_impl(c, input)).await?;
    s.server.broadcast_refresh(Some(tid));
    ok(res)
}

async fn api_update_table(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
    Json(input): Json<cmd::UpdateTableInput>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let res = db_blocking(s.db.clone(), move |c| cmd::update_table_impl(c, id, input)).await?;
    s.server.broadcast_refresh(None);
    ok(res)
}

async fn api_delete_table(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    db_blocking(s.db.clone(), move |c| cmd::delete_table_impl(c, id)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn api_auto_assign(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(tid): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let res = db_blocking(s.db.clone(), move |c| cmd::auto_assign_next_impl(c, tid)).await?;
    s.server.broadcast_refresh(Some(tid));
    Ok(Json(serde_json::to_value(res).unwrap_or_default()))
}

async fn api_generate_pin(
    State(s): State<AppState>,
    h: HeaderMap,
    AxumPath(table_id): AxumPath<i64>,
    Json(v): Json<serde_json::Value>,
) -> Result<Json<serde_json::Value>, Response> {
    admin(&s, &h).await?;
    let duration = v.get("duration_secs").and_then(|x| x.as_u64()).unwrap_or(3600);
    let pin = db_blocking(s.db.clone(), move |c| {
        cmd::generate_referee_pin_impl(c, table_id, duration)
    })
    .await?;
    Ok(Json(serde_json::json!({ "pin": pin, "table_id": table_id })))
}

async fn api_referee_submit(
    State(s): State<AppState>,
    Json(input): Json<cmd::RefereeSubmitInput>,
) -> Result<Json<serde_json::Value>, Response> {
    db_blocking(s.db.clone(), move |c| cmd::submit_referee_result_impl(c, input)).await?;
    s.server.broadcast_refresh(None);
    Ok(Json(serde_json::json!({ "ok": true })))
}

async fn api_tv_dashboard(
    State(s): State<AppState>,
    AxumPath(tid): AxumPath<i64>,
) -> Result<Json<serde_json::Value>, Response> {
    let res = db_blocking(s.db.clone(), move |c| cmd::tv_dashboard_impl(c, tid)).await?;
    ok(res)
}

/// WebSocket endpoint for the TV dashboard - pushes updates every time a match finishes.
async fn ws_tv_handler(
    State(s): State<AppState>,
    AxumPath(tid): AxumPath<i64>,
    ws: WebSocketUpgrade,
) -> Response {
    ws.on_upgrade(move |sock| handle_tv_ws(sock, s, tid))
}

async fn handle_tv_ws(mut sock: WebSocket, state: AppState, tid: i64) {
    let mut rx = state.server.subscribe_events();
    if let Ok(Ok(dash)) = {
        let db = state.db.clone();
        tokio::task::spawn_blocking(move || {
            let c = db.lock().map_err(|_| "lock".to_string())?;
            cmd::tv_dashboard_impl(&c, tid).map_err(|e| e.to_string())
        })
        .await
    } {
        let _ = sock
            .send(Message::Text(serde_json::to_string(&dash).unwrap_or_default().into()))
            .await;
    }

    loop {
        tokio::select! {
            ev = rx.recv() => match ev {
                Ok(e) => {
                    let relevant = match &e {
                        crate::server::state::ServerEvent::Refresh { tournament_id } => {
                            tournament_id.is_none() || *tournament_id == Some(tid)
                        }
                    };
                    if !relevant { continue; }

                    let db = state.db.clone();
                    if let Ok(Ok(dash)) = tokio::task::spawn_blocking(move || {
                        let c = db.lock().map_err(|_| "lock".to_string())?;
                        cmd::tv_dashboard_impl(&c, tid).map_err(|e| e.to_string())
                    }).await {
                        if let Ok(json) = serde_json::to_string(&dash) {
                            if sock.send(Message::Text(json.into())).await.is_err() { break; }
                        }
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            },
            inc = sock.recv() => match inc {
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(Message::Ping(p))) => { if sock.send(Message::Pong(p)).await.is_err() { break; } }
                _ => {}
            }
        }
    }
}