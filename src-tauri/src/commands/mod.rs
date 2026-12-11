use crate::behavior::{Behavior, DrawOrder, Pairing};
use crate::db::{AppDb, DbError};
use crate::engine::*;
use crate::presets::{self, Preset, TEAM_SIZE_MAX};
use crate::scoring::{Scoring, ScoringPatch, ScoreMode, ScoreUnit, Victory};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::State;

// ═══════════════════════════════════════════════════════════════════════════
//  HELPERS
// ═══════════════════════════════════════════════════════════════════════════

fn now() -> Result<i64, DbError> {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).map_err(|_| DbError::TimeError)
}

fn validate_name(s: &str, max: usize, field: &str) -> Result<String, DbError> {
    let t = s.trim();
    if t.is_empty() { return Err(DbError::Validation(format!("{} vazio", field))); }
    if t.chars().count() > max { return Err(DbError::Validation(format!("{} excede {} caracteres", field, max))); }
    if t.chars().any(|c| c.is_control()) { return Err(DbError::Validation(format!("{} contém caracteres inválidos", field))); }
    Ok(t.to_string())
}

// ═══════════════════════════════════════════════════════════════════════════
//  STRICT ENUMS (Phase 1)
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TournamentMode {
    FixedPairs, RandomOnce, Rotating, Knockout, League,
}
impl TournamentMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            TournamentMode::FixedPairs => "fixed_pairs",
            TournamentMode::RandomOnce => "random_once",
            TournamentMode::Rotating => "rotating",
            TournamentMode::Knockout => "knockout",
            TournamentMode::League => "league",
        }
    }
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "fixed_pairs" => Some(TournamentMode::FixedPairs),
            "random_once" => Some(TournamentMode::RandomOnce),
            "rotating" => Some(TournamentMode::Rotating),
            "knockout" => Some(TournamentMode::Knockout),
            "league" => Some(TournamentMode::League),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TournamentStatus {
    Registration, Running, Finished, Aborted,
}
impl TournamentStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            TournamentStatus::Registration => "registration",
            TournamentStatus::Running => "running",
            TournamentStatus::Finished => "finished",
            TournamentStatus::Aborted => "aborted",
        }
    }
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "registration" => Some(TournamentStatus::Registration),
            "running" => Some(TournamentStatus::Running),
            "finished" => Some(TournamentStatus::Finished),
            "aborted" => Some(TournamentStatus::Aborted),
            _ => None,
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
//  PHASE 6: DECLARATIVE PIPELINE TYPES
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StageConfig {
    pub name: String,
    pub format: TournamentMode,
    pub team_size: u32,
    pub team_formation: TeamFormationRule,
    pub advancement: AdvancementRule,
    pub scoring_override: Option<Scoring>,
    pub scheduling: SchedulingPolicy,
    pub match_priority: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TeamFormationRule {
    RegisterAll { draw_order: DrawOrder },
    PromoteTopN {
        from_stage_index: usize,
        count: u32,
        tiebreakers: Vec<Tiebreaker>,
        draw_order: DrawOrder,
    },
    WinnersPlusFill {
        from_stage_index: usize,
        target_team_size: u32,
        fill_from: FillPool,
    },
    ConsolationFromLosers {
        from_stage_index: usize,
        count: Option<u32>,
    },
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FillPool {
    AllEliminatedFrom { stage_index: usize },
    FreshRegistrations,
    TopEliminatedFrom { stage_index: usize, count: u32 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AdvancementRule {
    TopN { count: u32, tiebreakers: Vec<Tiebreaker> },
    TopNPerGroup { groups: u32, per_group: u32, tiebreakers: Vec<Tiebreaker> },
    WinningTeam,
    None,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulingPolicy {
    pub conditions: Vec<ReadinessCondition>,
    pub logic: ConditionLogic,
    pub enabled: bool,
}
impl Default for SchedulingPolicy {
    fn default() -> Self { Self { conditions: vec![], logic: ConditionLogic::All, enabled: false } }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionLogic { All, Any }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ReadinessCondition {
    MinTournamentGamesElapsed { count: u32 },
    MinMinutesElapsed { minutes: u32 },
    MinDistinctOpponentsPlayed { count: u32 },
    AllOtherTablesBusyFirst,
    ManualApprovalRequired,
    ExcludeTables { table_ids: Vec<i64> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchPriorityRule {
    pub criteria: Vec<PriorityCriterion>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PriorityCriterion {
    ByStageImportance,
    ByRoundDescending,
    ByTeamActivityDescending,
    ByTeamIdleTimeDescending,
    ByManualOverride,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReadinessReport {
    pub ready: bool,
    pub blocking: Vec<String>,
    pub waiting_for: Option<String>,
}

// ═══════════════════════════════════════════════════════════════════════════
//  CONFIG LOADERS
// ═══════════════════════════════════════════════════════════════════════════

fn cfg(conn: &Connection, tid: i64) -> Result<(u32, Scoring, Behavior), DbError> {
    let (mode, raw): (String, String) = conn.query_row(
        "SELECT mode, config_json FROM tournaments WHERE id = ?1", params![tid],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ).optional()?.ok_or(DbError::NotFound)?;
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or(serde_json::json!({}));
    let size = v.get("team_size").and_then(|x| x.as_u64()).unwrap_or(2) as u32;
    Ok((size, Scoring::from_json(&v, &mode), Behavior::from_json(&v, &mode)))
}

fn order_clause(s: &Scoring, mode: &str) -> String {
    if mode == "league" || s.victory == Victory::Points {
        format!("({} - penalty_points) DESC, (points_for - points_against) DESC, points_for DESC, id ASC", s.points_expr())
    } else {
        format!("({} - penalty_points) DESC, (points_for - points_against) DESC, points_for DESC, id ASC", "wins")
    }
}

fn victory_reached(conn: &Connection, tid: i64, mode: &str, s: &Scoring) -> Result<bool, DbError> {
    if presets::is_closed(mode) { return Ok(false); }
    if s.victory == Victory::Rounds {
        let r: u32 = conn.query_row(
            "SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1",
            params![tid], |r| r.get(0),
        )?;
        return Ok(r >= s.target_wins);
    }
    let table = if mode == "rotating" { "players" } else { "teams" };
    let col = match s.victory { Victory::Points => s.points_expr(), _ => "wins".to_string() };
    let sql = format!("SELECT EXISTS(SELECT 1 FROM {} WHERE tournament_id = ?1 AND ({} - penalty_points) >= ?2)", table, col);
    Ok(conn.query_row(&sql, params![tid, s.target_wins], |r| r.get(0))?)
}

// ═══════════════════════════════════════════════════════════════════════════
//  CONSTANTS & ROW MAPPERS
// ═══════════════════════════════════════════════════════════════════════════

const TEAM_COLS: &str = "id, tournament_id, name, player_a_id, player_b_id, round_formed, wins, losses, draws, points_for, points_against, withdrawn, penalty_points";
const MATCH_COLS: &str = "id, tournament_id, round, table_no, bracket_position, team_a_id, team_b_id, score_a, score_b, result_type, status, started_at, finished_at, assigned_at, sets_json, stage_id";
const TOURN_COLS: &str = "id, preset_id, name, mode, status, config_json, created_at, finished_at, seed";
const TABLE_COLS: &str = "id, tournament_id, name, tags_json, is_active, display_order";
const STAGE_COLS: &str = "id, tournament_id, stage_index, name, format, team_size, team_formation_json, advancement_json, scoring_override_json, scheduling_json, match_priority, status";

fn row_team(r: &rusqlite::Row) -> rusqlite::Result<Team> {
    Ok(Team {
        id: r.get(0)?, tournament_id: r.get(1)?, name: r.get(2)?,
        player_a_id: r.get(3)?, player_b_id: r.get(4)?, round_formed: r.get(5)?,
        wins: r.get(6)?, losses: r.get(7)?, draws: r.get(8)?,
        points_for: r.get(9)?, points_against: r.get(10)?,
        penalty_points: r.get::<_, i32>(12).unwrap_or(0) as u32,
    })
}

fn row_match(r: &rusqlite::Row) -> rusqlite::Result<Match> {
    Ok(Match {
        id: r.get(0)?, tournament_id: r.get(1)?, round: r.get(2)?, table_no: r.get(3)?,
        bracket_position: r.get(4)?, team_a_id: r.get(5)?, team_b_id: r.get(6)?,
        score_a: r.get(7)?, score_b: r.get(8)?, result_type: r.get(9)?, status: r.get(10)?,
        started_at: r.get(11)?, finished_at: r.get(12)?, assigned_at: r.get(13)?,
        sets_json: r.get(14)?, stage_id: r.get(15)?,
    })
}

fn row_table(r: &rusqlite::Row) -> rusqlite::Result<Table> {
    let tags_json: String = r.get(3)?;
    let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
    Ok(Table {
        id: r.get(0)?, tournament_id: r.get(1)?, name: r.get(2)?,
        tags, is_active: r.get::<_, i32>(4)? != 0, display_order: r.get(5)?,
    })
}

#[derive(Debug, Serialize)]
pub struct Tournament {
    pub id: i64, pub preset_id: String, pub name: String,
    pub mode: TournamentMode, pub status: TournamentStatus,
    pub config_json: String, pub created_at: i64, pub finished_at: Option<i64>, pub seed: u64,
    pub has_pipeline: bool,
}

fn row_tourn(r: &rusqlite::Row) -> rusqlite::Result<Tournament> {
    let mode = TournamentMode::from_str(&r.get::<_, String>(3)?).unwrap_or(TournamentMode::FixedPairs);
    let status = TournamentStatus::from_str(&r.get::<_, String>(4)?).unwrap_or(TournamentStatus::Registration);
    let id: i64 = r.get(0)?;
    Ok(Tournament {
        id, preset_id: r.get(1)?, name: r.get(2)?, mode, status,
        config_json: r.get(5)?, created_at: r.get(6)?, finished_at: r.get(7)?, seed: r.get(8)?,
        has_pipeline: false,
    })
}

// ═══════════════════════════════════════════════════════════════════════════
//  LOADERS
// ═══════════════════════════════════════════════════════════════════════════

fn load_teams(conn: &Connection, tid: i64) -> Result<Vec<Team>, DbError> {
    let mut s = conn.prepare(&format!("SELECT {} FROM teams WHERE tournament_id = ?1 AND withdrawn = 0 ORDER BY id", TEAM_COLS))?;
    s.query_map(params![tid], row_team)?.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn load_players(conn: &Connection, tid: i64) -> Result<Vec<Player>, DbError> {
    let mut s = conn.prepare(
        "SELECT id, tournament_id, name, wins, losses, draws, points_for, points_against, pot, penalty_points
         FROM players WHERE tournament_id = ?1 AND withdrawn = 0 ORDER BY id")?;
    s.query_map(params![tid], |r| Ok(Player {
        id: r.get(0)?, tournament_id: r.get(1)?, name: r.get(2)?,
        wins: r.get(3)?, losses: r.get(4)?, draws: r.get(5)?,
        points_for: r.get(6)?, points_against: r.get(7)?,
        pot: r.get(8)?, penalty_points: r.get::<_, i32>(9).unwrap_or(0) as u32,
    }))?.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn member_ids(conn: &Connection, team_id: i64) -> Result<Vec<i64>, DbError> {
    let mut s = conn.prepare("SELECT player_id FROM team_members WHERE team_id = ?1 ORDER BY slot")?;
    s.query_map(params![team_id], |r| r.get::<_, i64>(0))?.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn insert_team(conn: &Connection, tid: i64, name: Option<&str>, ids: &[i64], round: u32, stage_id: Option<i64>) -> Result<i64, DbError> {
    if ids.is_empty() || ids.len() > TEAM_SIZE_MAX as usize {
        return Err(DbError::Validation(format!("Uma equipa tem entre 1 e {} pessoas", TEAM_SIZE_MAX)));
    }
    conn.execute(
        "INSERT INTO teams (tournament_id, name, player_a_id, player_b_id, round_formed) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![tid, name, ids[0], ids.get(1).copied(), round],
    )?;
    let team_id = conn.last_insert_rowid();
    for (i, pid) in ids.iter().enumerate() {
        conn.execute("INSERT INTO team_members (team_id, player_id, slot) VALUES (?1, ?2, ?3)",
            params![team_id, pid, (i + 1) as i64])?;
    }
    if let Some(sid) = stage_id {
        for pid in ids {
            conn.execute(
                "INSERT OR IGNORE INTO stage_participants (stage_id, player_id, team_id) VALUES (?1, ?2, ?3)",
                params![sid, pid, team_id],
            )?;
        }
    }
    Ok(team_id)
}

fn played_player_pairs(conn: &Connection, tid: i64) -> Result<HashMap<(i64, i64), u32>, DbError> {
    let mut out = HashMap::new();
    let pairs: Vec<(i64, i64, u32)> = {
        let mut s = conn.prepare(
            "SELECT team_a_id, team_b_id, round FROM matches
             WHERE tournament_id = ?1 AND team_a_id > 0 AND team_b_id IS NOT NULL AND team_b_id > 0")?;
        s.query_map(params![tid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<_, _>>()?
    };
    for (a, b, round) in pairs {
        for x in member_ids(conn, a)? {
            for y in member_ids(conn, b)? { out.insert(canonical(x, y), round); }
        }
    }
    Ok(out)
}

fn group_people(players: &[Player], size: usize, order: DrawOrder, seed: u64) -> Vec<Vec<i64>> {
    if order == DrawOrder::Pots {
        return group_people_pots(players, size, seed);
    }
    let mut sorted: Vec<&Player> = players.iter().collect();
    match order {
        DrawOrder::Shuffle => shuffle(&mut sorted, seed),
        DrawOrder::Arrival => sorted.sort_by_key(|p| p.id),
        DrawOrder::Seeded => sorted.sort_by(|a, b| b.pot.cmp(&a.pot).then_with(|| a.id.cmp(&b.id))),
        DrawOrder::Pots => unreachable!(),
    }
    let ids: Vec<i64> = sorted.into_iter().map(|p| p.id).collect();
    ids.chunks(size).map(|c| c.to_vec()).collect()
}

fn load_preferences(conn: &Connection, tid: i64) -> Result<(HashMap<i64, HashSet<i64>>, HashMap<i64, HashSet<i64>>), DbError> {
    let mut must = HashMap::new();
    let mut forbid = HashMap::new();
    let mut s = conn.prepare(
        "SELECT p.id, pdp.pref_type, pdp.target_id FROM players p
         JOIN player_draw_prefs pdp ON p.id = pdp.player_id WHERE p.tournament_id = ?1")?;
    let rows = s.query_map(params![tid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))?;
    for row in rows {
        let (pid, ptype, target) = row?;
        if ptype == "must_play_with" { must.entry(pid).or_insert_with(HashSet::new).insert(target); }
        else if ptype == "must_not_play_with" { forbid.entry(pid).or_insert_with(HashSet::new).insert(target); }
    }
    Ok((must, forbid))
}

// ═══════════════════════════════════════════════════════════════════════════
//  PRESETS
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
pub fn list_presets() -> Vec<Preset> { presets::all() }

// ═══════════════════════════════════════════════════════════════════════════
//  TOURNAMENT CRUD
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Deserialize)]
pub struct CreateTournamentInput {
    pub preset_id: String,
    pub name: String,
    #[serde(default)] pub mode: Option<String>,
    #[serde(default)] pub target_wins: Option<u32>,
    #[serde(default)] pub team_size: Option<u32>,
    #[serde(default)] pub scoring: Option<ScoringPatch>,
    #[serde(default)] pub extra_config: Option<serde_json::Value>,
}

#[tauri::command]
pub fn create_tournament(db: State<AppDb>, input: CreateTournamentInput) -> Result<Tournament, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    create_tournament_impl(&mut conn, input)
}

pub fn create_tournament_impl(conn: &mut Connection, input: CreateTournamentInput) -> Result<Tournament, DbError> {
    let name = validate_name(&input.name, 100, "Nome")?;
    let preset = presets::resolve(&input.preset_id)
        .ok_or_else(|| DbError::Validation(format!("Formato desconhecido: {}", input.preset_id)))?;
    let mode = input.mode.unwrap_or_else(|| preset.mode.clone());
    let mode_enum = TournamentMode::from_str(&mode)
        .ok_or_else(|| DbError::Validation(format!("Formato inválido: {}", mode)))?;
    let team_size = input.team_size.unwrap_or(preset.team_size);
    let (lo, hi) = presets::size_bounds(&mode);
    if team_size < lo || team_size > hi {
        return Err(DbError::Validation(format!("Pessoas por equipa tem de estar entre {} e {}", lo, hi)));
    }
    let mut scoring = preset.scoring.clone();
    if let Some(p) = &input.scoring { scoring.apply(p); }
    if let Some(tw) = input.target_wins { scoring.target_wins = tw; }
    scoring.normalize(&mode);
    scoring.validate(&mode)?;
    let mut config = serde_json::json!({});
    if let Some(extra) = &input.extra_config {
        if let (Some(m), Some(e)) = (config.as_object_mut(), extra.as_object()) {
            for (k, v) in e { m.insert(k.clone(), v.clone()); }
        }
    }
    let behavior = Behavior::from_json(&config, &mode);
    {
        let m = config.as_object_mut().unwrap();
        m.insert("team_size".into(), serde_json::json!(team_size));
        scoring.write_json(m);
        behavior.write_json(m);
    }
    let config = config.to_string();
    let created_at = now()?;
    let seed: u64 = (uuid::Uuid::new_v4().as_u128() as u64) & 0x7FFF_FFFF_FFFF_FFFF;
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO tournaments (preset_id, name, mode, status, config_json, created_at, seed)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![preset.id, &name, mode, TournamentStatus::Registration.as_str(), config, created_at, seed],
    )?;
    let id = tx.last_insert_rowid();
    crate::db::audit(&tx, "admin", "create_tournament", "tournament", Some(id), Some(&name));
    tx.commit()?;
    Ok(Tournament {
        id, preset_id: preset.id, name, mode: mode_enum,
        status: TournamentStatus::Registration, config_json: config,
        created_at, finished_at: None, seed, has_pipeline: false,
    })
}

#[tauri::command]
pub fn get_tournament(db: State<AppDb>, id: i64) -> Result<Tournament, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    get_tournament_impl(&conn, id)
}

pub fn get_tournament_impl(conn: &Connection, id: i64) -> Result<Tournament, DbError> {
    let mut t = conn.query_row(&format!("SELECT {} FROM tournaments WHERE id = ?1", TOURN_COLS), params![id], row_tourn)
        .optional()?.ok_or(DbError::NotFound)?;
    let stage_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM tournament_stages WHERE tournament_id = ?1", params![id], |r| r.get(0))?;
    t.has_pipeline = stage_count > 0;
    Ok(t)
}

#[tauri::command]
pub fn list_tournaments(db: State<AppDb>) -> Result<Vec<Tournament>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_tournaments_impl(&conn)
}

pub fn list_tournaments_impl(conn: &Connection) -> Result<Vec<Tournament>, DbError> {
    let mut s = conn.prepare(&format!("SELECT {} FROM tournaments ORDER BY created_at DESC LIMIT 200", TOURN_COLS))?;
    let mut tournaments: Vec<Tournament> = s.query_map([], row_tourn)?.collect::<Result<Vec<_>, _>>()?;
    for t in &mut tournaments {
        let stage_count: i64 = conn.query_row(
            "SELECT COUNT(*) FROM tournament_stages WHERE tournament_id = ?1", params![t.id], |r| r.get(0))?;
        t.has_pipeline = stage_count > 0;
    }
    Ok(tournaments)
}

#[tauri::command]
pub fn delete_tournament(db: State<AppDb>, id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    delete_tournament_impl(&mut conn, id)
}

pub fn delete_tournament_impl(conn: &mut Connection, id: i64) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    let n = tx.execute("DELETE FROM tournaments WHERE id = ?1", params![id])?;
    crate::db::audit(&tx, "admin", "delete_tournament", "tournament", Some(id), None);
    tx.commit()?;
    if n == 0 { return Err(DbError::NotFound); }
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
//  TOURNAMENT PATCH (edit mid-tournament)
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Deserialize)]
pub struct TournamentPatch {
    #[serde(default)] pub name: Option<String>,
    #[serde(default)] pub mode: Option<String>,
    #[serde(default)] pub team_size: Option<u32>,
    #[serde(default)] pub target_wins: Option<u32>,
    #[serde(default)] pub scoring: Option<ScoringPatch>,
    #[serde(default)] pub extra_config: Option<serde_json::Value>,
}

#[derive(Debug, Serialize)]
pub struct UpdatePlan {
    pub reset: String, pub reasons: Vec<String>,
    pub matches_lost: i64, pub finished_lost: i64, pub teams_lost: i64,
    pub players_kept: i64, pub structural: bool,
    pub new_mode: String, pub new_team_size: u32,
}

fn rank(level: &str) -> u8 { match level { "matches" => 1, "roster" => 2, _ => 0 } }

pub fn plan_tournament_update_impl(conn: &Connection, id: i64, patch: &TournamentPatch) -> Result<UpdatePlan, DbError> {
    let t = get_tournament_impl(conn, id)?;
    let (size_now, sc_now, b_now) = cfg(conn, id)?;
    let new_mode = patch.mode.clone().unwrap_or_else(|| t.mode.as_str().to_string());
    let new_mode_enum = TournamentMode::from_str(&new_mode)
        .ok_or_else(|| DbError::Validation(format!("Formato inválido: {}", new_mode)))?;
    let new_size = patch.team_size.unwrap_or(size_now);
    let (lo, hi) = presets::size_bounds(&new_mode);
    if new_size < lo || new_size > hi {
        return Err(DbError::Validation(format!("Pessoas por equipa tem de estar entre {} e {}", lo, hi)));
    }
    let mut sc_new = sc_now.clone();
    if let Some(p) = &patch.scoring { sc_new.apply(p); }
    if let Some(tw) = patch.target_wins { sc_new.target_wins = tw; }
    sc_new.normalize(&new_mode);
    sc_new.validate(&new_mode)?;
    let mut b_new = b_now.clone();
    if let Some(extra) = &patch.extra_config { b_new.apply_json(extra); }
    let matches_lost: i64 = conn.query_row("SELECT COUNT(*) FROM matches WHERE tournament_id = ?1", params![id], |r| r.get(0))?;
    let finished_lost: i64 = conn.query_row("SELECT COUNT(*) FROM matches WHERE tournament_id = ?1 AND status = 'finished'", params![id], |r| r.get(0))?;
    let draws_exist: i64 = conn.query_row("SELECT COALESCE(SUM(draws), 0) FROM teams WHERE tournament_id = ?1", params![id], |r| r.get(0))?;
    let bye_matches: i64 = conn.query_row("SELECT COUNT(*) FROM matches WHERE tournament_id = ?1 AND result_type IN ('bye', 'knockout_bye')", params![id], |r| r.get(0))?;
    let teams = load_teams(conn, id)?;
    let players_kept: i64 = conn.query_row("SELECT COUNT(*) FROM players WHERE tournament_id = ?1", params![id], |r| r.get(0))?;
    let mode_changed = new_mode_enum != t.mode;
    let size_changed = new_size != size_now;
    let structural = mode_changed || size_changed;
    let mut reasons: Vec<String> = Vec::new();
    let mut level = "none";
    if structural && (matches_lost > 0 || !teams.is_empty()) {
        let category_change = presets::is_individual(t.mode.as_str()) != presets::is_individual(&new_mode);
        let mismatch = size_changed && !presets::is_individual(&new_mode)
            && teams.iter().any(|tm| member_ids(conn, tm.id).map(|m| m.len()).unwrap_or(0) != new_size as usize);
        if category_change {
            level = "roster";
            reasons.push(if presets::is_individual(&new_mode) {
                "O novo formato sorteia equipas a partir de pessoas.".into()
            } else { "O novo formato usa equipas fixas.".into() });
        } else if mismatch {
            level = "roster";
            reasons.push(format!("Há equipas com um número de pessoas diferente de {}.", new_size));
        } else {
            level = "matches";
            if mode_changed { reasons.push(format!("Mudar de formato apaga os jogos já gerados ({}).", matches_lost)); }
            if size_changed { reasons.push("As equipas são sorteadas de novo.".into()); }
        }
    }
    let ruler_changed = sc_new.unit != sc_now.unit || sc_new.mode != sc_now.mode
        || (sc_new.mode != ScoreMode::Free && sc_new.target != sc_now.target);
    let draws_conflict = !sc_new.allow_draws && draws_exist > 0;
    if (ruler_changed || draws_conflict) && finished_lost > 0 {
        if rank(level) < rank("matches") { level = "matches"; }
        if ruler_changed { reasons.push(format!("A régua do jogo mudou - os {} resultados são apagados.", finished_lost)); }
        if draws_conflict { reasons.push("Já existem empates e estás a desligar os empates.".into()); }
    }
    if b_new.bye_grants_win != b_now.bye_grants_win && bye_matches > 0 {
        if rank(level) < rank("matches") { level = "matches"; }
        reasons.push(format!("Já há {} isenções e mudaste o que elas valem.", bye_matches));
    }
    if level != "none" {
        if matches_lost > 0 && !reasons.iter().any(|r| r.contains("jogo") || r.contains("resultados")) {
            reasons.push(format!("{} jogo(s) apagado(s).", matches_lost));
        }
        reasons.push("O torneio volta a «Inscrições».".into());
    }
    let teams_lost = if level == "roster" { teams.len() as i64 }
        else if level == "matches" && presets::is_individual(&new_mode) { teams.len() as i64 }
        else { 0 };
    Ok(UpdatePlan {
        reset: level.into(), reasons,
        matches_lost: if level == "none" { 0 } else { matches_lost },
        finished_lost: if level == "none" { 0 } else { finished_lost },
        teams_lost, players_kept, structural, new_mode, new_team_size: new_size,
    })
}

#[tauri::command]
pub fn plan_tournament_update(db: State<AppDb>, id: i64, patch: TournamentPatch) -> Result<UpdatePlan, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    plan_tournament_update_impl(&conn, id, &patch)
}

#[tauri::command]
pub fn update_tournament(db: State<AppDb>, id: i64, patch: TournamentPatch, reset: Option<String>) -> Result<Tournament, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    update_tournament_impl(&mut conn, id, patch, reset)
}

pub fn update_tournament_impl(conn: &mut Connection, id: i64, patch: TournamentPatch, reset: Option<String>) -> Result<Tournament, DbError> {
    let t = get_tournament_impl(conn, id)?;
    let (_, sc_now, _) = cfg(conn, id)?;
    let plan = plan_tournament_update_impl(conn, id, &patch)?;
    let granted = reset.unwrap_or_else(|| "none".into());
    if rank(&granted) < rank(&plan.reset) {
        return Err(DbError::Validation(format!(
            "Esta alteração exige reiniciar {}: {}",
            if plan.reset == "roster" { "o plantel" } else { "os jogos" },
            plan.reasons.join(" ")
        )));
    }
    let name = match &patch.name { Some(n) => validate_name(n, 100, "Nome")?, None => t.name.clone() };
    let mode = plan.new_mode.clone();
    //let mode_enum = TournamentMode::from_str(&mode).unwrap_or(t.mode);
    let team_size = plan.new_team_size;
    let mut scoring = sc_now;
    if let Some(p) = &patch.scoring { scoring.apply(p); }
    if let Some(tw) = patch.target_wins { scoring.target_wins = tw; }
    scoring.normalize(&mode);
    scoring.validate(&mode)?;
    let mut json: serde_json::Value = serde_json::from_str(&t.config_json).unwrap_or(serde_json::json!({}));
    if !json.is_object() { json = serde_json::json!({}); }
    {
        let m = json.as_object_mut().unwrap();
        if let Some(extra) = &patch.extra_config {
            if let Some(e) = extra.as_object() {
                for (k, v) in e { m.insert(k.clone(), v.clone()); }
            }
        }
        m.insert("team_size".into(), serde_json::json!(team_size));
        scoring.write_json(m);
    }
    let behavior = Behavior::from_json(&json, &mode);
    behavior.write_json(json.as_object_mut().unwrap());
    let tx = conn.transaction()?;
    let level = if rank(&granted) > rank(&plan.reset) { granted.as_str() } else { plan.reset.as_str() };
    if level != "none" {
        tx.execute("DELETE FROM matches WHERE tournament_id = ?1", params![id])?;
        tx.execute("DELETE FROM partnerships WHERE tournament_id = ?1", params![id])?;
        if level == "roster" || presets::is_individual(&mode) {
            tx.execute("DELETE FROM team_members WHERE team_id IN (SELECT id FROM teams WHERE tournament_id = ?1)", params![id])?;
            tx.execute("DELETE FROM teams WHERE tournament_id = ?1", params![id])?;
        } else {
            tx.execute("UPDATE teams SET wins = 0, losses = 0, draws = 0, points_for = 0, points_against = 0 WHERE tournament_id = ?1", params![id])?;
        }
        tx.execute("UPDATE players SET wins = 0, losses = 0, draws = 0, points_for = 0, points_against = 0 WHERE tournament_id = ?1", params![id])?;
        tx.execute("UPDATE tournaments SET status = ?1, finished_at = NULL WHERE id = ?2", params![TournamentStatus::Registration.as_str(), id])?;
    }
    tx.execute("UPDATE tournaments SET name = ?1, mode = ?2, config_json = ?3 WHERE id = ?4",
        params![name, mode, json.to_string(), id])?;
    crate::db::audit(&tx, "admin", "update_tournament", "tournament", Some(id), Some(&format!("reset={} mode={}", level, mode)));
    tx.commit()?;
    get_tournament_impl(conn, id)
}

// ═══════════════════════════════════════════════════════════════════════════
//  PHASE 6: PIPELINE CRUD
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
pub fn set_tournament_pipeline(db: State<AppDb>, tournament_id: i64, stages: Vec<StageConfig>, priority_rules: Vec<PriorityCriterion>) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    set_tournament_pipeline_impl(&mut conn, tournament_id, stages, priority_rules)
}

pub fn set_tournament_pipeline_impl(conn: &mut Connection, tid: i64, stages: Vec<StageConfig>, priority_rules: Vec<PriorityCriterion>) -> Result<(), DbError> {
    let _: i64 = conn.query_row("SELECT id FROM tournaments WHERE id = ?1", params![tid], |r| r.get(0))
        .optional()?.ok_or(DbError::NotFound)?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM tournament_stages WHERE tournament_id = ?1", params![tid])?;
    for (idx, stage) in stages.iter().enumerate() {
        let scoring_json = stage.scoring_override.as_ref().map(|s| serde_json::to_string(s).unwrap_or_default());
        tx.execute(
            "INSERT INTO tournament_stages (tournament_id, stage_index, name, format, team_size, team_formation_json, advancement_json, scoring_override_json, scheduling_json, match_priority)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                tid, idx as i64, stage.name, stage.format.as_str(), stage.team_size,
                serde_json::to_string(&stage.team_formation).unwrap_or_default(),
                serde_json::to_string(&stage.advancement).unwrap_or_default(),
                scoring_json,
                serde_json::to_string(&stage.scheduling).unwrap_or_default(),
                stage.match_priority as i64,
            ],
        )?;
    }
    let rules_json = serde_json::to_string(&priority_rules).unwrap_or_else(|_| "[]".into());
    tx.execute("UPDATE tournaments SET config_json = json_set(config_json, '$.priority_rules', json(?1)) WHERE id = ?2",
        params![rules_json, tid])?;
    crate::db::audit(&tx, "admin", "set_pipeline", "tournament", Some(tid), Some(&format!("stages={}", stages.len())));
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn get_tournament_pipeline(db: State<AppDb>, tournament_id: i64) -> Result<Vec<StageConfig>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    get_tournament_pipeline_impl(&conn, tournament_id)
}

pub fn get_tournament_pipeline_impl(conn: &Connection, tid: i64) -> Result<Vec<StageConfig>, DbError> {
    let mut s = conn.prepare(&format!("SELECT {} FROM tournament_stages WHERE tournament_id = ?1 ORDER BY stage_index", STAGE_COLS))?;
    let rows = s.query_map(params![tid], |r| {
        Ok(StageConfig {
            name: r.get(3)?,
            format: TournamentMode::from_str(&r.get::<_, String>(4)?).unwrap_or(TournamentMode::Knockout),
            team_size: r.get(5)?,
            team_formation: serde_json::from_str(&r.get::<_, String>(6)?).unwrap_or(TeamFormationRule::Manual),
            advancement: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or(AdvancementRule::None),
            scoring_override: r.get::<_, Option<String>>(8)?.and_then(|j| serde_json::from_str(&j).ok()),
            scheduling: serde_json::from_str(&r.get::<_, String>(9)?).unwrap_or_default(),
            match_priority: r.get::<_, i64>(10).unwrap_or(100) as u32,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn load_priority_rules(conn: &Connection, tid: i64) -> Result<Vec<PriorityCriterion>, DbError> {
    let raw: String = conn.query_row("SELECT config_json FROM tournaments WHERE id = ?1", params![tid], |r| r.get(0))?;
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or(serde_json::json!({}));
    let rules: Vec<PriorityCriterion> = v.get("priority_rules")
        .and_then(|x| serde_json::from_value(x.clone()).ok())
        .unwrap_or_else(|| vec![PriorityCriterion::ByStageImportance, PriorityCriterion::ByRoundDescending]);
    Ok(rules)
}

// ═══════════════════════════════════════════════════════════════════════════
//  PLAYER CRUD + PREFERENCES + PENALTIES
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
pub fn add_player(db: State<AppDb>, tournament_id: i64, name: String) -> Result<Player, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    add_player_impl(&mut conn, tournament_id, name)
}

pub fn add_player_impl(conn: &mut Connection, tid: i64, name: String) -> Result<Player, DbError> {
    let name = validate_name(&name, 100, "Nome")?;
    let (mode, status): (String, String) = conn.query_row(
        "SELECT mode, status FROM tournaments WHERE id = ?1", params![tid],
        |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or(DbError::NotFound)?;
    if status == TournamentStatus::Finished.as_str() || status == TournamentStatus::Aborted.as_str() {
        return Err(DbError::Validation("Torneio já terminou.".into()));
    }
    let (_, _, behavior) = cfg(conn, tid)?;
    if status == TournamentStatus::Running.as_str() {
        if !presets::is_individual(&mode) {
            return Err(DbError::Validation("Este formato usa equipas.".into()));
        }
        if !behavior.late_registration {
            return Err(DbError::Validation("Inscrições fechadas.".into()));
        }
    }
    let tx = conn.transaction()?;
    tx.execute("INSERT INTO players (tournament_id, name) VALUES (?1, ?2)", params![tid, &name])?;
    let id = tx.last_insert_rowid();
    crate::db::audit(&tx, "admin", "add_player", "player", Some(id), Some(&name));
    tx.commit()?;
    Ok(Player { id, tournament_id: tid, name, wins: 0, losses: 0, draws: 0, points_for: 0, points_against: 0, pot: 0, penalty_points: 0 })
}

#[tauri::command]
pub fn list_players(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Player>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    load_players(&conn, tournament_id)
}

#[tauri::command]
pub fn remove_player(db: State<AppDb>, player_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    remove_player_impl(&mut conn, player_id)
}

pub fn remove_player_impl(conn: &mut Connection, pid: i64) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    let team_ids: Vec<i64> = {
        let mut s = tx.prepare(
            "SELECT DISTINCT team_id FROM team_members WHERE player_id = ?1
             UNION SELECT id FROM teams WHERE player_a_id = ?1 OR player_b_id = ?1")?;
        s.query_map(params![pid], |r| r.get::<_, i64>(0))?.collect::<Result<_, _>>()?
    };
    for tid in &team_ids {
        let playing: i64 = tx.query_row(
            "SELECT COUNT(*) FROM matches WHERE (team_a_id = ?1 OR team_b_id = ?1) AND status = 'playing'",
            params![tid], |r| r.get(0))?;
        if playing > 0 { return Err(DbError::Validation("Essa pessoa tem uma partida a jogar.".into())); }
        tx.execute("DELETE FROM matches WHERE team_a_id = ?1 OR team_b_id = ?1", params![tid])?;
        tx.execute("DELETE FROM partnerships WHERE team_id = ?1", params![tid])?;
        tx.execute("DELETE FROM team_members WHERE team_id = ?1", params![tid])?;
        tx.execute("DELETE FROM teams WHERE id = ?1", params![tid])?;
    }
    tx.execute("DELETE FROM team_members WHERE player_id = ?1", params![pid])?;
    let n = tx.execute("DELETE FROM players WHERE id = ?1", params![pid])?;
    if n == 0 { return Err(DbError::NotFound); }
    crate::db::audit(&tx, "admin", "remove_player", "player", Some(pid), None);
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn withdraw_player(db: State<AppDb>, player_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    withdraw_player_impl(&mut conn, player_id)
}

pub fn withdraw_player_impl(conn: &mut Connection, player_id: i64) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    tx.execute("UPDATE players SET withdrawn = 1 WHERE id = ?1", params![player_id])?;
    crate::db::audit(&tx, "admin", "withdraw_player", "player", Some(player_id), None);
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn set_player_pot(db: State<AppDb>, player_id: i64, pot: u32) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    conn.execute("UPDATE players SET pot = ?1 WHERE id = ?2", params![pot, player_id])?;
    crate::db::audit(&conn, "admin", "set_player_pot", "player", Some(player_id), Some(&format!("pot={}", pot)));
    Ok(())
}

#[tauri::command]
pub fn set_player_preference(db: State<AppDb>, player_id: i64, pref_type: String, target_id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    if pref_type != "must_play_with" && pref_type != "must_not_play_with" {
        return Err(DbError::Validation("Tipo de preferência inválido".into()));
    }
    conn.execute("INSERT OR IGNORE INTO player_draw_prefs (player_id, pref_type, target_id) VALUES (?1, ?2, ?3)",
        params![player_id, pref_type, target_id])?;
    Ok(())
}

#[tauri::command]
pub fn remove_player_preference(db: State<AppDb>, player_id: i64, pref_type: String, target_id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    conn.execute("DELETE FROM player_draw_prefs WHERE player_id = ?1 AND pref_type = ?2 AND target_id = ?3",
        params![player_id, pref_type, target_id])?;
    Ok(())
}

#[derive(Debug, Deserialize)]
pub struct ApplyPenaltyInput {
    pub entity: String,
    pub entity_id: i64,
    pub points: i32,
    pub reason: String,
}

#[tauri::command]
pub fn apply_penalty(db: State<AppDb>, input: ApplyPenaltyInput) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let tx = conn.transaction()?;
    if input.entity == "team" {
        tx.execute("UPDATE teams SET penalty_points = penalty_points + ?1 WHERE id = ?2",
            params![input.points, input.entity_id])?;
    } else if input.entity == "player" {
        tx.execute("UPDATE players SET penalty_points = penalty_points + ?1 WHERE id = ?2",
            params![input.points, input.entity_id])?;
    } else {
        return Err(DbError::Validation("Entidade deve ser 'team' ou 'player'".into()));
    }
    crate::db::audit(&tx, "admin", "apply_penalty", &input.entity, Some(input.entity_id),
        Some(&format!("{} pts: {}", input.points, input.reason)));
    tx.commit()?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
//  TEAM CRUD + SUBSTITUTION
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Serialize)]
pub struct TeamMember { pub player_id: i64, pub name: String, pub slot: u32 }

#[derive(Debug, Serialize)]
pub struct TeamWithPlayers { pub team: Team, pub members: Vec<TeamMember> }

fn load_team_full(conn: &Connection, team_id: i64) -> Result<TeamWithPlayers, DbError> {
    let team = conn.query_row(&format!("SELECT {} FROM teams WHERE id = ?1", TEAM_COLS), params![team_id], row_team)
        .optional()?.ok_or(DbError::NotFound)?;
    let mut s = conn.prepare(
        "SELECT tm.player_id, tm.slot, p.name FROM team_members tm
         JOIN players p ON p.id = tm.player_id WHERE tm.team_id = ?1 ORDER BY tm.slot")?;
    let members = s.query_map(params![team_id], |r| Ok(TeamMember { player_id: r.get(0)?, slot: r.get(1)?, name: r.get(2)? }))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(TeamWithPlayers { team, members })
}

#[tauri::command]
pub fn add_team(db: State<AppDb>, tournament_id: i64, player_names: Vec<String>, team_name: Option<String>) -> Result<TeamWithPlayers, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    add_team_impl(&mut conn, tournament_id, player_names, team_name)
}

pub fn add_team_impl(conn: &mut Connection, tid: i64, player_names: Vec<String>, team_name: Option<String>) -> Result<TeamWithPlayers, DbError> {
    let (mode, status): (String, String) = conn.query_row(
        "SELECT mode, status FROM tournaments WHERE id = ?1", params![tid],
        |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or(DbError::NotFound)?;
    if presets::is_individual(&mode) {
        return Err(DbError::Validation("Este formato sorteia as equipas.".into()));
    }
    if status == TournamentStatus::Finished.as_str() || status == TournamentStatus::Aborted.as_str() {
        return Err(DbError::Validation("Torneio já terminou.".into()));
    }
    let (size, _, behavior) = cfg(conn, tid)?;
    if status == TournamentStatus::Running.as_str() {
        if presets::is_closed(&mode) { return Err(DbError::Validation("Quadro fechado.".into())); }
        if !behavior.late_registration { return Err(DbError::Validation("Inscrições fechadas.".into())); }
    }
    if player_names.len() != size as usize {
        return Err(DbError::Validation(format!("Esta equipa precisa de exatamente {} pessoa(s)", size)));
    }
    let label = match team_name { Some(n) if !n.trim().is_empty() => Some(validate_name(&n, 100, "Nome da equipa")?), _ => None };
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    for (i, n) in player_names.iter().enumerate() {
        let v = validate_name(n, 100, &format!("Pessoa {}", i + 1))?;
        if !seen.insert(v.to_lowercase()) { return Err(DbError::Validation("Nomes repetidos na mesma equipa".into())); }
        names.push(v);
    }
    let tx = conn.transaction()?;
    let mut ids = Vec::new();
    for n in &names {
        tx.execute("INSERT INTO players (tournament_id, name) VALUES (?1, ?2)", params![tid, n])?;
        ids.push(tx.last_insert_rowid());
    }
    let team_id = insert_team(&tx, tid, label.as_deref(), &ids, 1, None)?;
    crate::db::audit(&tx, "admin", "add_team", "team", Some(team_id), Some(label.as_deref().unwrap_or(&names.join(" & "))));
    tx.commit()?;
    load_team_full(conn, team_id)
}

#[tauri::command]
pub fn add_team_pair(db: State<AppDb>, tournament_id: i64, player_a_name: String, player_b_name: String) -> Result<TeamWithPlayers, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    add_team_impl(&mut conn, tournament_id, vec![player_a_name, player_b_name], None)
}

#[tauri::command]
pub fn update_team(db: State<AppDb>, team_id: i64, name: Option<String>, player_names: Option<Vec<String>>) -> Result<TeamWithPlayers, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    update_team_impl(&mut conn, team_id, name, player_names)
}

pub fn update_team_impl(conn: &mut Connection, team_id: i64, name: Option<String>, player_names: Option<Vec<String>>) -> Result<TeamWithPlayers, DbError> {
    let team = conn.query_row(&format!("SELECT {} FROM teams WHERE id = ?1", TEAM_COLS), params![team_id], row_team)
        .optional()?.ok_or(DbError::NotFound)?;
    let tid = team.tournament_id;
    let (size, _, _) = cfg(conn, tid)?;
    let tx = conn.transaction()?;
    if let Some(n) = &name {
        let label = if n.trim().is_empty() { None } else { Some(validate_name(n, 100, "Nome da equipa")?) };
        tx.execute("UPDATE teams SET name = ?1 WHERE id = ?2", params![label, team_id])?;
    }
    if let Some(names) = player_names {
        if names.len() != size as usize {
            return Err(DbError::Validation(format!("Esta equipa precisa de exatamente {} pessoa(s)", size)));
        }
        let games: i64 = tx.query_row("SELECT COUNT(*) FROM matches WHERE team_a_id = ?1 OR team_b_id = ?1", params![team_id], |r| r.get(0))?;
        if games > 0 { return Err(DbError::Validation("Esta equipa já tem jogos.".into())); }
        let mut seen = HashSet::new();
        let mut clean = Vec::new();
        for (i, n) in names.iter().enumerate() {
            let v = validate_name(n, 100, &format!("Pessoa {}", i + 1))?;
            if !seen.insert(v.to_lowercase()) { return Err(DbError::Validation("Nomes repetidos".into())); }
            clean.push(v);
        }
        let old = member_ids(&tx, team_id)?;
        tx.execute("DELETE FROM team_members WHERE team_id = ?1", params![team_id])?;
        for pid in &old {
            let other: i64 = tx.query_row("SELECT COUNT(*) FROM team_members WHERE player_id = ?1", params![pid], |r| r.get(0))?;
            if other == 0 { tx.execute("DELETE FROM players WHERE id = ?1", params![pid])?; }
        }
        let mut ids = Vec::new();
        for n in &clean {
            tx.execute("INSERT INTO players (tournament_id, name) VALUES (?1, ?2)", params![tid, n])?;
            ids.push(tx.last_insert_rowid());
        }
        for (i, pid) in ids.iter().enumerate() {
            tx.execute("INSERT INTO team_members (team_id, player_id, slot) VALUES (?1, ?2, ?3)", params![team_id, pid, (i + 1) as i64])?;
        }
        tx.execute("UPDATE teams SET player_a_id = ?1, player_b_id = ?2 WHERE id = ?3",
            params![ids[0], ids.get(1).copied(), team_id])?;
    }
    crate::db::audit(&tx, "admin", "update_team", "team", Some(team_id), None);
    tx.commit()?;
    load_team_full(conn, team_id)
}

#[tauri::command]
pub fn list_teams(db: State<AppDb>, tournament_id: i64) -> Result<Vec<TeamWithPlayers>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_teams_impl(&conn, tournament_id)
}

pub fn list_teams_impl(conn: &Connection, tid: i64) -> Result<Vec<TeamWithPlayers>, DbError> {
    let mode: String = conn.query_row("SELECT mode FROM tournaments WHERE id = ?1", params![tid], |r| r.get(0))
        .optional()?.ok_or(DbError::NotFound)?;
    let (_, scoring, _) = cfg(conn, tid)?;
    let mut by_team: HashMap<i64, Vec<TeamMember>> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT tm.team_id, tm.player_id, tm.slot, p.name FROM team_members tm
             JOIN players p ON p.id = tm.player_id JOIN teams t ON t.id = tm.team_id
             WHERE t.tournament_id = ?1 ORDER BY tm.team_id, tm.slot")?;
        let rows = s.query_map(params![tid], |r| Ok((r.get::<_, i64>(0)?, TeamMember { player_id: r.get(1)?, slot: r.get(2)?, name: r.get(3)? })))?;
        for row in rows { let (k, m) = row?; by_team.entry(k).or_default().push(m); }
    }
    let mut s = conn.prepare(&format!("SELECT {} FROM teams WHERE tournament_id = ?1 AND withdrawn = 0 ORDER BY {}", TEAM_COLS, order_clause(&scoring, &mode)))?;
    let rows = s.query_map(params![tid], row_team)?;
    let mut out = Vec::new();
    for row in rows {
        let team = row?;
        let members = by_team.remove(&team.id).unwrap_or_default();
        out.push(TeamWithPlayers { team, members });
    }
    Ok(out)
}

#[tauri::command]
pub fn remove_team(db: State<AppDb>, team_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    remove_team_impl(&mut conn, team_id)
}

pub fn remove_team_impl(conn: &mut Connection, team_id: i64) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    let playing: i64 = tx.query_row(
        "SELECT COUNT(*) FROM matches WHERE (team_a_id = ?1 OR team_b_id = ?1) AND status = 'playing'",
        params![team_id], |r| r.get(0))?;
    if playing > 0 { return Err(DbError::Validation("Equipa com partida a jogar.".into())); }
    tx.execute("DELETE FROM matches WHERE team_a_id = ?1 OR team_b_id = ?1", params![team_id])?;
    tx.execute("DELETE FROM partnerships WHERE team_id = ?1", params![team_id])?;
    tx.execute("DELETE FROM team_members WHERE team_id = ?1", params![team_id])?;
    let n = tx.execute("DELETE FROM teams WHERE id = ?1", params![team_id])?;
    if n == 0 { return Err(DbError::NotFound); }
    crate::db::audit(&tx, "admin", "remove_team", "team", Some(team_id), None);
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn withdraw_team(db: State<AppDb>, team_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    withdraw_team_impl(&mut conn, team_id)
}

pub fn withdraw_team_impl(conn: &mut Connection, team_id: i64) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    tx.execute("UPDATE teams SET withdrawn = 1 WHERE id = ?1", params![team_id])?;
    tx.execute("UPDATE matches SET status = 'finished', result_type = 'withdrawal', score_a = 0, score_b = 0 WHERE team_a_id = ?1 AND status IN ('draft', 'pending', 'playing')", params![team_id])?;
    tx.execute("UPDATE matches SET status = 'finished', result_type = 'withdrawal', score_a = 0, score_b = 0 WHERE team_b_id = ?1 AND status IN ('draft', 'pending', 'playing')", params![team_id])?;
    crate::db::audit(&tx, "admin", "withdraw_team", "team", Some(team_id), None);
    tx.commit()?;
    Ok(())
}

/// Phase 2: Substitute a player mid-tournament, preserving team history.
#[tauri::command]
pub fn substitute_player(db: State<AppDb>, team_id: i64, old_player_id: i64, new_player_name: String) -> Result<TeamWithPlayers, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    substitute_player_impl(&mut conn, team_id, old_player_id, new_player_name)
}

pub fn substitute_player_impl(conn: &mut Connection, team_id: i64, old_player_id: i64, new_player_name: String) -> Result<TeamWithPlayers, DbError> {
    let name = validate_name(&new_player_name, 100, "Nome")?;
    let tx = conn.transaction()?;
    let slot: Option<i64> = tx.query_row(
        "SELECT slot FROM team_members WHERE team_id = ?1 AND player_id = ?2",
        params![team_id, old_player_id], |r| r.get(0)).optional()?;
    if slot.is_none() { return Err(DbError::Validation("Jogador não encontrado nesta equipa".into())); }
    let slot = slot.unwrap();
    let tid: i64 = tx.query_row("SELECT tournament_id FROM teams WHERE id = ?1", params![team_id], |r| r.get(0))?;
    tx.execute("INSERT INTO players (tournament_id, name) VALUES (?1, ?2)", params![tid, &name])?;
    let new_player_id = tx.last_insert_rowid();
    tx.execute("UPDATE team_members SET player_id = ?1 WHERE team_id = ?2 AND slot = ?3",
        params![new_player_id, team_id, slot])?;
    let (pa, pb): (i64, Option<i64>) = tx.query_row(
        "SELECT player_a_id, player_b_id FROM teams WHERE id = ?1", params![team_id],
        |r| Ok((r.get(0)?, r.get(1)?)))?;
    if pa == old_player_id {
        tx.execute("UPDATE teams SET player_a_id = ?1 WHERE id = ?2", params![new_player_id, team_id])?;
    } else if pb == Some(old_player_id) {
        tx.execute("UPDATE teams SET player_b_id = ?1 WHERE id = ?2", params![new_player_id, team_id])?;
    }
    let old_player_teams: i64 = tx.query_row("SELECT COUNT(*) FROM team_members WHERE player_id = ?1", params![old_player_id], |r| r.get(0))?;
    if old_player_teams == 0 {
        tx.execute("DELETE FROM players WHERE id = ?1", params![old_player_id])?;
    }
    crate::db::audit(&tx, "admin", "substitute_player", "team", Some(team_id),
        Some(&format!("old={} new={}", old_player_id, new_player_id)));
    tx.commit()?;
    load_team_full(conn, team_id)
}

// ═══════════════════════════════════════════════════════════════════════════
//  MATCHES: LIST / START / NEXT ROUND
// ═══════════════════════════════════════════════════════════════════════════

pub fn list_matches_impl(conn: &Connection, tid: i64) -> Result<Vec<Match>, DbError> {
    let mut s = conn.prepare(&format!(
        "SELECT {} FROM matches WHERE tournament_id = ?1
         ORDER BY round, COALESCE(bracket_position, table_no), table_no, id", MATCH_COLS))?;
    s.query_map(params![tid], row_match)?.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

#[tauri::command]
pub fn list_matches(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Match>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_matches_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn start_tournament(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Match>, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    start_tournament_impl(&mut conn, tournament_id)
}

pub fn start_tournament_impl(conn: &mut Connection, tid: i64) -> Result<Vec<Match>, DbError> {
    let stage_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM tournament_stages WHERE tournament_id = ?1", params![tid], |r| r.get(0))?;
    if stage_count > 0 {
        return start_stage_impl(conn, tid, 0);
    }
    start_single_stage_impl(conn, tid)
}

fn start_single_stage_impl(conn: &mut Connection, tid: i64) -> Result<Vec<Match>, DbError> {
    let (mode, status, seed): (String, String, u64) = conn.query_row(
        "SELECT mode, status, seed FROM tournaments WHERE id = ?1", params![tid],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?.ok_or(DbError::NotFound)?;
    if status != TournamentStatus::Registration.as_str() { return Err(DbError::Validation("Torneio já arrancou".into())); }
    let (team_size, _, behavior) = cfg(conn, tid)?;
    let size = team_size as usize;
    let players = load_players(conn, tid)?;
    let (_must_play, _must_not) = load_preferences(conn, tid)?;
    let tx = conn.transaction()?;
    match mode.as_str() {
        "fixed_pairs" => {
            if load_teams(&tx, tid)?.len() < 2 {
                return Err(DbError::Validation("Precisas de pelo menos 2 equipas".into()));
            }
        }
        "random_once" | "rotating" => {
            if players.len() < size * 2 || players.len() % size != 0 {
                return Err(DbError::Validation(format!("Precisas de um múltiplo de {} pessoas. Tens {}.", size, players.len())));
            }
            let groups = if behavior.draw_order == DrawOrder::Pots {
                group_people_pots(&players, size, seed)
            } else {
                group_people(&players, size, behavior.draw_order, seed)
            };
            for g in groups { insert_team(&tx, tid, None, &g, 1, None)?; }
        }
        "knockout" | "league" => {
            if load_teams(&tx, tid)?.len() < 2 {
                if players.len() < size * 2 || players.len() % size != 0 {
                    return Err(DbError::Validation(format!("Inscreve equipas, ou um múltiplo de {} pessoas.", size)));
                }
                for g in group_people(&players, size, behavior.draw_order, seed) {
                    insert_team(&tx, tid, None, &g, 1, None)?;
                }
            }
        }
        _ => return Err(DbError::Validation(format!("Formato inválido: {}", mode))),
    }
    let teams = load_teams(&tx, tid)?;
    match mode.as_str() {
        "knockout" => {
            let ids: Vec<i64> = teams.iter().map(|t| t.id).collect();
            let bsize = ids.len().next_power_of_two();
            for bm in generate_bracket(&ids) {
                let w = bm.winner_id;
                tx.execute(
                    "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status, score_a, score_b, result_type, finished_at)
                     VALUES (?1, 1, ?2, 0, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![tid, bm.position, bm.team_a_id.unwrap_or(0), bm.team_b_id,
                        if w.is_some() { "finished" } else { "draft" },
                        if w.is_some() && w == bm.team_a_id { Some(1) } else { None },
                        if w.is_some() && w == bm.team_b_id { Some(1) } else { None },
                        if w.is_some() { Some("bye") } else { None },
                        if w.is_some() { Some(now()?) } else { None }])?;
                if let Some(x) = w {
                    if behavior.bye_grants_win { tx.execute("UPDATE teams SET wins = wins + 1 WHERE id = ?1", params![x])?; }
                }
            }
            for r in 2..=bracket_rounds(ids.len()) {
                for pos in 0..bracket_slots(bsize, r) {
                    tx.execute(
                        "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status)
                         VALUES (?1, ?2, ?3, 0, 0, NULL, 'draft')",
                        params![tid, r, pos as u32])?;
                }
            }
            let byes: Vec<(i64, i64)> = {
                let mut s = tx.prepare(
                    "SELECT id, COALESCE(NULLIF(team_a_id, 0), team_b_id) FROM matches
                     WHERE tournament_id = ?1 AND round = 1 AND result_type = 'bye'")?;
                s.query_map(params![tid], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
            };
            for (mid, w) in byes { propagate_bracket_winner(&tx, tid, mid, w)?; }
        }
        "league" => {
            let ids: Vec<i64> = teams.iter().map(|t| t.id).collect();
            let config: serde_json::Value = serde_json::from_str(
                &tx.query_row("SELECT config_json FROM tournaments WHERE id = ?1", params![tid], |r| r.get::<_, String>(0)).unwrap_or_default()
            ).unwrap_or(serde_json::json!({}));
            let turns = config.get("league_turns").and_then(|x| x.as_u64()).unwrap_or(1) as u32;
            for (round, a, b) in generate_round_robin(&ids, turns) {
                tx.execute(
                    "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, result_type, score_a)
                     VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6, ?7)",
                    params![tid, round, a, b,
                        if b.is_some() { "draft" } else { "finished" },
                        if b.is_none() { Some("bye") } else { None },
                        if b.is_none() { Some(1) } else { None }])?;
                if b.is_none() && behavior.bye_grants_win {
                    tx.execute("UPDATE teams SET wins = wins + 1 WHERE id = ?1", params![a])?;
                }
            }
        }
        _ => {
            let played_history = played_player_pairs(&tx, tid)?;
            let (pairs, bye) = match behavior.pairing {
                Pairing::Level => pair_by_level_opts(&teams, &played_history, 1, behavior.rematch_cooldown),
                Pairing::Random => pair_random(&teams, &played_history, 1, behavior.rematch_cooldown, seed),
                _ => pair_by_level_opts(&teams, &played_history, 1, behavior.rematch_cooldown),
            };
            for (a, b) in pairs {
                tx.execute(
                    "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status)
                     VALUES (?1, 1, 0, ?2, ?3, 'draft')",
                    params![tid, a, b])?;
            }
            if let Some(b) = bye {
                tx.execute(
                    "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, score_a, status, result_type)
                     VALUES (?1, 1, 0, ?2, NULL, 1, 'finished', 'bye')",
                    params![tid, b])?;
                if behavior.bye_grants_win {
                    tx.execute("UPDATE teams SET wins = wins + 1 WHERE id = ?1", params![b])?;
                    if mode == "rotating" {
                        for pid in member_ids(&tx, b)? {
                            tx.execute("UPDATE players SET wins = wins + 1 WHERE id = ?1", params![pid])?;
                        }
                    }
                }
            }
        }
    }
    tx.execute("UPDATE tournaments SET status = ?1 WHERE id = ?2", params![TournamentStatus::Running.as_str(), tid])?;
    crate::db::audit(&tx, "admin", "start_tournament", "tournament", Some(tid), None);
    let out = list_matches_impl(&tx, tid)?;
    tx.commit()?;
    Ok(out)
}

#[tauri::command]
pub fn next_round(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Match>, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    next_round_impl(&mut conn, tournament_id)
}

pub fn next_round_impl(conn: &mut Connection, tid: i64) -> Result<Vec<Match>, DbError> {
    let (mode, status, seed): (String, String, u64) = conn.query_row(
        "SELECT mode, status, seed FROM tournaments WHERE id = ?1", params![tid],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?.ok_or(DbError::NotFound)?;
    let (_, scoring, behavior) = cfg(conn, tid)?;
    if status != TournamentStatus::Running.as_str() { return Err(DbError::Validation("Torneio não está a decorrer".into())); }
    if mode == "knockout" || mode == "league" { return Err(DbError::Validation("Formato não usa rondas manuais".into())); }
    let left: i64 = conn.query_row("SELECT COUNT(*) FROM matches WHERE tournament_id = ?1 AND status != 'finished'", params![tid], |r| r.get(0))?;
    if left > 0 { return Err(DbError::Validation(format!("{} partida(s) por terminar", left))); }
    if victory_reached(conn, tid, &mode, &scoring)? {
        conn.execute("UPDATE tournaments SET status = ?1, finished_at = ?2 WHERE id = ?3",
            params![TournamentStatus::Finished.as_str(), now()?, tid])?;
        return Err(DbError::Validation("Torneio terminou".into()));
    }
    let current: u32 = conn.query_row("SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1", params![tid], |r| r.get(0))?;
    let next = current + 1;
    let tx = conn.transaction()?;
    let players = load_players(&tx, tid)?;
    let size = scoring.unit as usize;
    let (must_play, must_not) = load_preferences(&tx, tid)?;
    let played_history = played_player_pairs(&tx, tid)?;
    if mode == "rotating" {
        let mut partnerships: HashSet<(i64, i64)> = HashSet::new();
        {
            let mut s = tx.prepare("SELECT player_a_id, player_b_id FROM partnerships WHERE tournament_id = ?1")?;
            let rows = s.query_map(params![tid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
            for row in rows { let (a, b) = row?; partnerships.insert(canonical(a, b)); }
        }
        let (groups, _bye_group) = form_teams_with_constraints(&players, size, seed.wrapping_add(next as u64 * 104729), &partnerships, &must_play, &must_not);
        let wins: HashMap<i64, u32> = players.iter().map(|p| (p.id, p.wins)).collect();
        let (pairs, bye) = pair_groups_opts(&groups, &wins, &played_history, next, behavior.rematch_cooldown, behavior.pairing == Pairing::Level, seed.wrapping_add(next as u64 * 104729));
        for (ga, gb) in pairs {
            let t1 = insert_team(&tx, tid, None, &ga, next, None)?;
            let t2 = insert_team(&tx, tid, None, &gb, next, None)?;
            if ga.len() == 2 {
                tx.execute("INSERT INTO partnerships (tournament_id, player_a_id, player_b_id, round, team_id) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![tid, ga[0], ga[1], next, t1])?;
            }
            if gb.len() == 2 {
                tx.execute("INSERT INTO partnerships (tournament_id, player_a_id, player_b_id, round, team_id) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![tid, gb[0], gb[1], next, t2])?;
            }
            tx.execute("INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status) VALUES (?1, ?2, 0, ?3, ?4, 'draft')",
                params![tid, next, t1, t2])?;
        }
        if let Some(g) = bye {
            let t = insert_team(&tx, tid, None, &g, next, None)?;
            tx.execute("INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, score_a, status, result_type) VALUES (?1, ?2, 0, ?3, NULL, 1, 'finished', 'bye')",
                params![tid, next, t])?;
            if behavior.bye_grants_win {
                tx.execute("UPDATE teams SET wins = wins + 1 WHERE id = ?1", params![t])?;
                for id in &g { tx.execute("UPDATE players SET wins = wins + 1 WHERE id = ?1", params![id])?; }
            }
        }
    } else {
        let teams = load_teams(&tx, tid)?;
        let (pairs, bye) = match behavior.pairing {
            Pairing::Level => pair_by_level_opts(&teams, &played_history, next, behavior.rematch_cooldown),
            Pairing::Random => pair_random(&teams, &played_history, next, behavior.rematch_cooldown, seed.wrapping_add(next as u64 * 7919)),
            Pairing::Mexicano => {
                let (m_pairs, m_bye) = generate_mexicano_round(&players, &played_history, next, behavior.rematch_cooldown);
                let mut out = Vec::new();
                for ((p1, p4), (p2, p3)) in m_pairs {
                    let t1 = insert_team(&tx, tid, None, &[p1, p4], next, None)?;
                    let t2 = insert_team(&tx, tid, None, &[p2, p3], next, None)?;
                    tx.execute("INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status) VALUES (?1, ?2, 0, ?3, ?4, 'draft')",
                        params![tid, next, t1, t2])?;
                    out.push((t1, t2));
                }
                (out, m_bye)
            }
            Pairing::Americano => {
                let (a_pairs, a_bye) = generate_americano_round(&players, seed.wrapping_add(next as u64 * 104729));
                let mut out = Vec::new();
                for ((p1, p2), (p3, p4)) in a_pairs {
                    let t1 = insert_team(&tx, tid, None, &[p1, p2], next, None)?;
                    let t2 = insert_team(&tx, tid, None, &[p3, p4], next, None)?;
                    tx.execute("INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status) VALUES (?1, ?2, 0, ?3, ?4, 'draft')",
                        params![tid, next, t1, t2])?;
                    out.push((t1, t2));
                }
                (out, a_bye)
            }
        };
        if !matches!(behavior.pairing, Pairing::Mexicano | Pairing::Americano) {
            for (a, b) in pairs {
                tx.execute("INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status) VALUES (?1, ?2, 0, ?3, ?4, 'draft')",
                    params![tid, next, a, b])?;
            }
        }
        if let Some(b) = bye {
            if mode != "rotating" {
                tx.execute("INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, score_a, status, result_type) VALUES (?1, ?2, 0, ?3, NULL, 1, 'finished', 'bye')",
                    params![tid, next, b])?;
                if behavior.bye_grants_win { tx.execute("UPDATE teams SET wins = wins + 1 WHERE id = ?1", params![b])?; }
            } else {
                let t = insert_team(&tx, tid, None, &[b], next, None)?;
                tx.execute("INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, score_a, status, result_type) VALUES (?1, ?2, 0, ?3, NULL, 1, 'finished', 'bye')",
                    params![tid, next, t])?;
                if behavior.bye_grants_win {
                    tx.execute("UPDATE teams SET wins = wins + 1 WHERE id = ?1", params![t])?;
                    tx.execute("UPDATE players SET wins = wins + 1 WHERE id = ?1", params![b])?;
                }
            }
        }
    }
    crate::db::audit(&tx, "admin", "next_round", "tournament", Some(tid), Some(&format!("round={}", next)));
    let out = list_matches_impl(&tx, tid)?;
    tx.commit()?;
    Ok(out.into_iter().filter(|m| m.round == next).collect())
}

// ═══════════════════════════════════════════════════════════════════════════
//  PHASE 6: STAGE ENGINE
// ═══════════════════════════════════════════════════════════════════════════

pub fn start_stage_impl(conn: &mut Connection, tid: i64, stage_index: usize) -> Result<Vec<Match>, DbError> {
    let tx = conn.transaction()?;
    let matches = start_stage_tx(&tx, tid, stage_index)?;
    tx.commit()?;
    Ok(matches)
}
fn start_stage_tx(tx: &Connection, tid: i64, stage_index: usize) -> Result<Vec<Match>, DbError> {
    let stages = get_tournament_pipeline_impl(tx, tid)?;
    if stage_index >= stages.len() {
        return Err(DbError::Validation("Índice de stage inválido".into()));
    }
    let stage = &stages[stage_index];
    let stage_id: i64 = tx.query_row(
        "SELECT id FROM tournament_stages WHERE tournament_id = ?1 AND stage_index = ?2",
        params![tid, stage_index as i64], |r| r.get(0))?;

    let status: String = tx.query_row("SELECT status FROM tournaments WHERE id = ?1", params![tid], |r| r.get(0))?;
    if status != TournamentStatus::Registration.as_str() && status != TournamentStatus::Running.as_str() {
        return Err(DbError::Validation("Torneio não pode iniciar stage".into()));
    }

    let seed: u64 = tx.query_row("SELECT seed FROM tournaments WHERE id = ?1", params![tid], |r| r.get(0))?;

    // 1. FORM TEAMS based on TeamFormationRule
    let player_ids: Vec<i64> = match &stage.team_formation {
        TeamFormationRule::RegisterAll { draw_order } => {
            let players = load_players(tx, tid)?;
            let groups = group_people(&players, stage.team_size as usize, *draw_order, seed);
            let mut all = Vec::new();
            for g in groups {
                let _ = insert_team(tx, tid, None, &g, 1, Some(stage_id))?;
                all.extend(g);
            }
            all
        }
        TeamFormationRule::PromoteTopN { from_stage_index, count, tiebreakers, draw_order } => {
            let promoted = get_top_performers(tx, tid, *from_stage_index, *count, tiebreakers)?;
            let promoted_players: Vec<Player> = promoted.iter().filter_map(|pid| {
                tx.query_row("SELECT id, tournament_id, name, wins, losses, draws, points_for, points_against, pot, penalty_points FROM players WHERE id = ?1",
                    params![pid], |r| Ok(Player {
                        id: r.get(0)?, tournament_id: r.get(1)?, name: r.get(2)?,
                        wins: r.get(3)?, losses: r.get(4)?, draws: r.get(5)?,
                        points_for: r.get(6)?, points_against: r.get(7)?,
                        pot: r.get(8)?, penalty_points: r.get::<_, i32>(9).unwrap_or(0) as u32,
                    })).ok()
            }).collect();
            let groups = group_people(&promoted_players, stage.team_size as usize, *draw_order, seed);
            let mut all = Vec::new();
            for g in groups {
                insert_team(tx, tid, None, &g, 1, Some(stage_id))?;
                all.extend(g);
            }
            all
        }
        TeamFormationRule::WinnersPlusFill { from_stage_index, target_team_size, fill_from } => {
            let winners = get_stage_winners(tx, tid, *from_stage_index)?;
            let mut pool = match fill_from {
                FillPool::AllEliminatedFrom { stage_index } => get_eliminated_players(tx, tid, *stage_index)?,
                FillPool::FreshRegistrations => {
                    let all: Vec<i64> = load_players(tx, tid)?.iter().map(|p| p.id).collect();
                    let participated: HashSet<i64> = get_all_stage_participants(tx, tid)?.into_iter().collect();
                    all.into_iter().filter(|p| !participated.contains(p)).collect()
                }
                FillPool::TopEliminatedFrom { stage_index, count } => {
                    let mut elim = get_eliminated_players(tx, tid, *stage_index)?;
                    elim.truncate(*count as usize);
                    elim
                }
            };
            shuffle(&mut pool, seed);
            let mut core = winners;
            let needed = (*target_team_size as usize).saturating_sub(core.len());
            core.extend(pool.into_iter().take(needed));
            let _ = insert_team(tx, tid, None, &core, 1, Some(stage_id))?;
            core
        }
        TeamFormationRule::ConsolationFromLosers { from_stage_index, count } => {
            let losers = get_stage_losers(tx, tid, *from_stage_index)?;
            let mut pool = losers;
            if let Some(c) = count { pool.truncate(*c as usize); }
            let groups = group_people_by_ids(tx, &pool, stage.team_size as usize, seed)?;
            let mut all = Vec::new();
            for g in groups {
                insert_team(tx, tid, None, &g, 1, Some(stage_id))?;
                all.extend(g);
            }
            all
        }
        TeamFormationRule::Manual => {
            let teams = load_teams(tx, tid)?;
            teams.iter().flat_map(|t| member_ids(tx, t.id).unwrap_or_default()).collect()
        }
    };

    let matches = generate_stage_matches(tx, tid, stage_id, stage, &player_ids, seed)?;
    tx.execute("UPDATE tournament_stages SET status = 'active' WHERE id = ?1", params![stage_id])?;
    tx.execute("UPDATE tournaments SET status = ?1 WHERE id = ?2", params![TournamentStatus::Running.as_str(), tid])?;
    crate::db::audit(tx, "admin", "start_stage", "stage", Some(stage_id), Some(&stage.name));
    Ok(matches)
}
fn get_top_performers(conn: &Connection, tid: i64, from_stage_index: usize, count: u32, tiebreakers: &[Tiebreaker]) -> Result<Vec<i64>, DbError> {
    let stage_id: i64 = conn.query_row(
        "SELECT id FROM tournament_stages WHERE tournament_id = ?1 AND stage_index = ?2",
        params![tid, from_stage_index as i64], |r| r.get(0))?;
    let mut s = conn.prepare(
        "SELECT DISTINCT player_id FROM stage_participants WHERE stage_id = ?1 AND team_id IS NOT NULL")?;
    let player_ids: Vec<i64> = s.query_map(params![stage_id], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let mut performers: Vec<(i64, u32, u32, u32, u32, u32, i32)> = Vec::new();
    for pid in player_ids {
        let row: (u32, u32, u32, u32, u32, i32) = conn.query_row(
            "SELECT wins, losses, draws, points_for, points_against, penalty_points FROM players WHERE id = ?1",
            params![pid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?;
        performers.push((pid, row.0, row.2, row.1, row.3, row.4, row.5));
    }
    sort_by_tiebreakers(&mut performers, tiebreakers, |t| (t.1, t.2, t.3, t.4, t.5, t.6));
    Ok(performers.into_iter().take(count as usize).map(|p| p.0).collect())
}

fn get_stage_winners(conn: &Connection, tid: i64, from_stage_index: usize) -> Result<Vec<i64>, DbError> {
    let stage_id: i64 = conn.query_row(
        "SELECT id FROM tournament_stages WHERE tournament_id = ?1 AND stage_index = ?2",
        params![tid, from_stage_index as i64], |r| r.get(0))?;
    let mut s = conn.prepare(
        "SELECT DISTINCT tm.player_id FROM stage_participants sp
         JOIN teams t ON t.id = sp.team_id
         JOIN team_members tm ON tm.team_id = t.id
         WHERE sp.stage_id = ?1 AND t.wins > 0 AND t.losses = 0")?;
    s.query_map(params![stage_id], |r| r.get(0))?.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn get_stage_losers(conn: &Connection, tid: i64, from_stage_index: usize) -> Result<Vec<i64>, DbError> {
    let stage_id: i64 = conn.query_row(
        "SELECT id FROM tournament_stages WHERE tournament_id = ?1 AND stage_index = ?2",
        params![tid, from_stage_index as i64], |r| r.get(0))?;
    let mut s = conn.prepare(
        "SELECT DISTINCT tm.player_id FROM stage_participants sp
         JOIN teams t ON t.id = sp.team_id
         JOIN team_members tm ON tm.team_id = t.id
         WHERE sp.stage_id = ?1 AND t.losses > 0")?;
    s.query_map(params![stage_id], |r| r.get(0))?.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn get_eliminated_players(conn: &Connection, tid: i64, from_stage_index: usize) -> Result<Vec<i64>, DbError> {
    let stage_id: i64 = conn.query_row(
        "SELECT id FROM tournament_stages WHERE tournament_id = ?1 AND stage_index = ?2",
        params![tid, from_stage_index as i64], |r| r.get(0))?;
    let mut s = conn.prepare(
        "SELECT DISTINCT player_id FROM stage_participants WHERE stage_id = ?1 AND advanced_to_next = 0")?;
    s.query_map(params![stage_id], |r| r.get(0))?.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn get_all_stage_participants(conn: &Connection, tid: i64) -> Result<Vec<i64>, DbError> {
    let mut s = conn.prepare(
        "SELECT DISTINCT player_id FROM stage_participants sp
         JOIN tournament_stages ts ON ts.id = sp.stage_id
         WHERE ts.tournament_id = ?1")?;
    s.query_map(params![tid], |r| r.get(0))?.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn group_people_by_ids(conn: &Connection, ids: &[i64], size: usize, seed: u64) -> Result<Vec<Vec<i64>>, DbError> {
    let mut players: Vec<Player> = Vec::new();
    for pid in ids {
        if let Ok(p) = conn.query_row(
            "SELECT id, tournament_id, name, wins, losses, draws, points_for, points_against, pot, penalty_points FROM players WHERE id = ?1",
            params![pid], |r| Ok(Player {
                id: r.get(0)?, tournament_id: r.get(1)?, name: r.get(2)?,
                wins: r.get(3)?, losses: r.get(4)?, draws: r.get(5)?,
                points_for: r.get(6)?, points_against: r.get(7)?,
                pot: r.get(8)?, penalty_points: r.get::<_, i32>(9).unwrap_or(0) as u32,
            })) { players.push(p); }
    }
    Ok(group_people(&players, size, DrawOrder::Shuffle, seed))
}

fn generate_stage_matches(
    conn: &Connection,
    tid: i64,
    stage_id: i64,
    stage: &StageConfig,
    _player_ids: &[i64],
    _seed: u64,
) -> Result<Vec<Match>, DbError> {
    let teams = load_teams(conn, tid)?;
    let team_ids: Vec<i64> = teams.iter().map(|t| t.id).collect();
    let mode_str = stage.format.as_str();
    match mode_str {
        "knockout" => {
            let bsize = team_ids.len().next_power_of_two();
            for bm in generate_bracket(&team_ids) {
                let w = bm.winner_id;
                conn.execute(
                    "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status, score_a, score_b, result_type, finished_at, stage_id)
                     VALUES (?1, 1, ?2, 0, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    params![tid, bm.position, bm.team_a_id.unwrap_or(0), bm.team_b_id,
                        if w.is_some() { "finished" } else { "draft" },
                        if w.is_some() && w == bm.team_a_id { Some(1) } else { None },
                        if w.is_some() && w == bm.team_b_id { Some(1) } else { None },
                        if w.is_some() { Some("bye") } else { None },
                        if w.is_some() { Some(now()?) } else { None },
                        stage_id])?;
            }
            for r in 2..=bracket_rounds(team_ids.len()) {
                for pos in 0..bracket_slots(bsize, r) {
                    conn.execute(
                        "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status, stage_id)
                         VALUES (?1, ?2, ?3, 0, 0, NULL, 'draft', ?4)",
                        params![tid, r, pos as u32, stage_id])?;
                }
            }
        }
        "league" => {
            for (round, a, b) in generate_round_robin(&team_ids, 1) {
                conn.execute(
                    "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, result_type, score_a, stage_id)
                     VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![tid, round, a, b,
                        if b.is_some() { "draft" } else { "finished" },
                        if b.is_none() { Some("bye") } else { None },
                        if b.is_none() { Some(1) } else { None },
                        stage_id])?;
            }
        }
        _ => {
            // rotating/random_once/fixed_pairs: single round pairing
            let played = played_player_pairs(conn, tid)?;
            let (pairs, bye) = pair_by_level_opts(&teams, &played, 1, 0);
            for (a, b) in pairs {
                conn.execute(
                    "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage_id)
                     VALUES (?1, 1, 0, ?2, ?3, 'draft', ?4)",
                    params![tid, a, b, stage_id])?;
            }
            if let Some(b) = bye {
                conn.execute(
                    "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, score_a, status, result_type, stage_id)
                     VALUES (?1, 1, 0, ?2, NULL, 1, 'finished', 'bye', ?3)",
                    params![tid, b, stage_id])?;
            }
        }
    }
    list_matches_impl(conn, tid)
}

#[tauri::command]
pub fn advance_stage(db: State<AppDb>, tournament_id: i64, stage_index: usize) -> Result<Vec<i64>, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    advance_stage_impl(&mut conn, tournament_id, stage_index)
}

pub fn advance_stage_impl(conn: &mut Connection, tid: i64, stage_index: usize) -> Result<Vec<i64>, DbError> {
    let stages = get_tournament_pipeline_impl(conn, tid)?;
    if stage_index >= stages.len() {
        return Err(DbError::Validation("Índice de stage inválido".into()));
    }
    let stage = &stages[stage_index];
    let stage_id: i64 = conn.query_row(
        "SELECT id FROM tournament_stages WHERE tournament_id = ?1 AND stage_index = ?2",
        params![tid, stage_index as i64], |r| r.get(0))?;

    // Check all matches in this stage are finished
    let unfinished: i64 = conn.query_row(
        "SELECT COUNT(*) FROM matches WHERE stage_id = ?1 AND status != 'finished'",
        params![stage_id], |r| r.get(0))?;
    if unfinished > 0 {
        return Err(DbError::Validation(format!("{} partidas por terminar neste stage", unfinished)));
    }

    let tx = conn.transaction()?;
    let advanced = evaluate_advancement(&tx, tid, stage_id, &stage.advancement)?;

    // Mark advanced players
    for pid in &advanced {
        tx.execute(
            "UPDATE stage_participants SET advanced_to_next = 1 WHERE stage_id = ?1 AND player_id = ?2",
            params![stage_id, pid])?;
    }
    tx.execute("UPDATE tournament_stages SET status = 'completed' WHERE id = ?1", params![stage_id])?;

    // Auto-start next stage if exists
    if stage_index + 1 < stages.len() {
        let _ = start_stage_tx(&tx, tid, stage_index + 1)?;
    } else {
        // Last stage completed → tournament finished
        tx.execute("UPDATE tournaments SET status = ?1, finished_at = ?2 WHERE id = ?3",
            params![TournamentStatus::Finished.as_str(), now()?, tid])?;
    }
    crate::db::audit(&tx, "admin", "advance_stage", "stage", Some(stage_id),
        Some(&format!("advanced={}", advanced.len())));
    tx.commit()?;
    Ok(advanced)
}

fn evaluate_advancement(conn: &Connection, tid: i64, stage_id: i64, rule: &AdvancementRule) -> Result<Vec<i64>, DbError> {
    match rule {
        AdvancementRule::None => Ok(vec![]),
        AdvancementRule::TopN { count, tiebreakers } => {
            let mut s = conn.prepare(
                "SELECT DISTINCT player_id FROM stage_participants WHERE stage_id = ?1")?;
            let player_ids: Vec<i64> = s.query_map(params![stage_id], |r| r.get(0))?.collect::<Result<_, _>>()?;
            let mut performers: Vec<(i64, u32, u32, u32, u32, u32, i32)> = Vec::new();
            for pid in player_ids {
                let row: (u32, u32, u32, u32, u32, i32) = conn.query_row(
                    "SELECT wins, losses, draws, points_for, points_against, penalty_points FROM players WHERE id = ?1",
                    params![pid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?;
                performers.push((pid, row.0, row.2, row.1, row.3, row.4, row.5));
            }
            sort_by_tiebreakers(&mut performers, tiebreakers, |t| (t.1, t.2, t.3, t.4, t.5, t.6));
            Ok(performers.into_iter().take(*count as usize).map(|p| p.0).collect())
        }
        AdvancementRule::TopNPerGroup { groups: _, per_group, tiebreakers } => {
            // Simplified: treat as TopN with count = groups * per_group
            let count = per_group; // Caller should set groups appropriately
            evaluate_advancement(conn, tid, stage_id, &AdvancementRule::TopN { count: *count, tiebreakers: tiebreakers.clone() })
        }
        AdvancementRule::WinningTeam => {
            let mut s = conn.prepare(
                "SELECT DISTINCT tm.player_id FROM stage_participants sp
                 JOIN teams t ON t.id = sp.team_id
                 JOIN team_members tm ON tm.team_id = t.id
                 WHERE sp.stage_id = ?1 AND t.wins > 0 AND t.losses = 0")?;
            s.query_map(params![stage_id], |r| r.get(0))?.collect::<Result<Vec<_>, _>>().map_err(Into::into)
        }
    }
}

#[tauri::command]
pub fn check_team_readiness(db: State<AppDb>, team_id: i64, stage_id: i64) -> Result<ReadinessReport, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let scheduling = load_stage_scheduling(&conn, stage_id)?;
    let now_ts = now()?;
    evaluate_readiness(&conn, team_id, stage_id, &scheduling, now_ts)
}

fn load_stage_scheduling(conn: &Connection, stage_id: i64) -> Result<SchedulingPolicy, DbError> {
    let json: String = conn.query_row(
        "SELECT scheduling_json FROM tournament_stages WHERE id = ?1", params![stage_id], |r| r.get(0))?;
    Ok(serde_json::from_str(&json).unwrap_or_default())
}

pub fn evaluate_readiness(conn: &Connection, team_id: i64, stage_id: i64, policy: &SchedulingPolicy, now_ts: i64) -> Result<ReadinessReport, DbError> {
    if !policy.enabled || policy.conditions.is_empty() {
        return Ok(ReadinessReport { ready: true, blocking: vec![], waiting_for: None });
    }
    let mut blocking = Vec::new();
    for cond in &policy.conditions {
        let satisfied = match cond {
            ReadinessCondition::MinTournamentGamesElapsed { count } => {
                let last_finish: Option<i64> = conn.query_row(
                    "SELECT MAX(finished_at) FROM matches WHERE (team_a_id = ?1 OR team_b_id = ?1) AND finished_at IS NOT NULL",
                    params![team_id], |r| r.get(0)).optional()?;
                let last_ts = last_finish.unwrap_or(0);
                let tid: i64 = conn.query_row("SELECT tournament_id FROM tournament_stages WHERE id = ?1", params![stage_id], |r| r.get(0))?;
                let games_since: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM matches WHERE finished_at > ?1 AND tournament_id = ?2",
                    params![last_ts, tid], |r| r.get(0))?;
                if games_since < *count as i64 {
                    blocking.push(format!("falta(m) {} jogo(s) globais (atual: {})", count, games_since));
                    false
                } else { true }
            }
            ReadinessCondition::MinMinutesElapsed { minutes } => {
                let last_finish: Option<i64> = conn.query_row(
                    "SELECT MAX(finished_at) FROM matches WHERE (team_a_id = ?1 OR team_b_id = ?1) AND finished_at IS NOT NULL",
                    params![team_id], |r| r.get(0)).optional()?;
                let elapsed_mins = last_finish.map(|f| (now_ts - f) / 60).unwrap_or(i64::MAX);
                if elapsed_mins < *minutes as i64 {
                    blocking.push(format!("falta(m) {} min (passaram {})", minutes, elapsed_mins));
                    false
                } else { true }
            }
            ReadinessCondition::MinDistinctOpponentsPlayed { count } => {
                let last_finish: Option<i64> = conn.query_row(
                    "SELECT MAX(finished_at) FROM matches WHERE (team_a_id = ?1 OR team_b_id = ?1) AND finished_at IS NOT NULL",
                    params![team_id], |r| r.get(0)).optional()?;
                let last_ts = last_finish.unwrap_or(0);
                let opponents: i64 = conn.query_row(
                    "SELECT COUNT(DISTINCT CASE WHEN team_a_id = ?1 THEN team_b_id ELSE team_a_id END)
                     FROM matches WHERE finished_at > ?2 AND (team_a_id = ?1 OR team_b_id = ?1)",
                    params![team_id, last_ts], |r| r.get(0))?;
                if opponents < *count as i64 {
                    blocking.push(format!("falta(m) {} adversários diferentes (atual: {})", count, opponents));
                    false
                } else { true }
            }
            ReadinessCondition::AllOtherTablesBusyFirst => {
                let tid: i64 = conn.query_row("SELECT tournament_id FROM tournament_stages WHERE id = ?1", params![stage_id], |r| r.get(0))?;
                let free_others: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM tables WHERE tournament_id = ?1 AND is_active = 1
                     AND id NOT IN (SELECT table_id FROM matches WHERE tournament_id = ?1 AND status = 'playing' AND table_id IS NOT NULL)
                     AND id NOT IN (SELECT table_id FROM matches WHERE tournament_id = ?1 AND team_a_id = ?2 AND status = 'pending')",
                    params![tid, team_id], |r| r.get(0))?;
                if free_others > 0 {
                    blocking.push(format!("{} mesa(s) livre(s) antes", free_others));
                    false
                } else { true }
            }
            ReadinessCondition::ManualApprovalRequired => {
                let approved: bool = conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM stage_participants WHERE stage_id = ?1 AND team_id = ?2 AND advanced_to_next = 1)",
                    params![stage_id, team_id], |r| r.get(0))?;
                if !approved { blocking.push("aprovação manual pendente".into()); }
                approved
            }
            ReadinessCondition::ExcludeTables { table_ids } => {
                // This condition is checked at assignment time, not readiness
                let _ = table_ids;
                true
            }
        };
        if policy.logic == ConditionLogic::Any && satisfied {
            return Ok(ReadinessReport { ready: true, blocking: vec![], waiting_for: None });
        }
    }
    let ready = blocking.is_empty();
    let waiting_for = blocking.first().cloned();
    Ok(ReadinessReport {
        ready,
        blocking,
        waiting_for,
    })
}

// ═══════════════════════════════════════════════════════════════════════════
//  RESULTS: REGISTER / REVERT
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Deserialize)]
pub struct RegisterResultInput {
    pub match_id: i64,
    #[serde(default)] pub result_type: String,
    #[serde(default)] pub winner: Option<String>,
    pub score_a: Option<u32>,
    pub score_b: Option<u32>,
    #[serde(default)] pub sets: Option<Vec<(u32, u32)>>,
}

#[tauri::command]
pub fn register_result(db: State<AppDb>, input: RegisterResultInput) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    register_result_impl(&mut conn, input)
}

pub fn register_result_impl(conn: &mut Connection, input: RegisterResultInput) -> Result<(), DbError> {
    let (tid, ta, tb, status, mode): (i64, i64, Option<i64>, String, String) = conn.query_row(
        "SELECT m.tournament_id, m.team_a_id, m.team_b_id, m.status, t.mode
         FROM matches m JOIN tournaments t ON t.id = m.tournament_id WHERE m.id = ?1",
        params![input.match_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).optional()?.ok_or(DbError::NotFound)?;
    if status == "finished" { return Err(DbError::Validation("Partida já tem resultado".into())); }
    let (_, scoring, _) = cfg(conn, tid)?;
    let (sa, sb, final_result_type) = if input.result_type == "forfeit" {
        let winner = input.winner.as_deref().ok_or(DbError::Validation("Para forfeit, especifica o vencedor".into()))?;
        let forfeit_score = if scoring.mode == ScoreMode::Split { scoring.target } else { 3 };
        if winner == "a" { (forfeit_score, 0, "forfeit") }
        else if winner == "b" { (0, forfeit_score, "forfeit") }
        else { return Err(DbError::Validation("Vencedor deve ser 'a' ou 'b'".into())); }
    } else {
        if status != "playing" { return Err(DbError::Validation("Atribui mesa e começa a partida primeiro".into())); }
        if ta <= 0 { return Err(DbError::Validation("Lado A não definido".into())); }
        let tb = tb.filter(|&v| v > 0).ok_or(DbError::Validation("Adversário não definido".into()))?;
        let raw_a = input.score_a.ok_or(DbError::Validation("Falta marcador A".into()))?;
        let raw_b = input.score_b.ok_or(DbError::Validation("Falta marcador B".into()))?;
        let (sa, sb) = scoring.resolve(raw_a, raw_b, member_ids(conn, ta)?.len().max(1), member_ids(conn, tb)?.len().max(1), &mode)?;
        (sa, sb, "manual")
    };
    let finished = now()?;
    let sets_json = input.sets.map(|s| serde_json::to_string(&s).unwrap_or_default());
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE matches SET score_a = ?1, score_b = ?2, result_type = ?3, status = 'finished', finished_at = ?4, sets_json = ?5 WHERE id = ?6",
        params![sa, sb, final_result_type, finished, sets_json, input.match_id])?;
    if final_result_type == "forfeit" || sa != sb {
        let tb = tb.ok_or(DbError::Validation("Adversário não definido".into()))?;
        let (w, l, w_score, l_score) = if sa > sb { (ta, tb, sa, sb) } else { (tb, ta, sb, sa) };
        tx.execute("UPDATE teams SET wins = wins + 1, points_for = points_for + ?1, points_against = points_against + ?2 WHERE id = ?3",
            params![w_score, l_score, w])?;
        tx.execute("UPDATE teams SET losses = losses + 1, points_for = points_for + ?1, points_against = points_against + ?2 WHERE id = ?3",
            params![l_score, w_score, l])?;
        if mode == "rotating" {
            for id in member_ids(&tx, w)? {
                tx.execute("UPDATE players SET wins = wins + 1, points_for = points_for + ?1, points_against = points_against + ?2 WHERE id = ?3",
                    params![w_score, l_score, id])?;
            }
            for id in member_ids(&tx, l)? {
                tx.execute("UPDATE players SET losses = losses + 1, points_for = points_for + ?1, points_against = points_against + ?2 WHERE id = ?3",
                    params![l_score, w_score, id])?;
            }
        }
        if mode == "knockout" { propagate_bracket_winner(&tx, tid, input.match_id, w)?; }
    } else {
        let tb = tb.ok_or(DbError::Validation("Adversário não definido".into()))?;
        for t in [ta, tb] {
            tx.execute("UPDATE teams SET draws = draws + 1, points_for = points_for + ?1, points_against = points_against + ?2 WHERE id = ?3",
                params![sa, sb, t])?;
        }
        if mode == "rotating" {
            for id in member_ids(&tx, ta)? {
                tx.execute("UPDATE players SET draws = draws + 1, points_for = points_for + ?1, points_against = points_against + ?2 WHERE id = ?3",
                    params![sa, sb, id])?;
            }
            for id in member_ids(&tx, tb)? {
                tx.execute("UPDATE players SET draws = draws + 1, points_for = points_for + ?1, points_against = points_against + ?2 WHERE id = ?3",
                    params![sb, sa, id])?;
            }
        }
    }
    if presets::is_closed(&mode) {
        let left: i64 = tx.query_row("SELECT COUNT(*) FROM matches WHERE tournament_id = ?1 AND status != 'finished'", params![tid], |r| r.get(0))?;
        if left == 0 {
            tx.execute("UPDATE tournaments SET status = ?1, finished_at = ?2 WHERE id = ?3",
                params![TournamentStatus::Finished.as_str(), finished, tid])?;
        }
    }
    crate::db::audit(&tx, "admin", "register_result", "match", Some(input.match_id),
        Some(&format!("{}:{} ({})", sa, sb, final_result_type)));
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn revert_result(db: State<AppDb>, match_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    revert_result_impl(&mut conn, match_id)
}

pub fn revert_result_impl(conn: &mut Connection, mid: i64) -> Result<(), DbError> {
    let (tid, round, pos, ta, tb, sa, sb, status, mode) = conn.query_row(
        "SELECT m.tournament_id, m.round, COALESCE(m.bracket_position, m.table_no), m.team_a_id, m.team_b_id,
         m.score_a, m.score_b, m.status, t.mode
         FROM matches m JOIN tournaments t ON t.id = m.tournament_id WHERE m.id = ?1", params![mid],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, u32>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?,
            r.get::<_, Option<i64>>(4)?, r.get::<_, Option<u32>>(5)?, r.get::<_, Option<u32>>(6)?,
            r.get::<_, String>(7)?, r.get::<_, String>(8)?))).optional()?.ok_or(DbError::NotFound)?;
    if status != "finished" { return Err(DbError::Validation("Só podes reverter resultados lançados".into())); }
    let tb = tb.filter(|&v| v > 0).ok_or(DbError::Validation("Isenções não se revertem".into()))?;
    let sa = sa.ok_or(DbError::Validation("Sem pontuação".into()))?;
    let sb = sb.ok_or(DbError::Validation("Sem pontuação".into()))?;
    let (_, _, behavior) = cfg(conn, tid)?;
    if mode == "knockout" {
        let next: Option<String> = conn.query_row(
            "SELECT status FROM matches WHERE tournament_id = ?1 AND round = ?2 AND COALESCE(bracket_position, table_no) = ?3",
            params![tid, round + 1, pos / 2], |r| r.get(0)).optional()?;
        if let Some(st) = next {
            if st != "draft" { return Err(DbError::Validation("O jogo seguinte já começou".into())); }
        }
    } else if mode != "league" && !behavior.revert_any_round {
        let max: u32 = conn.query_row("SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1", params![tid], |r| r.get(0))?;
        if round != max { return Err(DbError::Validation("Só podes reverter a última ronda.".into())); }
    }
    let tx = conn.transaction()?;
    if sa == sb {
        for t in [ta, tb] {
            tx.execute("UPDATE teams SET draws = draws - 1, points_for = points_for - ?1, points_against = points_against - ?2 WHERE id = ?3",
                params![sa, sb, t])?;
        }
    } else {
        let (w, l) = if sa > sb { (ta, tb) } else { (tb, ta) };
        tx.execute("UPDATE teams SET wins = wins - 1, points_for = points_for - ?1, points_against = points_against - ?2 WHERE id = ?3",
            params![sa.max(sb), sa.min(sb), w])?;
        tx.execute("UPDATE teams SET losses = losses - 1, points_for = points_for - ?1, points_against = points_against - ?2 WHERE id = ?3",
            params![sa.min(sb), sa.max(sb), l])?;
    }
    if mode == "rotating" {
        let am = member_ids(&tx, ta)?;
        let bm = member_ids(&tx, tb)?;
        let draw = u32::from(sa == sb);
        let undo = |id: i64, w: u32, l: u32, pf: u32, pa: u32| -> Result<(), DbError> {
            tx.execute("UPDATE players SET wins = wins - ?1, losses = losses - ?2, draws = draws - ?3, points_for = points_for - ?4, points_against = points_against - ?5 WHERE id = ?6",
                params![w, l, draw, pf, pa, id])?;
            Ok(())
        };
        for id in &am { undo(*id, u32::from(sa > sb), u32::from(sa < sb), sa, sb)?; }
        for id in &bm { undo(*id, u32::from(sb > sa), u32::from(sb < sa), sb, sa)?; }
    }
    if mode == "knockout" {
        let next: Option<i64> = tx.query_row(
            "SELECT id FROM matches WHERE tournament_id = ?1 AND round = ?2 AND COALESCE(bracket_position, table_no) = ?3",
            params![tid, round + 1, pos / 2], |r| r.get(0)).optional()?;
        if let Some(nid) = next {
            if pos % 2 == 0 { tx.execute("UPDATE matches SET team_a_id = 0 WHERE id = ?1", params![nid])?; }
            else { tx.execute("UPDATE matches SET team_b_id = NULL WHERE id = ?1", params![nid])?; }
        }
    }
    if presets::is_closed(&mode) {
        tx.execute("UPDATE tournaments SET status = ?1, finished_at = NULL WHERE id = ?2",
            params![TournamentStatus::Running.as_str(), tid])?;
    }
    tx.execute("UPDATE matches SET score_a = NULL, score_b = NULL, result_type = NULL, status = 'pending', finished_at = NULL, sets_json = NULL WHERE id = ?1",
        params![mid])?;
    crate::db::audit(&tx, "admin", "revert_result", "match", Some(mid), None);
    tx.commit()?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
//  RESTART
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
pub fn restart_tournament(db: State<AppDb>, tournament_id: i64, shuffle_seed: bool) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    restart_tournament_impl(&mut conn, tournament_id, shuffle_seed)
}

pub fn restart_tournament_impl(conn: &mut Connection, tid: i64, shuffle: bool) -> Result<(), DbError> {
    let mode: String = conn.query_row("SELECT mode FROM tournaments WHERE id = ?1", params![tid], |r| r.get(0))
        .optional()?.ok_or(DbError::NotFound)?;
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM matches WHERE tournament_id = ?1", params![tid])?;
    tx.execute("DELETE FROM partnerships WHERE tournament_id = ?1", params![tid])?;
    tx.execute("DELETE FROM stage_participants WHERE stage_id IN (SELECT id FROM tournament_stages WHERE tournament_id = ?1)", params![tid])?;
    tx.execute("UPDATE tournament_stages SET status = 'pending' WHERE tournament_id = ?1", params![tid])?;
    if presets::is_individual(&mode) {
        tx.execute("DELETE FROM team_members WHERE team_id IN (SELECT id FROM teams WHERE tournament_id = ?1)", params![tid])?;
        tx.execute("DELETE FROM teams WHERE tournament_id = ?1", params![tid])?;
    } else {
        tx.execute("UPDATE teams SET wins = 0, losses = 0, draws = 0, points_for = 0, points_against = 0 WHERE tournament_id = ?1", params![tid])?;
    }
    tx.execute("UPDATE players SET wins = 0, losses = 0, draws = 0, points_for = 0, points_against = 0 WHERE tournament_id = ?1", params![tid])?;
    if shuffle {
        let s: u64 = (uuid::Uuid::new_v4().as_u128() as u64) & 0x7FFF_FFFF_FFFF_FFFF;
        tx.execute("UPDATE tournaments SET seed = ?1 WHERE id = ?2", params![s, tid])?;
    }
    tx.execute("UPDATE tournaments SET status = ?1, finished_at = NULL WHERE id = ?2",
        params![TournamentStatus::Registration.as_str(), tid])?;
    crate::db::audit(&tx, "admin", "restart_tournament", "tournament", Some(tid),
        Some(if shuffle { "shuffle=true" } else { "shuffle=false" }));
    tx.commit()?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
//  TABLE ASSIGNMENT / MATCH LIFECYCLE
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
pub fn assign_table(db: State<AppDb>, match_id: i64, table_no: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    assign_table_impl(&conn, match_id, table_no)
}

pub fn assign_table_impl(conn: &Connection, mid: i64, table: i64) -> Result<(), DbError> {
    if table <= 0 { return Err(DbError::Validation("Número de mesa inválido".into())); }
    let (tid, st, ta, tb): (i64, String, i64, Option<i64>) = conn.query_row(
        "SELECT tournament_id, status, team_a_id, team_b_id FROM matches WHERE id = ?1", params![mid],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional()?.ok_or(DbError::NotFound)?;
    if st != "draft" { return Err(DbError::Validation("Só podes atribuir mesa a jogos sem mesa".into())); }
    if ta <= 0 || tb.map_or(true, |v| v <= 0) { return Err(DbError::Validation("Este jogo aguarda participantes".into())); }
    let busy: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND table_no = ?2 AND status = 'playing')",
        params![tid, table], |r| r.get(0))?;
    if busy { return Err(DbError::Validation(format!("Mesa {} já está ocupada", table))); }
    let table_id: Option<i64> = conn.query_row(
        "SELECT id FROM tables WHERE tournament_id = ?1 AND (display_order = ?2 OR name = ?3) LIMIT 1",
        params![tid, table, format!("Mesa {}", table)], |r| r.get(0)).optional()?;
    conn.execute("UPDATE matches SET table_no = ?1, table_id = ?2, status = 'pending', assigned_at = ?3 WHERE id = ?4",
        params![table, table_id, now()?, mid])?;
    crate::db::audit(conn, "admin", "assign_table", "match", Some(mid), Some(&format!("table={}", table)));
    Ok(())
}

#[tauri::command]
pub fn unassign_table(db: State<AppDb>, match_id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    unassign_table_impl(&conn, match_id)
}

pub fn unassign_table_impl(conn: &Connection, mid: i64) -> Result<(), DbError> {
    let n = conn.execute("UPDATE matches SET table_no = 0, table_id = NULL, status = 'draft', assigned_at = NULL WHERE id = ?1 AND status = 'pending'",
        params![mid])?;
    if n == 0 { return Err(DbError::Validation("Só podes retirar mesa de jogos ainda não começados".into())); }
    crate::db::audit(conn, "admin", "unassign_table", "match", Some(mid), None);
    Ok(())
}

#[tauri::command]
pub fn start_match(db: State<AppDb>, match_id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    start_match_impl(&conn, match_id)
}

pub fn start_match_impl(conn: &Connection, mid: i64) -> Result<(), DbError> {
    let (tid, table, st): (i64, i64, String) = conn.query_row(
        "SELECT tournament_id, table_no, status FROM matches WHERE id = ?1", params![mid],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?.ok_or(DbError::NotFound)?;
    if st != "pending" { return Err(DbError::Validation("Só podes começar jogos com mesa atribuída".into())); }
    if table <= 0 { return Err(DbError::Validation("Mesa não atribuída".into())); }
    let busy: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND table_no = ?2 AND status = 'playing')",
        params![tid, table], |r| r.get(0))?;
    if busy { return Err(DbError::Validation(format!("Mesa {} já tem uma partida a jogar", table))); }
    conn.execute("UPDATE matches SET status = 'playing', started_at = ?1 WHERE id = ?2", params![now()?, mid])?;
    crate::db::audit(conn, "admin", "start_match", "match", Some(mid), None);
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
//  PHASE 4 + 6: TABLES + AUTO-ASSIGN v2
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Deserialize)]
pub struct CreateTableInput {
    pub tournament_id: i64,
    pub name: String,
    #[serde(default)] pub tags: Vec<String>,
    #[serde(default)] pub display_order: i32,
}

#[tauri::command]
pub fn create_table(db: State<AppDb>, input: CreateTableInput) -> Result<Table, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    create_table_impl(&conn, input)
}

pub fn create_table_impl(conn: &Connection, input: CreateTableInput) -> Result<Table, DbError> {
    let name = validate_name(&input.name, 100, "Nome da mesa")?;
    let _: i64 = conn.query_row("SELECT id FROM tournaments WHERE id = ?1", params![input.tournament_id], |r| r.get(0))
        .optional()?.ok_or(DbError::NotFound)?;
    let tags_json = serde_json::to_string(&input.tags).unwrap_or_else(|_| "[]".into());
    conn.execute("INSERT INTO tables (tournament_id, name, tags_json, display_order) VALUES (?1, ?2, ?3, ?4)",
        params![input.tournament_id, &name, tags_json, input.display_order])?;
    let id = conn.last_insert_rowid();
    crate::db::audit(conn, "admin", "create_table", "table", Some(id), Some(&name));
    conn.query_row(&format!("SELECT {} FROM tables WHERE id = ?1", TABLE_COLS), params![id], row_table)
        .optional()?.ok_or(DbError::NotFound)
}

#[tauri::command]
pub fn list_tables(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Table>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_tables_impl(&conn, tournament_id)
}

pub fn list_tables_impl(conn: &Connection, tid: i64) -> Result<Vec<Table>, DbError> {
    let mut s = conn.prepare(&format!("SELECT {} FROM tables WHERE tournament_id = ?1 ORDER BY display_order, id", TABLE_COLS))?;
    s.query_map(params![tid], row_table)?.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

#[derive(Debug, Deserialize)]
pub struct UpdateTableInput {
    pub name: Option<String>,
    pub tags: Option<Vec<String>>,
    pub is_active: Option<bool>,
    pub display_order: Option<i32>,
}

#[tauri::command]
pub fn update_table(db: State<AppDb>, table_id: i64, input: UpdateTableInput) -> Result<Table, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    update_table_impl(&conn, table_id, input)
}

pub fn update_table_impl(conn: &Connection, table_id: i64, input: UpdateTableInput) -> Result<Table, DbError> {
    if let Some(n) = &input.name {
        let name = validate_name(n, 100, "Nome da mesa")?;
        conn.execute("UPDATE tables SET name = ?1 WHERE id = ?2", params![name, table_id])?;
    }
    if let Some(tags) = &input.tags {
        let tags_json = serde_json::to_string(tags).unwrap_or_else(|_| "[]".into());
        conn.execute("UPDATE tables SET tags_json = ?1 WHERE id = ?2", params![tags_json, table_id])?;
    }
    if let Some(active) = input.is_active {
        conn.execute("UPDATE tables SET is_active = ?1 WHERE id = ?2", params![active as i32, table_id])?;
    }
    if let Some(order) = input.display_order {
        conn.execute("UPDATE tables SET display_order = ?1 WHERE id = ?2", params![order, table_id])?;
    }
    crate::db::audit(conn, "admin", "update_table", "table", Some(table_id), None);
    conn.query_row(&format!("SELECT {} FROM tables WHERE id = ?1", TABLE_COLS), params![table_id], row_table)
        .optional()?.ok_or(DbError::NotFound)
}

#[tauri::command]
pub fn delete_table(db: State<AppDb>, table_id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    delete_table_impl(&conn, table_id)
}

pub fn delete_table_impl(conn: &Connection, table_id: i64) -> Result<(), DbError> {
    let playing: i64 = conn.query_row(
        "SELECT COUNT(*) FROM matches WHERE table_id = ?1 AND status = 'playing'",
        params![table_id], |r| r.get(0))?;
    if playing > 0 { return Err(DbError::Validation("Mesa tem uma partida a jogar. Termina primeiro.".into())); }
    conn.execute("UPDATE matches SET table_id = NULL, table_no = 0, status = 'draft', assigned_at = NULL WHERE table_id = ?1 AND status IN ('pending', 'draft')",
        params![table_id])?;
    let n = conn.execute("DELETE FROM tables WHERE id = ?1", params![table_id])?;
    if n == 0 { return Err(DbError::NotFound); }
    crate::db::audit(conn, "admin", "delete_table", "table", Some(table_id), None);
    Ok(())
}

#[tauri::command]
pub fn promote_to_knockout_cmd(
    db: State<AppDb>,
    tournament_id: i64,
    top_per_group: u32,
    tiebreakers: Vec<Tiebreaker>,
) -> Result<Vec<i64>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    promote_to_knockout(&conn, tournament_id, top_per_group, &tiebreakers)
}

/// Phase 6: Auto-assign v2 with scheduling policies + priority rules
#[tauri::command]
pub fn auto_assign_next(db: State<AppDb>, tournament_id: i64) -> Result<Option<(i64, i64)>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    auto_assign_next_impl(&conn, tournament_id)
}

pub fn auto_assign_next_impl(conn: &Connection, tid: i64) -> Result<Option<(i64, i64)>, DbError> {
    let now_ts = now()?;
    let priority_rules = load_priority_rules(conn, tid)?;
    let free_tables: Vec<Table> = {
        let mut s = conn.prepare(&format!(
            "SELECT {} FROM tables WHERE tournament_id = ?1 AND is_active = 1 AND id NOT IN
             (SELECT table_id FROM matches WHERE tournament_id = ?1 AND status = 'playing' AND table_id IS NOT NULL)
             ORDER BY display_order, id", TABLE_COLS))?;
        s.query_map(params![tid], row_table)?.collect::<Result<Vec<_>, _>>()?
    };
    if free_tables.is_empty() { return Ok(None); }
    let max_round: u32 = conn.query_row("SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1", params![tid], |r| r.get(0))?;
    let team_size: u32 = cfg(conn, tid)?.0;
    let mut candidates: Vec<DraftCandidate> = {
        let mut s = conn.prepare(&format!(
            "SELECT {} FROM matches WHERE tournament_id = ?1 AND status = 'draft'
             AND team_a_id > 0 AND team_b_id IS NOT NULL AND team_b_id > 0
             AND table_id IS NULL
             ORDER BY round, COALESCE(bracket_position, table_no), id", MATCH_COLS))?;
        s.query_map(params![tid], |r| {
            Ok(DraftCandidate {
                match_id: r.get(0)?, tournament_id: r.get(1)?, round: r.get(2)?, table_no: r.get(3)?,
                bracket_position: r.get(4)?, team_a_id: r.get(5)?, team_b_id: r.get(6)?,
                score_a: r.get(7)?, score_b: r.get(8)?, result_type: r.get(9)?, status: r.get(10)?,
                started_at: r.get(11)?, finished_at: r.get(12)?, assigned_at: r.get(13)?,
                sets_json: r.get(14)?, stage_id: r.get(15)?,
                max_round, team_size, priority_score: 0,
            })
        })?.collect::<Result<Vec<_>, _>>()?
    };
    if candidates.is_empty() { return Ok(None); }
    // Filter by readiness (scheduling policy of the stage)
    candidates.retain(|c| {
        let policy = c.stage_id.and_then(|sid| load_stage_scheduling(conn, sid).ok()).unwrap_or_default();
        let report_a = evaluate_readiness(conn, c.team_a_id, c.stage_id.unwrap_or(0), &policy, now_ts).unwrap_or(ReadinessReport { ready: true, blocking: vec![], waiting_for: None });
        let report_b = c.team_b_id.map(|b| evaluate_readiness(conn, b, c.stage_id.unwrap_or(0), &policy, now_ts).unwrap_or(ReadinessReport { ready: true, blocking: vec![], waiting_for: None }))
            .unwrap_or(ReadinessReport { ready: true, blocking: vec![], waiting_for: None });
        report_a.ready && report_b.ready
    });
    if candidates.is_empty() { return Ok(None); }
    // Sort by priority
    candidates.sort_by(|a, b| compare_priority(conn, a, b, &priority_rules));
    let top = &candidates[0];
    for table in &free_tables {
        if table_matches_requirements(&table.tags, top.round, max_round, team_size) {
            conn.execute(
                "UPDATE matches SET table_id = ?1, table_no = ?2, status = 'pending', assigned_at = ?3 WHERE id = ?4",
                params![table.id, table.display_order, now_ts, top.match_id])?;
            crate::db::audit(conn, "admin", "auto_assign", "match", Some(top.match_id),
                Some(&format!("table={} ({})", table.id, table.name)));
            return Ok(Some((top.match_id, table.id)));
        }
    }
    Ok(None)
}

#[derive(Debug)]
struct DraftCandidate {
    match_id: i64, tournament_id: i64, round: u32, table_no: u32,
    bracket_position: Option<u32>, team_a_id: i64, team_b_id: Option<i64>,
    score_a: Option<u32>, score_b: Option<u32>, result_type: Option<String>,
    status: String, started_at: Option<i64>, finished_at: Option<i64>,
    assigned_at: Option<i64>, sets_json: Option<String>, stage_id: Option<i64>,
    max_round: u32, team_size: u32, priority_score: i64,
}

fn compare_priority(conn: &Connection, a: &DraftCandidate, b: &DraftCandidate, rules: &[PriorityCriterion]) -> std::cmp::Ordering {
    for criterion in rules {
        let ord = match criterion {
            PriorityCriterion::ByStageImportance => {
                let pa = a.stage_id.and_then(|sid| conn.query_row("SELECT match_priority FROM tournament_stages WHERE id = ?1", params![sid], |r| r.get::<_, i64>(0)).ok()).unwrap_or(100);
                let pb = b.stage_id.and_then(|sid| conn.query_row("SELECT match_priority FROM tournament_stages WHERE id = ?1", params![sid], |r| r.get::<_, i64>(0)).ok()).unwrap_or(100);
                pa.cmp(&pb)
            }
            PriorityCriterion::ByRoundDescending => b.round.cmp(&a.round),
            PriorityCriterion::ByTeamIdleTimeDescending => {
                let idle_a = team_idle_time(conn, a.team_a_id);
                let idle_b = team_idle_time(conn, b.team_a_id);
                idle_b.cmp(&idle_a)
            }
            PriorityCriterion::ByTeamActivityDescending => {
                let act_a = team_activity(conn, a.team_a_id);
                let act_b = team_activity(conn, b.team_a_id);
                act_b.cmp(&act_a)
            }
            PriorityCriterion::ByManualOverride => std::cmp::Ordering::Equal,
        };
        if ord != std::cmp::Ordering::Equal { return ord; }
    }
    std::cmp::Ordering::Equal
}

fn team_idle_time(conn: &Connection, team_id: i64) -> i64 {
    conn.query_row(
        "SELECT COALESCE(MAX(finished_at), 0) FROM matches WHERE (team_a_id = ?1 OR team_b_id = ?1) AND finished_at IS NOT NULL",
        params![team_id], |r| r.get(0)).unwrap_or(0)
}

fn team_activity(conn: &Connection, team_id: i64) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM matches WHERE (team_a_id = ?1 OR team_b_id = ?1) AND status = 'finished'",
        params![team_id], |r| r.get(0)).unwrap_or(0)
}

// ═══════════════════════════════════════════════════════════════════════════
//  PHASE 4: REFEREE PINs + TV DASHBOARD
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
pub fn generate_referee_pin(db: State<AppDb>, table_id: i64, duration_secs: Option<u64>) -> Result<String, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    generate_referee_pin_impl(&conn, table_id, duration_secs.unwrap_or(3600))
}

pub fn generate_referee_pin_impl(conn: &Connection, table_id: i64, duration_secs: u64) -> Result<String, DbError> {
    let (tid, _): (i64, String) = conn.query_row(
        "SELECT tournament_id, name FROM tables WHERE id = ?1", params![table_id],
        |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or(DbError::NotFound)?;
    let match_id: Option<i64> = conn.query_row(
        "SELECT id FROM matches WHERE table_id = ?1 AND status IN ('pending', 'playing')
         ORDER BY CASE status WHEN 'playing' THEN 0 ELSE 1 END, assigned_at LIMIT 1",
        params![table_id], |r| r.get(0)).optional()?;
    let pin: String = {
        let now_ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let seed = (now_ns as u64).wrapping_add(table_id as u64 * 7919);
        format!("{:04}", (seed % 10000))
    };
    let now_ts = now()?;
    let expires = now_ts + duration_secs as i64;
    conn.execute("DELETE FROM table_referee_pins WHERE table_id = ?1", params![table_id])?;
    conn.execute(
        "INSERT INTO table_referee_pins (pin, table_id, tournament_id, match_id, created_at, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![&pin, table_id, tid, match_id, now_ts, expires])?;
    crate::db::audit(conn, "admin", "generate_referee_pin", "table", Some(table_id), Some(&pin));
    Ok(pin)
}

#[derive(Debug, Deserialize)]
pub struct RefereeSubmitInput {
    pub pin: String,
    pub match_id: i64,
    pub score_a: u32,
    pub score_b: u32,
}

#[tauri::command]
pub fn submit_referee_result(db: State<AppDb>, input: RefereeSubmitInput) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    submit_referee_result_impl(&mut conn, input)
}

pub fn submit_referee_result_impl(conn: &mut Connection, input: RefereeSubmitInput) -> Result<(), DbError> {
    let now_ts = now()?;
    let (table_id, tid, _match_id_opt, expires): (i64, i64, Option<i64>, i64) = conn.query_row(
        "SELECT table_id, tournament_id, match_id, expires_at FROM table_referee_pins WHERE pin = ?1",
        params![&input.pin], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
    ).optional()?.ok_or(DbError::InvalidPin)?;
    if expires < now_ts {
        conn.execute("DELETE FROM table_referee_pins WHERE pin = ?1", params![&input.pin])?;
        return Err(DbError::InvalidPin);
    }
    let (m_table_id, m_status, m_tid): (Option<i64>, String, i64) = conn.query_row(
        "SELECT table_id, status, tournament_id FROM matches WHERE id = ?1",
        params![input.match_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    ).optional()?.ok_or(DbError::NotFound)?;
    if m_tid != tid { return Err(DbError::Validation("Partida não pertence a este torneio".into())); }
    if m_table_id != Some(table_id) { return Err(DbError::Validation("Partida não está nesta mesa".into())); }
    if m_status != "playing" { return Err(DbError::Validation("Partida não está a jogar".into())); }
    let reg_input = RegisterResultInput {
        match_id: input.match_id,
        result_type: "referee".into(),
        winner: None,
        score_a: Some(input.score_a),
        score_b: Some(input.score_b),
        sets: None,
    };
    register_result_impl(conn, reg_input)?;
    conn.execute("DELETE FROM table_referee_pins WHERE pin = ?1", params![&input.pin])?;
    crate::db::audit(conn, "referee", "referee_submit", "match", Some(input.match_id), Some(&input.pin));
    Ok(())
}

#[tauri::command]
pub fn tv_dashboard(db: State<AppDb>, tournament_id: i64) -> Result<TvDashboard, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    tv_dashboard_impl(&conn, tournament_id)
}

pub fn tv_dashboard_impl(conn: &Connection, tid: i64) -> Result<TvDashboard, DbError> {
    let t = get_tournament_impl(conn, tid)?;
    let (_, scoring, _) = cfg(conn, tid)?;
    let active_matches: Vec<TvMatchView> = {
        let mut s = conn.prepare(
            "SELECT m.id, m.round, COALESCE(tb.name, 'Mesa ' || m.table_no), m.table_id,
             m.team_a_id, m.team_b_id, m.score_a, m.score_b, m.status, m.started_at
             FROM matches m LEFT JOIN tables tb ON tb.id = m.table_id
             WHERE m.tournament_id = ?1 AND m.status IN ('playing', 'pending')
             ORDER BY m.started_at DESC NULLS LAST, m.round, COALESCE(tb.display_order, m.table_no)")?;
        let rows = s.query_map(params![tid], |r| {
            let ta_id: i64 = r.get(4)?;
            let tb_id: Option<i64> = r.get(5)?;
            let ta_name = team_label(conn, ta_id).unwrap_or_else(|_| "Equipa A".into());
            let tb_name = tb_id.filter(|&v| v > 0).and_then(|id| team_label(conn, id).ok()).unwrap_or_else(|| "Adversário".into());
            let started_at: Option<i64> = r.get(9)?;
            let elapsed = started_at.map(|s| now().unwrap_or(0) - s);
            Ok(TvMatchView {
                match_id: r.get(0)?, round: r.get(1)?, table_name: r.get(2)?, table_id: r.get(3)?,
                team_a_name: ta_name, team_b_name: tb_name,
                score_a: r.get(6)?, score_b: r.get(7)?, status: r.get(8)?,
                started_at, elapsed_secs: elapsed, is_final: false,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let up_next: Vec<TvMatchView> = {
        let mut s = conn.prepare(
            "SELECT m.id, m.round, m.team_a_id, m.team_b_id
             FROM matches m WHERE m.tournament_id = ?1 AND m.status = 'draft'
             AND m.team_a_id > 0 AND m.team_b_id IS NOT NULL AND m.team_b_id > 0
             ORDER BY m.round, COALESCE(m.bracket_position, m.table_no), m.id LIMIT 8")?;
        let rows = s.query_map(params![tid], |r| {
            let ta_id: i64 = r.get(2)?;
            let tb_id: Option<i64> = r.get(3)?;
            let ta_name = team_label(conn, ta_id).unwrap_or_else(|_| "Equipa A".into());
            let tb_name = tb_id.filter(|&v| v > 0).and_then(|id| team_label(conn, id).ok()).unwrap_or_else(|| "Adversário".into());
            Ok(TvMatchView {
                match_id: r.get(0)?, round: r.get(1)?, table_name: "A atribuir".into(), table_id: 0,
                team_a_name: ta_name, team_b_name: tb_name,
                score_a: None, score_b: None, status: "draft".into(),
                started_at: None, elapsed_secs: None, is_final: false,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let mut standings: Vec<TvStandingRow> = if t.mode == TournamentMode::Rotating {
        let mut ps = load_players(conn, tid)?;
        ps.sort_by(|a, b| scoring.points(b.wins, b.draws, b.losses).cmp(&scoring.points(a.wins, a.draws, a.losses))
            .then_with(|| ((b.points_for as i64 - b.points_against as i64) - b.penalty_points as i64).cmp(&((a.points_for as i64 - a.points_against as i64) - a.penalty_points as i64))));
        ps.iter().enumerate().map(|(i, p)| TvStandingRow {
            rank: (i + 1) as u32, name: p.name.clone(),
            points: scoring.points(p.wins, p.draws, p.losses).saturating_sub(p.penalty_points),
            wins: p.wins, draws: p.draws, losses: p.losses, rank_delta: 0,
        }).collect()
    } else {
        let teams = list_teams_impl(conn, tid)?;
        teams.iter().enumerate().map(|(i, tw)| TvStandingRow {
            rank: (i + 1) as u32,
            name: tw.team.name.clone().unwrap_or_else(|| tw.members.iter().map(|m| m.name.clone()).collect::<Vec<_>>().join(" & ")),
            points: scoring.points(tw.team.wins, tw.team.draws, tw.team.losses).saturating_sub(tw.team.penalty_points),
            wins: tw.team.wins, draws: tw.team.draws, losses: tw.team.losses, rank_delta: 0,
        }).collect()
    };
    standings.truncate(16);
    let total_tables: u32 = conn.query_row("SELECT COUNT(*) FROM tables WHERE tournament_id = ?1 AND is_active = 1", params![tid], |r| r.get(0))?;
    let free_tables: u32 = conn.query_row(
        "SELECT COUNT(*) FROM tables WHERE tournament_id = ?1 AND is_active = 1 AND id NOT IN
         (SELECT table_id FROM matches WHERE tournament_id = ?1 AND status = 'playing' AND table_id IS NOT NULL)",
        params![tid], |r| r.get(0))?;
    Ok(TvDashboard {
        tournament_id: tid, tournament_name: t.name, mode: t.mode.as_str().into(),
        status: t.status.as_str().into(), generated_at: now()?,
        active_matches, up_next, standings, total_tables, free_tables,
    })
}

// ═══════════════════════════════════════════════════════════════════════════
//  EXPORTS (Phase 5: Vec<u8> streaming)
// ═══════════════════════════════════════════════════════════════════════════

fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') { format!("\"{}\"", s.replace('"', "\"\"")) }
    else { s.to_string() }
}

fn team_label(conn: &Connection, id: i64) -> Result<String, DbError> {
    let n: Option<String> = conn.query_row("SELECT name FROM teams WHERE id = ?1", params![id], |r| r.get(0)).optional()?.ok_or(DbError::NotFound)?;
    if let Some(n) = n { return Ok(n); }
    let mut s = conn.prepare(
        "SELECT p.name FROM team_members tm JOIN players p ON p.id = tm.player_id WHERE tm.team_id = ?1 ORDER BY tm.slot")?;
    let names: Vec<String> = s.query_map(params![id], |r| r.get::<_, String>(0))?.collect::<Result<_, _>>()?;
    Ok(if names.is_empty() { "-".into() } else { names.join(" & ") })
}

#[tauri::command]
pub fn export_tournament_csv(db: State<AppDb>, tournament_id: i64) -> Result<Vec<u8>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    export_tournament_csv_impl(&conn, tournament_id)
}

pub fn export_tournament_csv_impl(conn: &Connection, tid: i64) -> Result<Vec<u8>, DbError> {
    let t = get_tournament_impl(conn, tid)?;
    let (_, s, b) = cfg(conn, tid)?;
    let mut csv = Vec::new();
    csv.extend_from_slice(b"\xEF\xBB\xBF");
    let header = format!(
        "# Torneio,{}\n# Formato,{}\n# Estado,{}\n# Contagem,{}\n# Jogo,{}\n# Alvo do jogo,{}\n# Pontos V/E/D,{}/{}/{}\n# Confrontos,{}\n# Parceiros repetidos,{}\n# Confrontos repetidos,{}\n# Isenção vale vitória,{}\n# Inscrições tardias,{}\n# Reverter qualquer ronda,{}\n# Sorteio,{}\n",
        csv_escape(&t.name), t.mode.as_str(), t.status.as_str(),
        match s.unit { ScoreUnit::Team => "por equipa", ScoreUnit::Player => "por pessoa" },
        match s.mode { ScoreMode::Free => "marcador livre", ScoreMode::Race => "primeiro a X", ScoreMode::Split => "total fixo" },
        if s.mode == ScoreMode::Free { "-".to_string() } else { s.target.to_string() },
        s.win_points, s.draw_points, s.loss_points,
        match b.pairing {
            Pairing::Level => "por nível",
            Pairing::Random => "aleatório",
            Pairing::Mexicano => "mexicano",
            Pairing::Americano => "americano",
        },
        if b.repeat_partners { "sim" } else { "não" },
        if b.repeat_opponents { "sim" } else { "não" },
        if b.bye_grants_win { "sim" } else { "não" },
        if b.late_registration { "sim" } else { "não" },
        if b.revert_any_round { "sim" } else { "não" },
        match b.draw_order {
            DrawOrder::Shuffle => "sorteio",
            DrawOrder::Arrival => "ordem de chegada",
            DrawOrder::Pots => "potes",
            DrawOrder::Seeded => "cabeças de série",
        },
    );
    csv.extend_from_slice(header.as_bytes());
    csv.extend_from_slice(b"=== CLASSIFICACAO ===\n");
    if t.mode == TournamentMode::Rotating {
        csv.extend_from_slice(b"Pos,Pessoa,V,E,D,Pts,PF,PA,Diff,Penalty\n");
        let mut ps = load_players(conn, tid)?;
        ps.sort_by(|a, b| {
            let a_pts = s.points(a.wins, a.draws, a.losses) as i64 - a.penalty_points as i64;
            let b_pts = s.points(b.wins, b.draws, b.losses) as i64 - b.penalty_points as i64;
            b_pts.cmp(&a_pts)
        });
        for (i, p) in ps.iter().enumerate() {
            let pts = s.points(p.wins, p.draws, p.losses).saturating_sub(p.penalty_points);
            let diff = p.points_for as i64 - p.points_against as i64;
            let row = format!("{},{},{},{},{},{},{},{},{},{}\n",
                i + 1, csv_escape(&p.name), p.wins, p.draws, p.losses, pts, p.points_for, p.points_against, diff, p.penalty_points);
            csv.extend_from_slice(row.as_bytes());
        }
    } else {
        csv.extend_from_slice(b"Pos,Equipa,Pessoas,V,E,D,Pts,PF,PA,Diff,Penalty\n");
        let teams = list_teams_impl(conn, tid)?;
        for (i, tw) in teams.iter().enumerate() {
            let label = tw.team.name.clone().unwrap_or_else(|| tw.members.iter().map(|m| m.name.clone()).collect::<Vec<_>>().join(" & "));
            let members = tw.members.iter().map(|m| m.name.clone()).collect::<Vec<_>>().join(" & ");
            let pts = s.points(tw.team.wins, tw.team.draws, tw.team.losses).saturating_sub(tw.team.penalty_points);
            let diff = tw.team.points_for as i64 - tw.team.points_against as i64;
            let row = format!("{},{},{},{},{},{},{},{},{},{},{}\n",
                i + 1, csv_escape(&label), csv_escape(&members), tw.team.wins, tw.team.draws, tw.team.losses,
                pts, tw.team.points_for, tw.team.points_against, diff, tw.team.penalty_points);
            csv.extend_from_slice(row.as_bytes());
        }
    }
    csv.extend_from_slice(b"\n=== PARTIDAS ===\nRonda,Pos,Mesa,Equipa A,Equipa B,A,B,Estado,Stage\n");
    for m in list_matches_impl(conn, tid)? {
        let a = if m.team_a_id > 0 { team_label(conn, m.team_a_id)? } else { "A definir".into() };
        let b = match m.team_b_id {
            Some(id) if id > 0 => team_label(conn, id)?,
            _ => if m.result_type.as_deref() == Some("bye") { "Isento".into() } else { "A definir".into() },
        };
        let row = format!("{},{},{},{},{},{},{},{},{}\n",
            m.round,
            m.bracket_position.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
            if m.table_no > 0 { m.table_no.to_string() } else { "-".into() },
            csv_escape(&a), csv_escape(&b),
            m.score_a.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
            m.score_b.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
            m.status,
            m.stage_id.map(|v| v.to_string()).unwrap_or_else(|| "main".into()));
        csv.extend_from_slice(row.as_bytes());
    }
    Ok(csv)
}

#[tauri::command]
pub fn export_tournament_json(db: State<AppDb>, tournament_id: i64) -> Result<String, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    export_tournament_json_impl(&conn, tournament_id)
}

pub fn export_tournament_json_impl(conn: &Connection, tid: i64) -> Result<String, DbError> {
    let t = get_tournament_impl(conn, tid)?;
    let (_, s, _) = cfg(conn, tid)?;
    let config: serde_json::Value = serde_json::from_str(&t.config_json).unwrap_or(serde_json::json!({}));
    let teams: Vec<serde_json::Value> = list_teams_impl(conn, tid)?.into_iter().map(|tw| serde_json::json!({
        "id": tw.team.id, "name": tw.team.name,
        "members": tw.members.iter().map(|m| m.name.clone()).collect::<Vec<_>>(),
        "wins": tw.team.wins, "draws": tw.team.draws, "losses": tw.team.losses,
        "points": s.points(tw.team.wins, tw.team.draws, tw.team.losses).saturating_sub(tw.team.penalty_points),
        "points_for": tw.team.points_for, "points_against": tw.team.points_against,
        "penalty_points": tw.team.penalty_points,
    })).collect();
    let matches: Vec<serde_json::Value> = list_matches_impl(conn, tid)?.into_iter().map(|m| serde_json::json!({
        "id": m.id, "round": m.round, "table_no": m.table_no, "bracket_position": m.bracket_position,
        "team_a_id": m.team_a_id, "team_b_id": m.team_b_id, "score_a": m.score_a, "score_b": m.score_b,
        "result_type": m.result_type, "status": m.status,
        "sets": m.sets_json.and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok()),
        "started_at": m.started_at, "finished_at": m.finished_at, "assigned_at": m.assigned_at,
        "stage_id": m.stage_id,
    })).collect();
    let stages = get_tournament_pipeline_impl(conn, tid).unwrap_or_default();
    Ok(serde_json::to_string_pretty(&serde_json::json!({
        "exported_at": now()?,
        "tournament": {
            "id": t.id, "preset_id": t.preset_id, "name": t.name,
            "mode": t.mode.as_str(), "status": t.status.as_str(),
            "config": config, "created_at": t.created_at,
            "finished_at": t.finished_at, "seed": t.seed,
            "has_pipeline": !stages.is_empty(),
        },
        "stages": stages,
        "teams": teams,
        "players": load_players(conn, tid)?,
        "matches": matches,
    })).unwrap_or_default())
}

// ═══════════════════════════════════════════════════════════════════════════
//  BACKUP / AUDIT
// ═══════════════════════════════════════════════════════════════════════════

pub struct DataDir(pub PathBuf);

#[tauri::command]
pub fn manual_backup(data_dir: State<'_, DataDir>) -> Result<String, String> { manual_backup_impl(&data_dir.0) }

pub fn manual_backup_impl(dir: &Path) -> Result<String, String> {
    let db_path = dir.join("data.sqlite3");
    let backups = dir.join("backups");
    std::fs::create_dir_all(&backups).map_err(|e| e.to_string())?;
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_secs();
    let dest = backups.join(format!("manual-{}.sqlite3", ts));
    let src = Connection::open(&db_path).map_err(|e| e.to_string())?;
    let mut dst = Connection::open(&dest).map_err(|e| e.to_string())?;
    rusqlite::backup::Backup::new(&src, &mut dst).map_err(|e| e.to_string())?
        .run_to_completion(100, std::time::Duration::from_millis(0), None).map_err(|e| e.to_string())?;
    Ok(dest.to_string_lossy().into_owned())
}

#[derive(Debug, Serialize)]
pub struct AuditEntry {
    pub id: i64, pub ts: i64, pub actor: String, pub action: String,
    pub entity: String, pub entity_id: Option<i64>, pub detail: Option<String>,
}

#[tauri::command]
pub fn list_audit_log(db: State<AppDb>, limit: Option<i64>) -> Result<Vec<AuditEntry>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_audit_log_impl(&conn, limit)
}

pub fn list_audit_log_impl(conn: &Connection, limit: Option<i64>) -> Result<Vec<AuditEntry>, DbError> {
    let limit = limit.unwrap_or(200).clamp(1, 1000);
    let mut s = conn.prepare("SELECT id, ts, actor, action, entity, entity_id, detail FROM audit_log ORDER BY ts DESC, id DESC LIMIT ?1")?;
    s.query_map(params![limit], |r| Ok(AuditEntry {
        id: r.get(0)?, ts: r.get(1)?, actor: r.get(2)?, action: r.get(3)?,
        entity: r.get(4)?, entity_id: r.get(5)?, detail: r.get(6)? }))?
        .collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

// ═══════════════════════════════════════════════════════════════════════════
//  REMOTE SERVER
// ═══════════════════════════════════════════════════════════════════════════

use crate::server::RunningServer;

#[derive(serde::Serialize)]
pub struct RemoteInfo { pub running: bool, pub ip: Option<String>, pub port: Option<u16>, pub has_password: bool }

fn local_ip() -> String { local_ip_address::local_ip().map(|i| i.to_string()).unwrap_or_else(|_| "127.0.0.1".into()) }

#[tauri::command]
pub async fn start_remote_server(runtime: State<'_, Arc<crate::AppRuntime>>, port: Option<u16>) -> Result<RemoteInfo, String> {
    let port = port.unwrap_or(8080);
    let mut guard = runtime.remote.lock().await;
    if guard.is_some() { return Err("Servidor remoto já está a correr".into()); }
    let db = runtime.db.conn.clone();
    let dir = runtime.data_dir.clone();
    let server = crate::server::start(db, dir.clone(), port).await?;
    let has_password = crate::server::auth::has_password(&dir);
    let info = RemoteInfo { running: true, ip: Some(local_ip()), port: Some(server.port), has_password };
    *guard = Some(RunningServer { state: server.state, port: server.port });
    Ok(info)
}

#[tauri::command]
pub async fn stop_remote_server(runtime: State<'_, Arc<crate::AppRuntime>>) -> Result<(), String> {
    let mut guard = runtime.remote.lock().await;
    if let Some(s) = guard.take() { s.state.signal_shutdown(); }
    Ok(())
}

#[tauri::command]
pub async fn get_remote_info(runtime: State<'_, Arc<crate::AppRuntime>>) -> Result<RemoteInfo, String> {
    let guard = runtime.remote.lock().await;
    let has_password = crate::server::auth::has_password(&runtime.data_dir);
    Ok(match guard.as_ref() {
        Some(s) => RemoteInfo { running: true, ip: Some(local_ip()), port: Some(s.port), has_password },
        None => RemoteInfo { running: false, ip: None, port: None, has_password },
    })
}

#[tauri::command]
pub async fn set_admin_password(data_dir: State<'_, DataDir>, runtime: State<'_, Arc<crate::AppRuntime>>, password: String) -> Result<(), String> {
    crate::server::auth::set_password(&data_dir.0, &password)?;
    let guard = runtime.remote.lock().await;
    if let Some(s) = guard.as_ref() { s.state.clear_sessions().await; s.state.broadcast_refresh(None); }
    Ok(())
}

#[tauri::command]
pub fn has_admin_password(data_dir: State<'_, DataDir>) -> bool { crate::server::auth::has_password(&data_dir.0) }