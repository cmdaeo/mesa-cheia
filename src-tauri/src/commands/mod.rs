use crate::behavior::{Behavior, DrawOrder, Pairing};
use crate::db::{audit, AppDb, DbError};
use crate::engine::{
    bracket_rounds, bracket_slots, build_team_tiebreak_ctx, canonical, evaluate_readiness,
    form_teams_with_constraints, generate_americano_round, generate_bracket,
    generate_mexicano_round, generate_round_robin, group_people_pots, pair_by_level_opts,
    pair_groups_opts, pair_random, propagate_bracket_winner, shuffle, sort_by_tiebreakers_with_ctx,
    table_matches_requirements, AdvancementRule, FillPool, Player, PriorityCriterion,
    ReadinessReport, SchedulingPolicy, StageConfig, Team, TeamFormationRule, Tiebreaker,
    TournamentMode, TvDashboard, TvMatchView, TvStandingRow,
};
use crate::presets::{self, Preset};
use crate::scoring::{ScoreMode, Scoring, ScoringPatch, Victory};
use crate::server::{self, auth};
use crate::AppRuntime;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, State};

pub struct DataDir(pub PathBuf);

fn now() -> Result<i64, DbError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .map_err(|_| DbError::TimeError)
}

fn gen_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    let s = (nanos ^ (nanos >> 17)) & 0x7fff_ffff;
    if s == 0 { 1 } else { s }
}

pub fn default_tiebreakers() -> Vec<Tiebreaker> {
    vec![
        Tiebreaker::Wins,
        Tiebreaker::PointDiff,
        Tiebreaker::PointsFor,
        Tiebreaker::HeadToHead,
    ]
}

fn parse_tiebreakers(cfg: &serde_json::Value) -> Vec<Tiebreaker> {
    cfg.get("tiebreakers")
        .and_then(|v| serde_json::from_value::<Vec<Tiebreaker>>(v.clone()).ok())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(default_tiebreakers)
}

// ═══════════════════════════════════════════════════════════════════════════
// VIEW & INPUT DTOS
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize)]
pub struct BehaviorView {
    pub pairing: Pairing,
    pub repeat_partners: bool,
    pub repeat_opponents: bool,
    pub rematch_cooldown: u32,
    pub bye_grants_win: bool,
    pub late_registration: bool,
    pub revert_any_round: bool,
    pub draw_order: DrawOrder,
}

impl From<&Behavior> for BehaviorView {
    fn from(b: &Behavior) -> Self {
        Self {
            pairing: b.pairing,
            repeat_partners: b.repeat_partners,
            repeat_opponents: b.repeat_opponents,
            rematch_cooldown: b.rematch_cooldown,
            bye_grants_win: b.bye_grants_win,
            late_registration: b.late_registration,
            revert_any_round: b.revert_any_round,
            draw_order: b.draw_order,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TournamentView {
    pub id: i64,
    pub preset_id: String,
    pub name: String,
    pub mode: String,
    pub status: String,
    pub team_size: u32,
    pub tables_count: u32,
    pub turns: u32,
    pub scoring: Scoring,
    pub behavior: BehaviorView,
    pub tiebreakers: Vec<Tiebreaker>,
    pub current_round: u32,
    pub total_rounds: u32,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    pub seed: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateTournamentInput {
    pub preset_id: String,
    pub name: String,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub team_size: Option<u32>,
    #[serde(default)]
    pub tables_count: Option<u32>,
    #[serde(default)]
    pub turns: Option<u32>,
    #[serde(default)]
    pub scoring: Option<ScoringPatch>,
    #[serde(default)]
    pub behavior: Option<serde_json::Value>,
    #[serde(default)]
    pub tiebreakers: Option<Vec<Tiebreaker>>,
    #[serde(default)]
    pub seed: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TournamentPatch {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub team_size: Option<u32>,
    #[serde(default)]
    pub tables_count: Option<u32>,
    #[serde(default)]
    pub turns: Option<u32>,
    #[serde(default)]
    pub scoring: Option<ScoringPatch>,
    #[serde(default)]
    pub behavior: Option<serde_json::Value>,
    #[serde(default)]
    pub tiebreakers: Option<Vec<Tiebreaker>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdatePlan {
    pub will_reset: bool,
    pub reset_scope: String,
    pub reason: String,
    pub changed_fields: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerView {
    pub id: i64,
    pub tournament_id: i64,
    pub name: String,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub points_for: u32,
    pub points_against: u32,
    pub points: u32,
    pub pot: u32,
    pub penalty_points: i32,
    pub withdrawn: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerPrefView {
    pub player_id: i64,
    pub pref_type: String,
    pub target_id: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TeamMemberView {
    pub player_id: i64,
    pub name: String,
    pub slot: u32,
    pub withdrawn: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TeamView {
    pub id: i64,
    pub tournament_id: i64,
    pub name: Option<String>,
    pub display_name: String,
    pub player_a_id: i64,
    pub player_b_id: Option<i64>,
    pub members: Vec<TeamMemberView>,
    pub round_formed: Option<u32>,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub points_for: u32,
    pub points_against: u32,
    pub points: u32,
    pub penalty_points: i32,
    pub withdrawn: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct SetScore {
    pub a: u32,
    pub b: u32,
}

impl<'de> Deserialize<'de> for SetScore {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum SetScoreWire {
            Obj { a: u32, b: u32 },
            Tuple(u32, u32),
        }
        match SetScoreWire::deserialize(deserializer)? {
            SetScoreWire::Obj { a, b } => Ok(SetScore { a, b }),
            SetScoreWire::Tuple(a, b) => Ok(SetScore { a, b }),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StandingRow {
    pub rank: u32,
    pub id: i64,
    pub name: String,
    pub display_name: String,
    pub played: u32,
    pub wins: u32,
    pub draws: u32,
    pub losses: u32,
    pub points_for: u32,
    pub points_against: u32,
    pub point_diff: i64,
    pub match_points: u32,
    pub penalty_points: i32,
    pub points: i64,
    pub withdrawn: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MatchView {
    pub id: i64,
    pub tournament_id: i64,
    pub round: u32,
    pub table_no: u32,
    pub table_id: Option<i64>,
    pub table_name: Option<String>,
    pub bracket_position: Option<u32>,
    pub team_a_id: i64,
    pub team_b_id: Option<i64>,
    pub team_a_name: String,
    pub team_b_name: String,
    pub score_a: Option<u32>,
    pub score_b: Option<u32>,
    pub result_type: Option<String>,
    pub status: String,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub assigned_at: Option<i64>,
    pub sets: Vec<SetScore>,
    pub stage: String,
    pub stage_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RegisterResultInput {
    pub match_id: i64,
    #[serde(default = "def_manual")]
    pub result_type: String,
    #[serde(default)]
    pub winner: Option<String>,
    #[serde(default)]
    pub score_a: Option<u32>,
    #[serde(default)]
    pub score_b: Option<u32>,
    #[serde(default)]
    pub sets: Option<Vec<SetScore>>,
}

fn def_manual() -> String {
    "manual".into()
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApplyPenaltyInput {
    pub tournament_id: i64,
    pub target_type: String,
    pub target_id: i64,
    pub points: i32,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PromoteToKnockoutInput {
    pub tournament_id: i64,
    pub top_per_group: u32,
    #[serde(default)]
    pub tiebreakers: Vec<Tiebreaker>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableView {
    pub id: i64,
    pub tournament_id: i64,
    pub name: String,
    pub tags: Vec<String>,
    pub is_active: bool,
    pub display_order: i32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateTableInput {
    #[serde(default)]
    pub tournament_id: i64,
    pub name: String,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub display_order: Option<i32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateTableInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub is_active: Option<bool>,
    #[serde(default)]
    pub display_order: Option<i32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RefereeSubmitInput {
    pub pin: String,
    pub score_a: u32,
    pub score_b: u32,
    #[serde(default)]
    pub sets: Option<Vec<SetScore>>,
    #[serde(default)]
    pub client_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RefereeRequestView {
    pub id: i64,
    pub tournament_id: i64,
    pub tournament_name: String,
    pub match_id: i64,
    pub round: u32,
    pub table_id: i64,
    pub table_name: String,
    pub team_a_name: String,
    pub team_b_name: String,
    pub request_type: String,
    pub score_a: Option<u32>,
    pub score_b: Option<u32>,
    pub sets: Vec<SetScore>,
    pub status: String,
    pub ignored_by: Vec<String>,
    pub can_ignore: bool,
    pub active_admin_count: usize,
    pub resolved_by: Option<String>,
    pub resolution_note: Option<String>,
    pub created_at: i64,
    pub resolved_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RefereeRequestStatusResponse {
    pub pin_valid: bool,
    pub table_id: i64,
    pub table_name: String,
    pub match_id: Option<i64>,
    pub match_status: Option<String>,
    pub request: Option<RefereeRequestView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RefereeContext {
    pub tournament_id: i64,
    pub tournament_name: String,
    pub mode: String,
    pub table_id: i64,
    pub table_name: String,
    pub match_id: i64,
    pub round: u32,
    pub status: String,
    pub team_a_name: String,
    pub team_b_name: String,
    pub size_a: usize,
    pub size_b: usize,
    pub scoring: Scoring,
    pub pending_request: Option<RefereeRequestView>,
    pub last_request: Option<RefereeRequestView>,
}

pub const REFEREE_CLAIM_TTL_SECS: i64 = 60;
pub const REFEREE_TAKEN_MSG: &str = "Já existe uma pessoa como ref nesta mesa";
pub const REFEREE_RELEASED_MSG: &str =
    "A organização libertou esta mesa. Pede um novo PIN para voltares a arbitrar.";

#[derive(Debug, Clone, Serialize)]
pub struct RefereeClaimView {
    pub table_id: i64,
    pub tournament_id: i64,
    pub table_name: String,
    pub match_id: i64,
    pub round: u32,
    pub claimed_at: i64,
    pub last_seen_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TableRefereeClaimView {
    pub table_id: i64,
    pub claimed: bool,
    pub round: Option<u32>,
    pub claimed_at: Option<i64>,
    pub last_seen_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TablePinView {
    pub pin: String,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AutoAssignItem {
    pub match_id: i64,
    pub table_id: i64,
    pub table_name: String,
    pub table_order: i32,
    pub team_a_name: String,
    pub team_b_name: String,
    pub round: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct AutoAssignSkipped {
    pub match_id: i64,
    pub team_a_name: String,
    pub team_b_name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AutoAssignReport {
    pub assigned: Vec<AutoAssignItem>,
    pub skipped: Vec<AutoAssignSkipped>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditEntry {
    pub id: i64,
    pub ts: i64,
    pub actor: String,
    pub action: String,
    pub entity: String,
    pub entity_id: Option<i64>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct StageView {
    pub id: i64,
    pub tournament_id: i64,
    pub stage_index: usize,
    pub name: String,
    pub format: TournamentMode,
    pub team_size: u32,
    pub team_formation: TeamFormationRule,
    pub advancement: AdvancementRule,
    pub scoring_override: Option<Scoring>,
    pub scheduling: SchedulingPolicy,
    pub match_priority: u32,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PipelineView {
    pub tournament_id: i64,
    pub stages: Vec<StageView>,
    pub priority_rules: Vec<PriorityCriterion>,
}

// ═══════════════════════════════════════════════════════════════════════════
// INTERNAL METADATA & HELPERS
// ═══════════════════════════════════════════════════════════════════════════

struct TournamentMeta {
    id: i64,
    preset_id: String,
    name: String,
    mode: String,
    status: String,
    team_size: u32,
    tables_count: u32,
    turns: u32,
    scoring: Scoring,
    behavior: Behavior,
    tiebreakers: Vec<Tiebreaker>,
    created_at: i64,
    finished_at: Option<i64>,
    seed: u64,
    raw_config: serde_json::Value,
}

fn load_tournament_meta(conn: &Connection, id: i64) -> Result<TournamentMeta, DbError> {
    let row: Option<(String, String, String, String, String, i64, Option<i64>, i64)> = conn
        .query_row(
            "SELECT preset_id, name, mode, status, config_json, created_at, finished_at, seed FROM tournaments WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
        )
        .optional()?;

    let (preset_id, name, mode, status, config_str, created_at, finished_at, seed_raw) =
        row.ok_or(DbError::NotFound)?;

    let cfg: serde_json::Value =
        serde_json::from_str(&config_str).unwrap_or_else(|_| serde_json::json!({}));
    let preset = presets::resolve(&preset_id);
    let team_size = cfg
        .get("team_size")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32)
        .unwrap_or_else(|| preset.as_ref().map(|p| p.team_size).unwrap_or(2));
    let tables_count = cfg
        .get("tables_count")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32)
        .unwrap_or(0);
    let turns = cfg
        .get("turns")
        .and_then(|v| v.as_u64())
        .map(|v| (v as u32).max(1))
        .unwrap_or(1);
    let scoring = Scoring::from_json(&cfg, &mode);
    let behavior = Behavior::from_json(&cfg, &mode);
    let tiebreakers = parse_tiebreakers(&cfg);

    Ok(TournamentMeta {
        id,
        preset_id,
        name,
        mode,
        status,
        team_size,
        tables_count,
        turns,
        scoring,
        behavior,
        tiebreakers,
        created_at,
        finished_at,
        seed: seed_raw.max(0) as u64,
        raw_config: cfg,
    })
}

fn meta_to_view(conn: &Connection, m: &TournamentMeta) -> Result<TournamentView, DbError> {
    let (cr, tr): (u32, u32) = conn.query_row(
        "SELECT COALESCE(MAX(CASE WHEN status != 'draft' THEN round ELSE 0 END), 0), COALESCE(MAX(round), 0)
         FROM matches WHERE tournament_id = ?1",
        params![m.id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;

    Ok(TournamentView {
        id: m.id,
        preset_id: m.preset_id.clone(),
        name: m.name.clone(),
        mode: m.mode.clone(),
        status: m.status.clone(),
        team_size: m.team_size,
        tables_count: m.tables_count,
        turns: m.turns,
        scoring: m.scoring.clone(),
        behavior: BehaviorView::from(&m.behavior),
        tiebreakers: m.tiebreakers.clone(),
        current_round: cr,
        total_rounds: tr,
        created_at: m.created_at,
        finished_at: m.finished_at,
        seed: m.seed,
    })
}

fn serialize_config(
    team_size: u32,
    tables_count: u32,
    turns: u32,
    scoring: &Scoring,
    behavior: &Behavior,
    tiebreakers: &[Tiebreaker],
    extra: Option<&serde_json::Value>,
) -> String {
    let mut map = extra
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    map.insert("team_size".into(), serde_json::json!(team_size));
    map.insert("tables_count".into(), serde_json::json!(tables_count));
    map.insert("turns".into(), serde_json::json!(turns.max(1)));
    scoring.write_json(&mut map);
    behavior.write_json(&mut map);
    map.insert("tiebreakers".into(), serde_json::json!(tiebreakers));
    serde_json::Value::Object(map).to_string()
}

pub fn load_players(conn: &Connection, tournament_id: i64) -> Result<Vec<Player>, DbError> {
    let mut s = conn.prepare(
        "SELECT id, tournament_id, name, wins, losses, draws, points_for, points_against, pot, penalty_points
         FROM players WHERE tournament_id = ?1 AND withdrawn = 0 ORDER BY id ASC",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        Ok(Player {
            id: r.get(0)?,
            tournament_id: r.get(1)?,
            name: r.get(2)?,
            wins: r.get(3)?,
            losses: r.get(4)?,
            draws: r.get(5)?,
            points_for: r.get(6)?,
            points_against: r.get(7)?,
            pot: r.get(8)?,
            penalty_points: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

fn load_active_teams(conn: &Connection, tournament_id: i64) -> Result<Vec<Team>, DbError> {
    let mut s = conn.prepare(
        "SELECT id, tournament_id, name, player_a_id, player_b_id, round_formed, wins, losses, draws, points_for, points_against, penalty_points
         FROM teams WHERE tournament_id = ?1 AND withdrawn = 0 AND round_formed IS NULL ORDER BY id ASC",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        Ok(Team {
            id: r.get(0)?,
            tournament_id: r.get(1)?,
            name: r.get(2)?,
            player_a_id: r.get(3)?,
            player_b_id: r.get(4)?,
            round_formed: r.get(5)?,
            wins: r.get(6)?,
            losses: r.get(7)?,
            draws: r.get(8)?,
            points_for: r.get(9)?,
            points_against: r.get(10)?,
            penalty_points: r.get(11)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

fn load_team_member_ids(conn: &Connection, team_id: i64) -> Result<Vec<i64>, DbError> {
    let mut ids: Vec<i64> = {
        let mut s = conn.prepare(
            "SELECT player_id FROM team_members WHERE team_id = ?1 ORDER BY slot ASC, player_id ASC",
        )?;
        s.query_map(params![team_id], |r| r.get(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    if !ids.is_empty() {
        return Ok(ids);
    }
    let legacy: Option<(i64, Option<i64>)> = conn
        .query_row(
            "SELECT player_a_id, player_b_id FROM teams WHERE id = ?1",
            params![team_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if let Some((pa, pb)) = legacy {
        if pa > 0 {
            ids.push(pa);
        }
        if let Some(b) = pb {
            if b > 0 && b != pa {
                ids.push(b);
            }
        }
    }
    Ok(ids)
}

fn team_display_name(conn: &Connection, team_id: i64) -> Result<String, DbError> {
    if team_id <= 0 {
        return Ok("A definir".into());
    }
    let row: Option<Option<String>> = conn
        .query_row("SELECT name FROM teams WHERE id = ?1", params![team_id], |r| r.get(0))
        .optional()?;
    let Some(opt_name) = row else {
        return Ok(format!("Equipa #{}", team_id));
    };
    if let Some(n) = opt_name {
        let trimmed = n.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }
    let mut s = conn.prepare(
        "SELECT p.name FROM team_members tm
         JOIN players p ON p.id = tm.player_id
         WHERE tm.team_id = ?1 ORDER BY tm.slot ASC, p.id ASC",
    )?;
    let names: Vec<String> = s
        .query_map(params![team_id], |r| r.get(0))?
        .collect::<Result<Vec<_>, _>>()?;
    if names.is_empty() {
        Ok(format!("Equipa #{}", team_id))
    } else {
        Ok(names.join(" & "))
    }
}

fn load_opponent_history(conn: &Connection, tournament_id: i64) -> Result<HashMap<(i64, i64), u32>, DbError> {
    let mut history = HashMap::new();
    let mut s = conn.prepare(
        "SELECT round, team_a_id, team_b_id FROM matches
         WHERE tournament_id = ?1 AND team_a_id > 0 AND team_b_id IS NOT NULL AND team_b_id > 0",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
    })?;
    for row in rows {
        let (round, ta, tb) = row?;
        let pair = canonical(ta, tb);
        history
            .entry(pair)
            .and_modify(|prev| {
                if round > *prev {
                    *prev = round;
                }
            })
            .or_insert(round);
    }
    Ok(history)
}

fn load_player_opponent_history(conn: &Connection, tournament_id: i64) -> Result<HashMap<(i64, i64), u32>, DbError> {
    let mut history = HashMap::new();
    let mut s = conn.prepare(
        "SELECT round, team_a_id, team_b_id FROM matches
         WHERE tournament_id = ?1 AND team_a_id > 0 AND team_b_id IS NOT NULL AND team_b_id > 0",
    )?;
    let rows = s
        .query_map(params![tournament_id], |r| {
            Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    for (round, ta, tb) in rows {
        let ma = load_team_member_ids(conn, ta)?;
        let mb = load_team_member_ids(conn, tb)?;
        for &x in &ma {
            for &y in &mb {
                let pair = canonical(x, y);
                history
                    .entry(pair)
                    .and_modify(|prev| {
                        if round > *prev {
                            *prev = round;
                        }
                    })
                    .or_insert(round);
            }
        }
    }
    Ok(history)
}

fn load_partner_history(conn: &Connection, tournament_id: i64) -> Result<HashSet<(i64, i64)>, DbError> {
    let mut set = HashSet::new();
    let mut s = conn.prepare(
        "SELECT player_a_id, player_b_id FROM partnerships WHERE tournament_id = ?1",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
    })?;
    for row in rows {
        let (pa, pb) = row?;
        if pa > 0 && pb > 0 && pa != pb {
            set.insert(canonical(pa, pb));
        }
    }
    Ok(set)
}

fn load_preferences_maps(
    conn: &Connection,
    tournament_id: i64,
) -> Result<(HashMap<i64, HashSet<i64>>, HashMap<i64, HashSet<i64>>), DbError> {
    let mut must: HashMap<i64, HashSet<i64>> = HashMap::new();
    let mut forbid: HashMap<i64, HashSet<i64>> = HashMap::new();
    let mut s = conn.prepare(
        "SELECT d.player_id, d.pref_type, d.target_id
         FROM player_draw_prefs d
         JOIN players p ON p.id = d.player_id
         WHERE p.tournament_id = ?1 AND p.withdrawn = 0",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
    })?;
    for row in rows {
        let (pid, ptype, tid) = row?;
        if pid == tid {
            continue;
        }
        let target_map = match ptype.as_str() {
            "must_play_with" => &mut must,
            "must_not_play_with" => &mut forbid,
            _ => continue,
        };
        target_map.entry(pid).or_default().insert(tid);
        target_map.entry(tid).or_default().insert(pid);
    }
    Ok((must, forbid))
}

fn insert_team_with_members(
    conn: &Connection,
    tournament_id: i64,
    name: Option<&str>,
    member_ids: &[i64],
    round_formed: Option<u32>,
) -> Result<i64, DbError> {
    let pa = member_ids.first().copied().unwrap_or(0);
    let pb = member_ids.get(1).copied();
    conn.execute(
        "INSERT INTO teams (tournament_id, name, player_a_id, player_b_id, round_formed) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![tournament_id, name, pa, pb, round_formed],
    )?;
    let team_id = conn.last_insert_rowid();

    for (idx, &pid) in member_ids.iter().enumerate() {
        conn.execute(
            "INSERT OR IGNORE INTO team_members (team_id, player_id, slot) VALUES (?1, ?2, ?3)",
            params![team_id, pid, (idx + 1) as u32],
        )?;
    }

    if let Some(rf) = round_formed {
        for i in 0..member_ids.len() {
            for j in (i + 1)..member_ids.len() {
                let (a, b) = canonical(member_ids[i], member_ids[j]);
                conn.execute(
                    "INSERT INTO partnerships (tournament_id, player_a_id, player_b_id, round, team_id) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![tournament_id, a, b, rf, team_id],
                )?;
            }
        }
    }
    Ok(team_id)
}

fn apply_team_stat_delta(
    conn: &Connection,
    team_id: i64,
    w_delta: i64,
    l_delta: i64,
    d_delta: i64,
    pf_delta: i64,
    pa_delta: i64,
) -> Result<(), DbError> {
    if team_id <= 0 {
        return Ok(());
    }
    conn.execute(
        "UPDATE teams SET
           wins = MAX(0, wins + ?1),
           losses = MAX(0, losses + ?2),
           draws = MAX(0, draws + ?3),
           points_for = MAX(0, points_for + ?4),
           points_against = MAX(0, points_against + ?5)
         WHERE id = ?6",
        params![w_delta, l_delta, d_delta, pf_delta, pa_delta, team_id],
    )?;
    let members = load_team_member_ids(conn, team_id)?;
    for pid in members {
        conn.execute(
            "UPDATE players SET
               wins = MAX(0, wins + ?1),
               losses = MAX(0, losses + ?2),
               draws = MAX(0, draws + ?3),
               points_for = MAX(0, points_for + ?4),
               points_against = MAX(0, points_against + ?5)
             WHERE id = ?6",
            params![w_delta, l_delta, d_delta, pf_delta, pa_delta, pid],
        )?;
    }
    Ok(())
}

fn insert_bye_match(
    conn: &Connection,
    tournament_id: i64,
    round: u32,
    team_id: i64,
    grant_win: bool,
    stage: &str,
    stage_id: Option<i64>,
) -> Result<(), DbError> {
    let ts = now()?;
    conn.execute(
        "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, score_a, score_b, result_type, status, finished_at, stage, stage_id)
         VALUES (?1, ?2, 0, ?3, NULL, ?4, 0, 'bye', 'finished', ?5, ?6, ?7)",
        params![tournament_id, round, team_id, if grant_win { 1u32 } else { 0u32 }, ts, stage, stage_id],
    )?;
    if grant_win {
        apply_team_stat_delta(conn, team_id, 1, 0, 0, 0, 0)?;
    }
    Ok(())
}

fn check_victory_auto_finish(conn: &Connection, meta: &TournamentMeta) -> Result<(), DbError> {
    if meta.status != "running" {
        return Ok(());
    }

    let running_stage: Option<(i64, String, Option<String>)> = conn
        .query_row(
            "SELECT id, format, scoring_override_json FROM tournament_stages
             WHERE tournament_id = ?1 AND status = 'running' ORDER BY stage_index ASC LIMIT 1",
            params![meta.id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;

    let active_stage_id = running_stage.as_ref().map(|s| s.0);
    let effective_mode = running_stage
        .as_ref()
        .map(|s| s.1.clone())
        .filter(|f| !f.is_empty())
        .unwrap_or_else(|| meta.mode.clone());
    let mut effective_scoring = meta.scoring.clone();
    if let Some((_, _, Some(ref ov_json))) = running_stage {
        if let Ok(parsed) = serde_json::from_str::<Scoring>(ov_json) {
            effective_scoring = parsed;
        }
    }
    effective_scoring.normalize(&effective_mode);

    let open_total: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND status != 'finished')",
        params![meta.id],
        |r| r.get(0),
    )?;

    if let Some(sid) = active_stage_id {
        let stage_has_any: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND stage_id = ?2)",
            params![meta.id, sid],
            |r| r.get(0),
        )?;
        let stage_open: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND stage_id = ?2 AND status != 'finished')",
            params![meta.id, sid],
            |r| r.get(0),
        )?;
        if stage_has_any && !stage_open {
            let stage_done = if presets::is_closed(&effective_mode) {
                true
            } else {
                let table = if presets::is_individual(&effective_mode) { "players" } else { "teams" };
                match effective_scoring.victory {
                    Victory::Wins => {
                        let max_w: i64 = conn.query_row(
                            &format!("SELECT COALESCE(MAX(wins + penalty_points), 0) FROM {} WHERE tournament_id = ?1 AND withdrawn = 0", table),
                            params![meta.id],
                            |r| r.get(0),
                        )?;
                        max_w >= effective_scoring.target_wins as i64
                    }
                    Victory::Points => {
                        let expr = effective_scoring.points_expr();
                        let max_p: i64 = conn.query_row(
                            &format!("SELECT COALESCE(MAX({} + penalty_points), 0) FROM {} WHERE tournament_id = ?1 AND withdrawn = 0", expr, table),
                            params![meta.id],
                            |r| r.get(0),
                        )?;
                        max_p >= effective_scoring.target_wins as i64
                    }
                    Victory::Rounds => {
                        let cr: u32 = conn.query_row(
                            "SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1 AND stage_id = ?2",
                            params![meta.id, sid],
                            |r| r.get(0),
                        )?;
                        cr >= effective_scoring.target_wins
                    }
                }
            };
            if stage_done {
                conn.execute(
                    "UPDATE tournament_stages SET status = 'finished' WHERE id = ?1",
                    params![sid],
                )?;
            }
        }
    }

    let has_pending_stage: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM tournament_stages WHERE tournament_id = ?1 AND status = 'pending')",
        params![meta.id],
        |r| r.get(0),
    )?;
    if has_pending_stage {
        return Ok(());
    }

    if !open_total && presets::is_closed(&effective_mode) {
        let ts = now()?;
        conn.execute(
            "UPDATE tournaments SET status = 'finished', finished_at = ?1 WHERE id = ?2",
            params![ts, meta.id],
        )?;
        conn.execute(
            "UPDATE tournament_stages SET status = 'finished' WHERE tournament_id = ?1 AND status = 'running'",
            params![meta.id],
        )?;
        audit(conn, "system", "auto_finish", "tournament", Some(meta.id), Some("all_matches_finished"));
        return Ok(());
    }

    if presets::is_closed(&effective_mode) {
        return Ok(());
    }

    let table = if presets::is_individual(&effective_mode) { "players" } else { "teams" };
    let reached = match effective_scoring.victory {
        Victory::Wins => {
            let max_w: i64 = conn.query_row(
                &format!("SELECT COALESCE(MAX(wins + penalty_points), 0) FROM {} WHERE tournament_id = ?1 AND withdrawn = 0", table),
                params![meta.id],
                |r| r.get(0),
            )?;
            max_w >= effective_scoring.target_wins as i64
        }
        Victory::Points => {
            let expr = effective_scoring.points_expr();
            let max_p: i64 = conn.query_row(
                &format!("SELECT COALESCE(MAX({} + penalty_points), 0) FROM {} WHERE tournament_id = ?1 AND withdrawn = 0", expr, table),
                params![meta.id],
                |r| r.get(0),
            )?;
            max_p >= effective_scoring.target_wins as i64
        }
        Victory::Rounds => {
            let (cr, r_open): (u32, bool) = if let Some(sid) = active_stage_id {
                let cr: u32 = conn.query_row(
                    "SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1 AND stage_id = ?2",
                    params![meta.id, sid],
                    |r| r.get(0),
                )?;
                let r_open: bool = conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND stage_id = ?2 AND round = ?3 AND status != 'finished')",
                    params![meta.id, sid, cr],
                    |r| r.get(0),
                )?;
                (cr, r_open)
            } else {
                let cr: u32 = conn.query_row(
                    "SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1",
                    params![meta.id],
                    |r| r.get(0),
                )?;
                let r_open: bool = conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND round = ?2 AND status != 'finished')",
                    params![meta.id, cr],
                    |r| r.get(0),
                )?;
                (cr, r_open)
            };
            !r_open && cr >= effective_scoring.target_wins
        }
    };

    if reached && !open_total {
        let ts = now()?;
        conn.execute(
            "UPDATE tournaments SET status = 'finished', finished_at = ?1 WHERE id = ?2",
            params![ts, meta.id],
        )?;
        conn.execute(
            "UPDATE tournament_stages SET status = 'finished' WHERE tournament_id = ?1 AND status = 'running'",
            params![meta.id],
        )?;
        audit(conn, "system", "auto_finish", "tournament", Some(meta.id), Some("target_reached"));
    }
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
// TOURNAMENT CRUD & CONFIGURATION
// ═══════════════════════════════════════════════════════════════════════════

pub fn list_tournaments_impl(conn: &Connection) -> Result<Vec<TournamentView>, DbError> {
    let mut s = conn.prepare("SELECT id FROM tournaments ORDER BY created_at DESC, id DESC")?;
    let ids: Vec<i64> = s.query_map([], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let meta = load_tournament_meta(conn, id)?;
        out.push(meta_to_view(conn, &meta)?);
    }
    Ok(out)
}

pub fn get_tournament_impl(conn: &Connection, id: i64) -> Result<TournamentView, DbError> {
    let meta = load_tournament_meta(conn, id)?;
    meta_to_view(conn, &meta)
}

pub fn create_tournament_impl(
    conn: &mut Connection,
    input: CreateTournamentInput,
) -> Result<TournamentView, DbError> {
    let name = input.name.trim().to_string();
    if name.is_empty() {
        return Err(DbError::Validation("O nome do torneio não pode estar vazio.".into()));
    }
    let preset = presets::resolve(&input.preset_id);
    let mode = input
        .mode
        .clone()
        .or_else(|| preset.as_ref().map(|p| p.mode.clone()))
        .unwrap_or_else(|| "fixed_pairs".into());
    if !matches!(mode.as_str(), "fixed_pairs" | "random_once" | "rotating" | "knockout" | "league") {
        return Err(DbError::Validation(format!("Modo desconhecido: {}", mode)));
    }

    let (min_sz, max_sz) = presets::size_bounds(&mode);
    let team_size = input
        .team_size
        .or_else(|| preset.as_ref().map(|p| p.team_size))
        .unwrap_or(2);
    if team_size < min_sz || team_size > max_sz {
        return Err(DbError::Validation(format!(
            "O tamanho da equipa tem de estar entre {} e {}", min_sz, max_sz
        )));
    }

    let mut scoring = preset
        .as_ref()
        .map(|p| p.scoring.clone())
        .unwrap_or_else(Scoring::free);
    if let Some(patch) = &input.scoring {
        scoring.apply(patch);
    }
    scoring.normalize(&mode);
    scoring.validate(&mode)?;

    let mut behavior = Behavior::default_for(&mode);
    if let Some(b_json) = &input.behavior {
        behavior.apply_json(b_json);
    }

    let tiebreakers = input
        .tiebreakers
        .filter(|v| !v.is_empty())
        .unwrap_or_else(default_tiebreakers);
    let tables_count = input.tables_count.unwrap_or(0).min(64);
    let turns = input.turns.unwrap_or(1).clamp(1, 4);
    let seed = input.seed.unwrap_or_else(gen_seed);
    let ts = now()?;

    let cfg_json = serialize_config(
        team_size,
        tables_count,
        turns,
        &scoring,
        &behavior,
        &tiebreakers,
        None,
    );

    let tid = {
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO tournaments (preset_id, name, mode, status, config_json, created_at, seed)
             VALUES (?1, ?2, ?3, 'registration', ?4, ?5, ?6)",
            params![input.preset_id, name, mode, cfg_json, ts, seed as i64],
        )?;
        let id = tx.last_insert_rowid();
        for i in 1..=tables_count {
            tx.execute(
                "INSERT INTO tables (tournament_id, name, tags_json, is_active, display_order) VALUES (?1, ?2, '[]', 1, ?3)",
                params![id, format!("Mesa {}", i), i as i32],
            )?;
        }
        audit(&tx, "admin", "create", "tournament", Some(id), Some(&name));
        tx.commit()?;
        id
    };

    get_tournament_impl(conn, tid)
}

pub fn plan_tournament_update_impl(
    conn: &Connection,
    id: i64,
    patch: &TournamentPatch,
) -> Result<UpdatePlan, DbError> {
    let meta = load_tournament_meta(conn, id)?;
    let mut changed = Vec::new();
    let mut structural = false;

    if let Some(n) = &patch.name {
        if n.trim() != meta.name {
            changed.push("name".into());
        }
    }
    if let Some(m) = &patch.mode {
        if m != &meta.mode {
            changed.push("mode".into());
            structural = true;
        }
    }
    if let Some(ts) = patch.team_size {
        if ts != meta.team_size {
            changed.push("team_size".into());
            structural = true;
        }
    }
    if let Some(tc) = patch.tables_count {
        if tc != meta.tables_count {
            changed.push("tables_count".into());
        }
    }
    if let Some(tu) = patch.turns {
        if tu != meta.turns {
            changed.push("turns".into());
            if meta.mode == "league" {
                structural = true;
            }
        }
    }
    if patch.scoring.is_some() {
        changed.push("scoring".into());
    }
    if patch.behavior.is_some() {
        changed.push("behavior".into());
    }
    if patch.tiebreakers.is_some() {
        changed.push("tiebreakers".into());
    }

    let running_or_finished = meta.status != "registration";
    let will_reset = structural && running_or_finished;
    Ok(UpdatePlan {
        will_reset,
        reset_scope: if will_reset { "matches".into() } else { "none".into() },
        reason: if will_reset {
            "Alterar o formato ou tamanho das equipas exige reiniciar os jogos do torneio.".into()
        } else {
            "As alterações aplicam-se imediatamente sem perder resultados.".into()
        },
        changed_fields: changed,
    })
}

fn reset_tournament_tx(
    conn: &Connection,
    id: i64,
    mode: &str,
    shuffle_seed: bool,
) -> Result<(), DbError> {
    conn.execute("DELETE FROM matches WHERE tournament_id = ?1", params![id])?;
    conn.execute("DELETE FROM partnerships WHERE tournament_id = ?1", params![id])?;
    conn.execute("DELETE FROM penalties WHERE tournament_id = ?1", params![id])?;
    if presets::is_individual(mode) {
        conn.execute("DELETE FROM teams WHERE tournament_id = ?1", params![id])?;
    } else {
        conn.execute("DELETE FROM teams WHERE tournament_id = ?1 AND round_formed IS NOT NULL", params![id])?;
    }
    conn.execute(
        "UPDATE teams SET wins = 0, losses = 0, draws = 0, points_for = 0, points_against = 0, penalty_points = 0 WHERE tournament_id = ?1",
        params![id],
    )?;
    conn.execute(
        "UPDATE players SET wins = 0, losses = 0, draws = 0, points_for = 0, points_against = 0, penalty_points = 0 WHERE tournament_id = ?1",
        params![id],
    )?;
    conn.execute("UPDATE tournament_stages SET status = 'pending' WHERE tournament_id = ?1", params![id])?;
    conn.execute(
        "DELETE FROM stage_participants WHERE stage_id IN (SELECT id FROM tournament_stages WHERE tournament_id = ?1)",
        params![id],
    )?;

    if shuffle_seed {
        conn.execute(
            "UPDATE tournaments SET status = 'registration', finished_at = NULL, seed = ?1 WHERE id = ?2",
            params![gen_seed() as i64, id],
        )?;
    } else {
        conn.execute(
            "UPDATE tournaments SET status = 'registration', finished_at = NULL WHERE id = ?1",
            params![id],
        )?;
    }
    Ok(())
}

pub fn update_tournament_impl(
    conn: &mut Connection,
    id: i64,
    patch: TournamentPatch,
    reset: Option<String>,
) -> Result<TournamentView, DbError> {
    let meta = load_tournament_meta(conn, id)?;
    let plan = plan_tournament_update_impl(conn, id, &patch)?;

    let new_name = patch
        .name
        .as_deref()
        .map(str::trim)
        .unwrap_or(&meta.name)
        .to_string();
    if new_name.is_empty() {
        return Err(DbError::Validation("O nome do torneio não pode estar vazio.".into()));
    }

    let new_mode = patch.mode.clone().unwrap_or_else(|| meta.mode.clone());
    if !matches!(new_mode.as_str(), "fixed_pairs" | "random_once" | "rotating" | "knockout" | "league") {
        return Err(DbError::Validation(format!("Modo desconhecido: {}", new_mode)));
    }

    let (min_sz, max_sz) = presets::size_bounds(&new_mode);
    let new_team_size = patch.team_size.unwrap_or(meta.team_size);
    if new_team_size < min_sz || new_team_size > max_sz {
        return Err(DbError::Validation(format!(
            "O tamanho da equipa tem de estar entre {} e {}", min_sz, max_sz
        )));
    }

    let mut new_scoring = meta.scoring.clone();
    if let Some(sp) = &patch.scoring {
        new_scoring.apply(sp);
    }
    new_scoring.normalize(&new_mode);
    new_scoring.validate(&new_mode)?;

    let mut new_behavior = meta.behavior.clone();
    if let Some(bp) = &patch.behavior {
        new_behavior.apply_json(bp);
    }

    let new_tiebreakers = patch
        .tiebreakers
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| meta.tiebreakers.clone());
    let new_tables_count = patch.tables_count.unwrap_or(meta.tables_count).min(64);
    let new_turns = patch.turns.unwrap_or(meta.turns).clamp(1, 4);

    if plan.will_reset && !matches!(reset.as_deref(), Some("matches") | Some("full")) {
        return Err(DbError::Validation(
            "Confirma o reinício dos jogos para aplicar esta alteração estrutural.".into(),
        ));
    }

    let cfg_json = serialize_config(
        new_team_size,
        new_tables_count,
        new_turns,
        &new_scoring,
        &new_behavior,
        &new_tiebreakers,
        Some(&meta.raw_config),
    );

    {
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE tournaments SET name = ?1, mode = ?2, config_json = ?3 WHERE id = ?4",
            params![new_name, new_mode, cfg_json, id],
        )?;

        if new_tables_count != meta.tables_count {
            let existing: u32 = tx.query_row(
                "SELECT COUNT(*) FROM tables WHERE tournament_id = ?1",
                params![id],
                |r| r.get(0),
            )?;
            if new_tables_count > existing {
                for i in (existing + 1)..=new_tables_count {
                    tx.execute(
                        "INSERT INTO tables (tournament_id, name, tags_json, is_active, display_order) VALUES (?1, ?2, '[]', 1, ?3)",
                        params![id, format!("Mesa {}", i), i as i32],
                    )?;
                }
            }
        }

        if plan.will_reset || reset.as_deref().is_some_and(|r| r != "none") {
            reset_tournament_tx(&tx, id, &meta.mode, false)?;
        } else {
            let updated_meta = load_tournament_meta(&tx, id)?;
            check_victory_auto_finish(&tx, &updated_meta)?;
        }
        audit(&tx, "admin", "update", "tournament", Some(id), Some(&new_name));
        tx.commit()?;
    }

    get_tournament_impl(conn, id)
}

pub fn restart_tournament_impl(
    conn: &mut Connection,
    id: i64,
    shuffle_seed: bool,
) -> Result<(), DbError> {
    let meta = load_tournament_meta(conn, id)?;
    let tx = conn.transaction()?;
    reset_tournament_tx(&tx, id, &meta.mode, shuffle_seed)?;
    audit(&tx, "admin", "restart", "tournament", Some(id), None);
    tx.commit()?;
    Ok(())
}

pub fn delete_tournament_impl(conn: &mut Connection, id: i64) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    let changes = tx.execute("DELETE FROM tournaments WHERE id = ?1", params![id])?;
    if changes == 0 {
        return Err(DbError::NotFound);
    }
    audit(&tx, "admin", "delete", "tournament", Some(id), None);
    tx.commit()?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
// PLAYERS, PREFERENCES, TEAMS & PENALTIES
// ═══════════════════════════════════════════════════════════════════════════

pub fn add_player_impl(
    conn: &mut Connection,
    tournament_id: i64,
    name: String,
) -> Result<PlayerView, DbError> {
    let trimmed = name.trim().to_string();
    if trimmed.is_empty() {
        return Err(DbError::Validation("O nome do jogador não pode estar vazio.".into()));
    }
    let meta = load_tournament_meta(conn, tournament_id)?;
    if meta.status == "finished" {
        return Err(DbError::Validation("O torneio já terminou.".into()));
    }
    if meta.status == "running" && !meta.behavior.late_registration {
        return Err(DbError::Validation(
            "Inscrições tardias estão desativadas neste torneio.".into(),
        ));
    }
    let dup: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM players WHERE tournament_id = ?1 AND LOWER(name) = LOWER(?2))",
        params![tournament_id, trimmed],
        |r| r.get(0),
    )?;
    if dup {
        return Err(DbError::Validation(format!(
            "Já existe um jogador chamado '{}'.", trimmed
        )));
    }

    let pid = {
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO players (tournament_id, name) VALUES (?1, ?2)",
            params![tournament_id, trimmed],
        )?;
        let id = tx.last_insert_rowid();
        audit(&tx, "admin", "add_player", "player", Some(id), Some(&trimmed));
        tx.commit()?;
        id
    };

    Ok(PlayerView {
        id: pid,
        tournament_id,
        name: trimmed,
        wins: 0,
        losses: 0,
        draws: 0,
        points_for: 0,
        points_against: 0,
        points: 0,
        pot: 0,
        penalty_points: 0,
        withdrawn: false,
    })
}

pub fn list_players_impl(conn: &Connection, tournament_id: i64) -> Result<Vec<PlayerView>, DbError> {
    let meta = load_tournament_meta(conn, tournament_id)?;
    let mut s = conn.prepare(
        "SELECT id, tournament_id, name, wins, losses, draws, points_for, points_against, pot, penalty_points, withdrawn
         FROM players WHERE tournament_id = ?1 ORDER BY withdrawn ASC, id ASC",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        let wins: u32 = r.get(3)?;
        let losses: u32 = r.get(4)?;
        let draws: u32 = r.get(5)?;
        let withdrawn_i: i64 = r.get(10)?;
        Ok(PlayerView {
            id: r.get(0)?,
            tournament_id: r.get(1)?,
            name: r.get(2)?,
            wins,
            losses,
            draws,
            points_for: r.get(6)?,
            points_against: r.get(7)?,
            points: meta.scoring.points(wins, draws, losses),
            pot: r.get(8)?,
            penalty_points: r.get(9)?,
            withdrawn: withdrawn_i != 0,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn remove_player_impl(conn: &mut Connection, player_id: i64) -> Result<(), DbError> {
    let tid: i64 = conn
        .query_row("SELECT tournament_id FROM players WHERE id = ?1", params![player_id], |r| r.get(0))
        .optional()?
        .ok_or(DbError::NotFound)?;
    let meta = load_tournament_meta(conn, tid)?;
    if meta.status != "registration" {
        return Err(DbError::Validation(
            "Não podes apagar jogadores com o torneio a decorrer; usa 'Desistir'.".into(),
        ));
    }
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM players WHERE id = ?1", params![player_id])?;
    audit(&tx, "admin", "remove_player", "player", Some(player_id), None);
    tx.commit()?;
    Ok(())
}

fn forfeit_withdrawn_team_matches(
    conn: &Connection,
    meta: &TournamentMeta,
    team_id: i64,
) -> Result<(), DbError> {
    let ts = now()?;
    let default_win_score = if meta.scoring.mode == ScoreMode::Free { 1 } else { meta.scoring.target };
    let is_knockout_tournament = meta.mode == "knockout";

    let open_matches: Vec<(i64, u32, Option<i64>, Option<i64>, String, String, Option<i64>)> = {
        let mut s = conn.prepare(
            "SELECT id, round, team_a_id, team_b_id, status, stage, stage_id
             FROM matches
             WHERE tournament_id = ?1 AND status != 'finished' AND (team_a_id = ?2 OR team_b_id = ?2)
             ORDER BY round ASC, id ASC",
        )?;
        s.query_map(params![meta.id, team_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
        })?
        .collect::<Result<Vec<_>, _>>()?
    };

    for (mid, round, ta_opt, tb_opt, status, stage, stage_id) in open_matches {
        let ta = ta_opt.unwrap_or(0);
        let tb = tb_opt.unwrap_or(0);
        let is_team_a = ta == team_id;
        let opp_id = if is_team_a { tb } else { ta };
        let mut m_effective_mode = if stage == "knockout" {
            "knockout".to_string()
        } else {
            meta.mode.clone()
        };
        let mut win_score = default_win_score;
        if let Some(sid) = stage_id {
            let ov: Option<(String, Option<String>)> = conn
                .query_row(
                    "SELECT format, scoring_override_json FROM tournament_stages WHERE id = ?1",
                    params![sid],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((fmt, json_opt)) = ov {
                if !fmt.is_empty() {
                    m_effective_mode = fmt;
                }
                if let Some(json_str) = json_opt {
                    if let Ok(mut parsed) = serde_json::from_str::<Scoring>(&json_str) {
                        parsed.normalize(&m_effective_mode);
                        win_score = if parsed.mode == ScoreMode::Free { 1 } else { parsed.target };
                    }
                }
            }
        }
        let is_knockout_match = is_knockout_tournament || m_effective_mode == "knockout" || stage == "knockout";

        if is_knockout_match && status == "draft" && opp_id <= 0 {
            continue;
        }

        if opp_id > 0 {
            let opp_withdrawn: bool = conn
                .query_row("SELECT withdrawn FROM teams WHERE id = ?1", params![opp_id], |r| r.get::<_, i64>(0))
                .optional()?
                .map(|w| w != 0)
                .unwrap_or(true);

            if !opp_withdrawn {
                let score_a = if is_team_a { 0 } else { win_score };
                let score_b = if is_team_a { win_score } else { 0 };
                conn.execute(
                    "UPDATE matches SET score_a = ?1, score_b = ?2, result_type = 'withdrawal', status = 'finished', finished_at = ?3 WHERE id = ?4",
                    params![score_a, score_b, ts, mid],
                )?;
                apply_team_stat_delta(conn, opp_id, 1, 0, 0, win_score as i64, 0)?;
                apply_team_stat_delta(conn, team_id, 0, 1, 0, 0, win_score as i64)?;

                if is_knockout_match {
                    propagate_bracket_winner(conn, meta.id, mid, opp_id)?;
                    promote_ready_bracket_round(conn, meta.id, round + 1, stage_id, meta.behavior.bye_grants_win)?;
                }
                continue;
            }
        }

        conn.execute(
            "UPDATE matches SET score_a = 0, score_b = 0, result_type = 'withdrawal', status = 'finished', finished_at = ?1 WHERE id = ?2",
            params![ts, mid],
        )?;
    }
    Ok(())
}

pub fn withdraw_player_impl(conn: &mut Connection, player_id: i64) -> Result<(), DbError> {
    let tid: i64 = conn
        .query_row("SELECT tournament_id FROM players WHERE id = ?1", params![player_id], |r| r.get(0))
        .optional()?
        .ok_or(DbError::NotFound)?;
    let meta = load_tournament_meta(conn, tid)?;

    let tx = conn.transaction()?;
    tx.execute("UPDATE players SET withdrawn = 1 WHERE id = ?1", params![player_id])?;
    let team_ids: Vec<i64> = {
        let mut s = tx.prepare("SELECT team_id FROM team_members WHERE player_id = ?1")?;
        s.query_map(params![player_id], |r| r.get(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    for team_id in team_ids {
        let round_formed: Option<i64> = tx
            .query_row("SELECT round_formed FROM teams WHERE id = ?1", params![team_id], |r| r.get(0))
            .optional()?
            .flatten();
        let active_left: i64 = tx.query_row(
            "SELECT COUNT(*) FROM team_members tm
             JOIN players p ON p.id = tm.player_id
             WHERE tm.team_id = ?1 AND p.withdrawn = 0",
            params![team_id],
            |r| r.get(0),
        )?;
        if active_left == 0 || round_formed.is_some() {
            tx.execute("UPDATE teams SET withdrawn = 1 WHERE id = ?1", params![team_id])?;
            forfeit_withdrawn_team_matches(&tx, &meta, team_id)?;
        }
    }
    check_victory_auto_finish(&tx, &meta)?;
    audit(&tx, "admin", "withdraw_player", "player", Some(player_id), None);
    tx.commit()?;
    Ok(())
}

pub fn set_player_pot_impl(conn: &mut Connection, player_id: i64, pot: u32) -> Result<(), DbError> {
    let changes = conn.execute("UPDATE players SET pot = ?1 WHERE id = ?2", params![pot, player_id])?;
    if changes == 0 {
        return Err(DbError::NotFound);
    }
    Ok(())
}

pub fn list_player_preferences_impl(
    conn: &Connection,
    tournament_id: i64,
) -> Result<Vec<PlayerPrefView>, DbError> {
    let mut s = conn.prepare(
        "SELECT d.player_id, d.pref_type, d.target_id
         FROM player_draw_prefs d
         JOIN players p ON p.id = d.player_id
         WHERE p.tournament_id = ?1",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        Ok(PlayerPrefView {
            player_id: r.get(0)?,
            pref_type: r.get(1)?,
            target_id: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn set_player_preference_impl(
    conn: &mut Connection,
    player_id: i64,
    pref_type: &str,
    target_id: i64,
) -> Result<(), DbError> {
    if player_id == target_id {
        return Err(DbError::Validation(
            "Um jogador não pode ter preferência consigo próprio.".into(),
        ));
    }
    let opposite = match pref_type {
        "must_play_with" => "must_not_play_with",
        "must_not_play_with" => "must_play_with",
        _ => return Err(DbError::Validation(format!("Tipo de preferência inválido: {}", pref_type))),
    };
    conn.execute(
        "DELETE FROM player_draw_prefs
         WHERE (player_id = ?1 AND target_id = ?2 AND pref_type = ?3)
            OR (player_id = ?2 AND target_id = ?1 AND pref_type = ?3)",
        params![player_id, target_id, opposite],
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO player_draw_prefs (player_id, pref_type, target_id) VALUES (?1, ?2, ?3)",
        params![player_id, pref_type, target_id],
    )?;
    Ok(())
}

pub fn remove_player_preference_impl(
    conn: &mut Connection,
    player_id: i64,
    pref_type: &str,
    target_id: i64,
) -> Result<(), DbError> {
    conn.execute(
        "DELETE FROM player_draw_prefs
         WHERE (player_id = ?1 AND pref_type = ?2 AND target_id = ?3)
            OR (player_id = ?3 AND pref_type = ?2 AND target_id = ?1)",
        params![player_id, pref_type, target_id],
    )?;
    Ok(())
}

fn build_team_view(
    conn: &Connection,
    meta: &TournamentMeta,
    team_id: i64,
) -> Result<TeamView, DbError> {
    let row: Option<(Option<String>, i64, Option<i64>, Option<u32>, u32, u32, u32, u32, u32, i32, i64)> =
        conn.query_row(
            "SELECT name, player_a_id, player_b_id, round_formed, wins, losses, draws,
                    points_for, points_against, penalty_points, withdrawn
             FROM teams WHERE id = ?1",
            params![team_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                ))
            },
        )
        .optional()?;

    let (name, player_a_id, player_b_id, round_formed, wins, losses, draws, points_for, points_against, penalty_points, withdrawn_i) =
        row.ok_or(DbError::NotFound)?;

    let members: Vec<TeamMemberView> = {
        let mut s = conn.prepare(
            "SELECT tm.player_id, p.name, tm.slot, p.withdrawn
             FROM team_members tm
             JOIN players p ON p.id = tm.player_id
             WHERE tm.team_id = ?1 ORDER BY tm.slot ASC, p.id ASC",
        )?;
        s.query_map(params![team_id], |r| {
            let w_i: i64 = r.get(3)?;
            Ok(TeamMemberView {
                player_id: r.get(0)?,
                name: r.get(1)?,
                slot: r.get(2)?,
                withdrawn: w_i != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?
    };

    Ok(TeamView {
        id: team_id,
        tournament_id: meta.id,
        name,
        display_name: team_display_name(conn, team_id)?,
        player_a_id,
        player_b_id,
        members,
        round_formed,
        wins,
        losses,
        draws,
        points_for,
        points_against,
        points: meta.scoring.points(wins, draws, losses),
        penalty_points,
        withdrawn: withdrawn_i != 0,
    })
}

pub fn add_team_impl(
    conn: &mut Connection,
    tournament_id: i64,
    player_names: Vec<String>,
    team_name: Option<String>,
) -> Result<TeamView, DbError> {
    let meta = load_tournament_meta(conn, tournament_id)?;
    if meta.status == "finished" {
        return Err(DbError::Validation("O torneio já terminou.".into()));
    }
    if meta.status == "running" && !meta.behavior.late_registration {
        return Err(DbError::Validation(
            "Inscrições tardias estão desativadas neste torneio.".into(),
        ));
    }

    let clean_names: Vec<String> = player_names
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if clean_names.len() != meta.team_size as usize {
        return Err(DbError::Validation(format!(
            "Cada equipa precisa de exatamente {} jogador(es).", meta.team_size
        )));
    }

    let mut seen = HashSet::new();
    for n in &clean_names {
        let low = n.to_lowercase();
        if !seen.insert(low) {
            return Err(DbError::Validation(format!(
                "O jogador '{}' aparece duplicado na mesma equipa.", n
            )));
        }
    }

    let team_id = {
        let tx = conn.transaction()?;
        let mut member_ids = Vec::with_capacity(clean_names.len());
        for pname in &clean_names {
            let existing: Option<i64> = tx
                .query_row(
                    "SELECT id FROM players WHERE tournament_id = ?1 AND LOWER(name) = LOWER(?2)",
                    params![tournament_id, pname],
                    |r| r.get(0),
                )
                .optional()?;
            let pid = if let Some(eid) = existing {
                let already_in: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM team_members tm JOIN teams t ON t.id = tm.team_id
                     WHERE t.tournament_id = ?1 AND t.withdrawn = 0 AND t.round_formed IS NULL AND tm.player_id = ?2)",
                    params![tournament_id, eid],
                    |r| r.get(0),
                )?;
                if already_in {
                    return Err(DbError::Validation(format!(
                        "O jogador '{}' já está inscrito noutra equipa.", pname
                    )));
                }
                eid
            } else {
                tx.execute(
                    "INSERT INTO players (tournament_id, name) VALUES (?1, ?2)",
                    params![tournament_id, pname],
                )?;
                tx.last_insert_rowid()
            };
            member_ids.push(pid);
        }

        let clean_label = team_name.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let tid = insert_team_with_members(&tx, tournament_id, clean_label, &member_ids, None)?;
        let joined = clean_names.join(" & ");
        audit(&tx, "admin", "add_team", "team", Some(tid), Some(&joined));
        tx.commit()?;
        tid
    };

    build_team_view(conn, &meta, team_id)
}

pub fn update_team_impl(
    conn: &mut Connection,
    team_id: i64,
    name: Option<String>,
    player_names: Option<Vec<String>>,
) -> Result<TeamView, DbError> {
    let tid: i64 = conn
        .query_row("SELECT tournament_id FROM teams WHERE id = ?1", params![team_id], |r| r.get(0))
        .optional()?
        .ok_or(DbError::NotFound)?;
    let meta = load_tournament_meta(conn, tid)?;

    {
        let tx = conn.transaction()?;
        if let Some(n) = name {
            let trimmed = n.trim();
            tx.execute(
                "UPDATE teams SET name = ?1 WHERE id = ?2",
                params![if trimmed.is_empty() { None } else { Some(trimmed) }, team_id],
            )?;
        }
        if let Some(pnames) = player_names {
            let clean: Vec<String> = pnames
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let members = load_team_member_ids(&tx, team_id)?;
            if clean.len() != members.len() {
                return Err(DbError::Validation(
                    "O número de nomes tem de corresponder ao plantel da equipa.".into(),
                ));
            }
            for (pid, pname) in members.iter().zip(clean.iter()) {
                tx.execute("UPDATE players SET name = ?1 WHERE id = ?2", params![pname, pid])?;
            }
        }
        audit(&tx, "admin", "update_team", "team", Some(team_id), None);
        tx.commit()?;
    }

    build_team_view(conn, &meta, team_id)
}

pub fn list_teams_impl(conn: &Connection, tournament_id: i64) -> Result<Vec<TeamView>, DbError> {
    let meta = load_tournament_meta(conn, tournament_id)?;
    let ids: Vec<i64> = {
        let mut s = conn.prepare(
            "SELECT id FROM teams WHERE tournament_id = ?1
             ORDER BY CASE WHEN round_formed IS NULL THEN 0 ELSE 1 END, round_formed ASC, withdrawn ASC, id ASC",
        )?;
        s.query_map(params![tournament_id], |r| r.get(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(build_team_view(conn, &meta, id)?);
    }
    Ok(out)
}

pub fn remove_team_impl(conn: &mut Connection, team_id: i64) -> Result<(), DbError> {
    let tid: i64 = conn
        .query_row("SELECT tournament_id FROM teams WHERE id = ?1", params![team_id], |r| r.get(0))
        .optional()?
        .ok_or(DbError::NotFound)?;
    let meta = load_tournament_meta(conn, tid)?;
    if meta.status != "registration" {
        return Err(DbError::Validation(
            "Não podes apagar equipas com o torneio em curso; usa 'Desistir'.".into(),
        ));
    }
    let tx = conn.transaction()?;
    let member_ids = load_team_member_ids(&tx, team_id)?;
    tx.execute("DELETE FROM teams WHERE id = ?1", params![team_id])?;
    for pid in member_ids {
        let used: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM team_members WHERE player_id = ?1)",
            params![pid],
            |r| r.get(0),
        )?;
        if !used {
            tx.execute("DELETE FROM players WHERE id = ?1", params![pid])?;
        }
    }
    audit(&tx, "admin", "remove_team", "team", Some(team_id), None);
    tx.commit()?;
    Ok(())
}

pub fn withdraw_team_impl(conn: &mut Connection, team_id: i64) -> Result<(), DbError> {
    let tid: i64 = conn
        .query_row("SELECT tournament_id FROM teams WHERE id = ?1", params![team_id], |r| r.get(0))
        .optional()?
        .ok_or(DbError::NotFound)?;
    let meta = load_tournament_meta(conn, tid)?;

    let tx = conn.transaction()?;
    tx.execute("UPDATE teams SET withdrawn = 1 WHERE id = ?1", params![team_id])?;
    tx.execute(
        "UPDATE players SET withdrawn = 1 WHERE id IN (SELECT player_id FROM team_members WHERE team_id = ?1)",
        params![team_id],
    )?;
    forfeit_withdrawn_team_matches(&tx, &meta, team_id)?;
    check_victory_auto_finish(&tx, &meta)?;
    audit(&tx, "admin", "withdraw_team", "team", Some(team_id), None);
    tx.commit()?;
    Ok(())
}

pub fn substitute_player_impl(
    conn: &mut Connection,
    team_id: i64,
    old_player_id: i64,
    new_player_name: String,
) -> Result<TeamView, DbError> {
    let trimmed = new_player_name.trim().to_string();
    if trimmed.is_empty() {
        return Err(DbError::Validation("O nome do substituto não pode estar vazio.".into()));
    }
    let tid: i64 = conn
        .query_row("SELECT tournament_id FROM teams WHERE id = ?1", params![team_id], |r| r.get(0))
        .optional()?
        .ok_or(DbError::NotFound)?;
    let meta = load_tournament_meta(conn, tid)?;

    {
        let tx = conn.transaction()?;
        let slot: u32 = tx
            .query_row(
                "SELECT slot FROM team_members WHERE team_id = ?1 AND player_id = ?2",
                params![team_id, old_player_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| DbError::Validation("Esse jogador não pertence a esta equipa.".into()))?;

        tx.execute(
            "INSERT INTO players (tournament_id, name) VALUES (?1, ?2)",
            params![tid, trimmed],
        )?;
        let new_pid = tx.last_insert_rowid();

        tx.execute(
            "UPDATE team_members SET player_id = ?1 WHERE team_id = ?2 AND slot = ?3",
            params![new_pid, team_id, slot],
        )?;
        if slot == 1 {
            tx.execute("UPDATE teams SET player_a_id = ?1 WHERE id = ?2", params![new_pid, team_id])?;
        } else if slot == 2 {
            tx.execute("UPDATE teams SET player_b_id = ?1 WHERE id = ?2", params![new_pid, team_id])?;
        }
        tx.execute("UPDATE players SET withdrawn = 1 WHERE id = ?1", params![old_player_id])?;
        audit(
            &tx,
            "admin",
            "substitute_player",
            "team",
            Some(team_id),
            Some(&format!("{} -> {}", old_player_id, trimmed)),
        );
        tx.commit()?;
    }

    build_team_view(conn, &meta, team_id)
}

pub fn apply_penalty_impl(conn: &mut Connection, input: ApplyPenaltyInput) -> Result<(), DbError> {
    let ts = now()?;
    let tx = conn.transaction()?;
    match input.target_type.as_str() {
        "team" => {
            let ex: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM teams WHERE id = ?1 AND tournament_id = ?2)",
                params![input.target_id, input.tournament_id],
                |r| r.get(0),
            )?;
            if !ex {
                return Err(DbError::NotFound);
            }
            tx.execute(
                "INSERT INTO penalties (tournament_id, target_type, target_id, points, reason, created_at) VALUES (?1, 'team', ?2, ?3, ?4, ?5)",
                params![input.tournament_id, input.target_id, input.points, input.reason, ts],
            )?;
            tx.execute(
                "UPDATE teams SET penalty_points = COALESCE(
                    (SELECT SUM(points) FROM penalties WHERE tournament_id = ?1 AND target_type = 'team' AND target_id = ?2), 0
                 ) WHERE id = ?2 AND tournament_id = ?1",
                params![input.tournament_id, input.target_id],
            )?;
        }
        "player" => {
            let ex: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM players WHERE id = ?1 AND tournament_id = ?2)",
                params![input.target_id, input.tournament_id],
                |r| r.get(0),
            )?;
            if !ex {
                return Err(DbError::NotFound);
            }
            tx.execute(
                "INSERT INTO penalties (tournament_id, target_type, target_id, points, reason, created_at) VALUES (?1, 'player', ?2, ?3, ?4, ?5)",
                params![input.tournament_id, input.target_id, input.points, input.reason, ts],
            )?;
            tx.execute(
                "UPDATE players SET penalty_points = COALESCE(
                    (SELECT SUM(points) FROM penalties WHERE tournament_id = ?1 AND target_type = 'player' AND target_id = ?2), 0
                 ) WHERE id = ?2 AND tournament_id = ?1",
                params![input.tournament_id, input.target_id],
            )?;
        }
        other => {
            return Err(DbError::Validation(format!(
                "Alvo de penalização inválido: {}", other
            )));
        }
    }
    audit(
        &tx,
        "admin",
        "apply_penalty",
        &input.target_type,
        Some(input.target_id),
        input.reason.as_deref(),
    );
    tx.commit()?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
// TOURNAMENT START, ROUNDS, KNOCKOUT PROGRESSION & PIPELINE
// ═══════════════════════════════════════════════════════════════════════════

fn order_team_ids_for_draw(teams: &[Team], order: DrawOrder, seed: u64) -> Vec<i64> {
    let mut list = teams.to_vec();
    match order {
        DrawOrder::Shuffle => {
            let mut ids: Vec<i64> = list.iter().map(|t| t.id).collect();
            shuffle(&mut ids, seed);
            ids
        }
        DrawOrder::Seeded => {
            list.sort_by(|a, b| {
                let b_net = b.wins as i64 + b.penalty_points as i64;
                let a_net = a.wins as i64 + a.penalty_points as i64;
                b_net.cmp(&a_net).then_with(|| a.id.cmp(&b.id))
            });
            list.into_iter().map(|t| t.id).collect()
        }
        DrawOrder::Arrival | DrawOrder::Pots => list.into_iter().map(|t| t.id).collect(),
    }
}

fn form_individual_groups(
    conn: &Connection,
    meta: &TournamentMeta,
    players: &[Player],
    round: u32,
    avoid_partners: &HashSet<(i64, i64)>,
) -> Result<(Vec<Vec<i64>>, Vec<i64>), DbError> {
    let size = meta.team_size as usize;
    let round_seed = meta.seed.wrapping_add((round as u64).wrapping_mul(1013));
    if meta.behavior.draw_order == DrawOrder::Pots && round == 1 {
        let groups = group_people_pots(players, size, round_seed);
        let used: HashSet<i64> = groups.iter().flatten().copied().collect();
        let loose = players.iter().map(|p| p.id).filter(|id| !used.contains(id)).collect();
        return Ok((groups, loose));
    }
    if meta.behavior.draw_order == DrawOrder::Arrival && round == 1 {
        let mut ids: Vec<i64> = players.iter().map(|p| p.id).collect();
        let mut groups = Vec::new();
        while ids.len() >= size {
            groups.push(ids.drain(..size).collect());
        }
        return Ok((groups, ids));
    }
    if meta.behavior.draw_order == DrawOrder::Seeded && round == 1 {
        let mut sorted = players.to_vec();
        sorted.sort_by(|a, b| {
            a.pot
                .cmp(&b.pot)
                .then_with(|| b.wins.cmp(&a.wins))
                .then_with(|| a.id.cmp(&b.id))
        });
        let mut ids: Vec<i64> = sorted.into_iter().map(|p| p.id).collect();
        let mut groups = Vec::new();
        while ids.len() >= size {
            groups.push(ids.drain(..size).collect());
        }
        return Ok((groups, ids));
    }
    let (must, forbid) = load_preferences_maps(conn, meta.id)?;
    Ok(form_teams_with_constraints(
        players,
        size,
        round_seed,
        avoid_partners,
        &must,
        &forbid,
    ))
}

fn schedule_rotating_round(
    conn: &Connection,
    meta: &TournamentMeta,
    players: &[Player],
    round: u32,
    stage_name: &str,
    stage_id: Option<i64>,
    team_size_override: Option<u32>,
) -> Result<(), DbError> {
    let cooldown = meta.behavior.effective_cooldown();
    let eff_team_size = team_size_override.unwrap_or(meta.team_size);
    if eff_team_size == 2 && matches!(meta.behavior.pairing, Pairing::Mexicano | Pairing::Americano) {
        let (matchups, bye_players) = match meta.behavior.pairing {
            Pairing::Mexicano => generate_mexicano_round(players),
            _ => generate_americano_round(players, meta.seed.wrapping_add((round as u64).wrapping_mul(7919))),
        };
        for ((a1, a2), (b1, b2)) in matchups {
            let ta = insert_team_with_members(conn, meta.id, None, &[a1, a2], Some(round))?;
            let tb = insert_team_with_members(conn, meta.id, None, &[b1, b2], Some(round))?;
            conn.execute(
                "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage, stage_id) VALUES (?1, ?2, 0, ?3, ?4, 'pending', ?5, ?6)",
                params![meta.id, round, ta, tb, stage_name, stage_id],
            )?;
        }
        if !bye_players.is_empty() {
            let bye_tid = insert_team_with_members(conn, meta.id, None, &bye_players, Some(round))?;
            insert_bye_match(conn, meta.id, round, bye_tid, meta.behavior.bye_grants_win, stage_name, stage_id)?;
        }
        return Ok(());
    }

    let avoid_partners = if meta.behavior.repeat_partners {
        HashSet::new()
    } else {
        load_partner_history(conn, meta.id)?
    };
    let (groups, loose_players) = if eff_team_size == meta.team_size {
        form_individual_groups(conn, meta, players, round, &avoid_partners)?
    } else {
        let tmp_meta = TournamentMeta {
            id: meta.id,
            preset_id: meta.preset_id.clone(),
            name: meta.name.clone(),
            mode: meta.mode.clone(),
            status: meta.status.clone(),
            team_size: eff_team_size,
            tables_count: meta.tables_count,
            turns: meta.turns,
            scoring: meta.scoring.clone(),
            behavior: meta.behavior.clone(),
            tiebreakers: meta.tiebreakers.clone(),
            created_at: meta.created_at,
            finished_at: meta.finished_at,
            seed: meta.seed,
            raw_config: meta.raw_config.clone(),
        };
        form_individual_groups(conn, &tmp_meta, players, round, &avoid_partners)?
    };

    let mut wins_map = HashMap::new();
    for p in players {
        wins_map.insert(p.id, (p.wins as i64 + p.penalty_points as i64).max(0) as u32);
    }
    let opp_history = load_player_opponent_history(conn, meta.id)?;
    let by_level = meta.behavior.pairing != Pairing::Random;

    let (group_pairs, bye_group) = pair_groups_opts(
        &groups,
        &wins_map,
        &opp_history,
        round,
        cooldown,
        by_level,
        meta.seed.wrapping_add((round as u64).wrapping_mul(3571)),
    );

    for (ga, gb) in group_pairs {
        let ta = insert_team_with_members(conn, meta.id, None, &ga, Some(round))?;
        let tb = insert_team_with_members(conn, meta.id, None, &gb, Some(round))?;
        conn.execute(
            "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage, stage_id) VALUES (?1, ?2, 0, ?3, ?4, 'pending', ?5, ?6)",
            params![meta.id, round, ta, tb, stage_name, stage_id],
        )?;
    }

    let mut all_bye_players = bye_group.unwrap_or_default();
    all_bye_players.extend(loose_players);
    if !all_bye_players.is_empty() {
        let bye_tid = insert_team_with_members(conn, meta.id, None, &all_bye_players, Some(round))?;
        insert_bye_match(conn, meta.id, round, bye_tid, meta.behavior.bye_grants_win, stage_name, stage_id)?;
    }
    Ok(())
}

fn promote_ready_bracket_round(
    conn: &Connection,
    tournament_id: i64,
    round: u32,
    stage_id: Option<i64>,
    bye_grants_win: bool,
) -> Result<(), DbError> {
    let ts = now()?;
    let rows: Vec<(i64, Option<u32>, i64, Option<i64>)> = {
        let mut s = conn.prepare(
            "SELECT id, bracket_position, team_a_id, team_b_id
             FROM matches WHERE tournament_id = ?1 AND stage_id IS ?2 AND round = ?3 AND status = 'draft'",
        )?;
        s.query_map(params![tournament_id, stage_id, round], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<Vec<_>, _>>()?
    };

    if rows.is_empty() {
        return Ok(());
    }

    let is_withdrawn = |tid: i64| -> Result<bool, DbError> {
        if tid <= 0 {
            return Ok(false);
        }
        let w: Option<i64> = conn
            .query_row("SELECT withdrawn FROM teams WHERE id = ?1", params![tid], |r| r.get(0))
            .optional()?;
        Ok(w.map(|v| v != 0).unwrap_or(false))
    };

    for (mid, bpos_opt, ta, tb_opt) in rows {
        let pos = bpos_opt.unwrap_or(0);
        if round >= 2 {
            let mut fs = conn.prepare(
                "SELECT status FROM matches
                 WHERE tournament_id = ?1 AND stage_id IS ?2 AND round = ?3
                   AND COALESCE(bracket_position, table_no) IN (?4, ?5)",
            )?;
            let feeder_statuses: Vec<String> = fs
                .query_map(
                    params![tournament_id, stage_id, round - 1, pos * 2, pos * 2 + 1],
                    |r| r.get(0),
                )?
                .collect::<Result<Vec<_>, _>>()?;
            if feeder_statuses.iter().any(|st| st != "finished") {
                continue;
            }
        }

        let tb = tb_opt.unwrap_or(0);
        let has_a = ta > 0;
        let has_b = tb > 0;

        if has_a && has_b {
            let a_w = is_withdrawn(ta)?;
            let b_w = is_withdrawn(tb)?;
            if a_w && !b_w {
                conn.execute(
                    "UPDATE matches SET status = 'finished', score_a = 0, score_b = 1, result_type = 'withdrawal', finished_at = ?1 WHERE id = ?2",
                    params![ts, mid],
                )?;
                apply_team_stat_delta(conn, tb, 1, 0, 0, 1, 0)?;
                apply_team_stat_delta(conn, ta, 0, 1, 0, 0, 1)?;
                propagate_bracket_winner(conn, tournament_id, mid, tb)?;
                promote_ready_bracket_round(conn, tournament_id, round + 1, stage_id, bye_grants_win)?;
            } else if b_w && !a_w {
                conn.execute(
                    "UPDATE matches SET status = 'finished', score_a = 1, score_b = 0, result_type = 'withdrawal', finished_at = ?1 WHERE id = ?2",
                    params![ts, mid],
                )?;
                apply_team_stat_delta(conn, ta, 1, 0, 0, 1, 0)?;
                apply_team_stat_delta(conn, tb, 0, 1, 0, 0, 1)?;
                propagate_bracket_winner(conn, tournament_id, mid, ta)?;
                promote_ready_bracket_round(conn, tournament_id, round + 1, stage_id, bye_grants_win)?;
            } else if a_w && b_w {
                conn.execute(
                    "UPDATE matches SET status = 'finished', score_a = 0, score_b = 0, result_type = 'withdrawal', finished_at = ?1 WHERE id = ?2",
                    params![ts, mid],
                )?;
            } else {
                conn.execute("UPDATE matches SET status = 'pending' WHERE id = ?1", params![mid])?;
            }
        } else if has_a && !has_b {
            let sa = if bye_grants_win { 1u32 } else { 0u32 };
            conn.execute(
                "UPDATE matches SET status = 'finished', score_a = ?1, score_b = 0, result_type = 'bye', finished_at = ?2 WHERE id = ?3",
                params![sa, ts, mid],
            )?;
            if bye_grants_win {
                apply_team_stat_delta(conn, ta, 1, 0, 0, 0, 0)?;
            }
            propagate_bracket_winner(conn, tournament_id, mid, ta)?;
            promote_ready_bracket_round(conn, tournament_id, round + 1, stage_id, bye_grants_win)?;
        } else if !has_a && has_b {
            let sb = if bye_grants_win { 1u32 } else { 0u32 };
            conn.execute(
                "UPDATE matches SET status = 'finished', score_a = 0, score_b = ?1, result_type = 'bye', finished_at = ?2 WHERE id = ?3",
                params![sb, ts, mid],
            )?;
            if bye_grants_win {
                apply_team_stat_delta(conn, tb, 1, 0, 0, 0, 0)?;
            }
            propagate_bracket_winner(conn, tournament_id, mid, tb)?;
            promote_ready_bracket_round(conn, tournament_id, round + 1, stage_id, bye_grants_win)?;
        }
    }
    Ok(())
}

pub fn start_tournament_impl(conn: &mut Connection, id: i64) -> Result<TournamentView, DbError> {
    let meta = load_tournament_meta(conn, id)?;
    if meta.status != "registration" {
        return Err(DbError::Validation("O torneio já foi iniciado.".into()));
    }

    {
        let tx = conn.transaction()?;
        let stage0: Option<(i64, String, String, u32)> = tx
            .query_row(
                "SELECT id, name, format, team_size FROM tournament_stages WHERE tournament_id = ?1 AND stage_index = 0 LIMIT 1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let stage_id = stage0.as_ref().map(|s| s.0);
        let stage_name = stage0.as_ref().map(|s| s.1.as_str()).unwrap_or("main").to_string();
        let start_mode = stage0
            .as_ref()
            .map(|s| s.2.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(meta.mode.as_str())
            .to_string();
        let start_team_size = stage0.as_ref().map(|s| s.3).unwrap_or(meta.team_size);
        let cooldown = meta.behavior.effective_cooldown();

        match start_mode.as_str() {
            "fixed_pairs" => {
                let teams = load_active_teams(&tx, id)?;
                if teams.len() < 2 {
                    return Err(DbError::Validation(
                        "Precisas de pelo menos 2 equipas inscritas para iniciar.".into(),
                    ));
                }
                let (pairs, bye) = if meta.behavior.pairing == Pairing::Random {
                    pair_random(&teams, meta.seed.wrapping_add(1))
                } else {
                    pair_by_level_opts(&teams, &HashMap::new(), 1, cooldown)
                };
                for (ta, tb) in pairs {
                    tx.execute(
                        "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage, stage_id) VALUES (?1, 1, 0, ?2, ?3, 'pending', ?4, ?5)",
                        params![id, ta, tb, stage_name, stage_id],
                    )?;
                }
                if let Some(bye_tid) = bye {
                    insert_bye_match(&tx, id, 1, bye_tid, meta.behavior.bye_grants_win, &stage_name, stage_id)?;
                }
            }
            "random_once" => {
                let players = load_players(&tx, id)?;
                let min_needed = (start_team_size * 2) as usize;
                if players.len() < min_needed {
                    return Err(DbError::Validation(format!(
                        "Precisas de pelo menos {} jogadores inscritos para iniciar.", min_needed
                    )));
                }
                let (groups, _) = form_individual_groups(&tx, &meta, &players, 1, &HashSet::new())?;
                let mut formed_teams = Vec::with_capacity(groups.len());
                for g in groups {
                    let tid = insert_team_with_members(&tx, id, None, &g, None)?;
                    formed_teams.push(Team {
                        id: tid,
                        tournament_id: id,
                        name: None,
                        player_a_id: g.first().copied().unwrap_or(0),
                        player_b_id: g.get(1).copied(),
                        round_formed: None,
                        wins: 0,
                        losses: 0,
                        draws: 0,
                        points_for: 0,
                        points_against: 0,
                        penalty_points: 0,
                    });
                }
                let (pairs, bye) = if meta.behavior.pairing == Pairing::Random {
                    pair_random(&formed_teams, meta.seed.wrapping_add(1))
                } else {
                    pair_by_level_opts(&formed_teams, &HashMap::new(), 1, cooldown)
                };
                for (ta, tb) in pairs {
                    tx.execute(
                        "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage, stage_id) VALUES (?1, 1, 0, ?2, ?3, 'pending', ?4, ?5)",
                        params![id, ta, tb, stage_name, stage_id],
                    )?;
                }
                if let Some(bye_tid) = bye {
                    insert_bye_match(&tx, id, 1, bye_tid, meta.behavior.bye_grants_win, &stage_name, stage_id)?;
                }
            }
            "rotating" => {
                let players = load_players(&tx, id)?;
                let min_needed = (start_team_size * 2) as usize;
                if players.len() < min_needed {
                    return Err(DbError::Validation(format!(
                        "Precisas de pelo menos {} jogadores inscritos para iniciar.", min_needed
                    )));
                }
                schedule_rotating_round(&tx, &meta, &players, 1, &stage_name, stage_id, Some(start_team_size))?;
            }
            "knockout" => {
                let teams = load_active_teams(&tx, id)?;
                if teams.len() < 2 {
                    return Err(DbError::Validation(
                        "Precisas de pelo menos 2 equipas inscritas para iniciar.".into(),
                    ));
                }
                let ordered_ids = order_team_ids_for_draw(&teams, meta.behavior.draw_order, meta.seed);
                let bracket = generate_bracket(&ordered_ids);
                let ts = now()?;
                for bm in &bracket {
                    let is_bye = bm.winner_id.is_some();
                    let sa = if is_bye {
                        Some(if meta.behavior.bye_grants_win && bm.winner_id == bm.team_a_id { 1u32 } else { 0u32 })
                    } else {
                        None
                    };
                    let sb = if is_bye {
                        Some(if meta.behavior.bye_grants_win && bm.winner_id == bm.team_b_id { 1u32 } else { 0u32 })
                    } else {
                        None
                    };
                    tx.execute(
                        "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status, score_a, score_b, result_type, finished_at, stage, stage_id)
                         VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                        params![
                            id,
                            bm.round,
                            bm.position,
                            bm.team_a_id.unwrap_or(0),
                            bm.team_b_id,
                            if is_bye { "finished" } else { "pending" },
                            sa,
                            sb,
                            if is_bye { Some("bye") } else { None },
                            if is_bye { Some(ts) } else { None },
                            stage_name,
                            stage_id
                        ],
                    )?;
                    if is_bye && meta.behavior.bye_grants_win {
                        if let Some(wid) = bm.winner_id {
                            apply_team_stat_delta(&tx, wid, 1, 0, 0, 0, 0)?;
                        }
                    }
                }
                let bsize = ordered_ids.len().next_power_of_two();
                let max_r = bracket_rounds(ordered_ids.len());
                for r in 2..=max_r {
                    for pos in 0..bracket_slots(bsize, r) {
                        tx.execute(
                            "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status, stage, stage_id)
                             VALUES (?1, ?2, ?3, 0, 0, NULL, 'draft', ?4, ?5)",
                            params![id, r, pos as u32, stage_name, stage_id],
                        )?;
                    }
                }
                let byes: Vec<(i64, i64)> = {
                    let mut s = tx.prepare(
                        "SELECT id, COALESCE(NULLIF(team_a_id, 0), team_b_id)
                         FROM matches WHERE tournament_id = ?1 AND stage_id IS ?2 AND round = 1 AND result_type = 'bye'",
                    )?;
                    s.query_map(params![id, stage_id], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<Result<Vec<_>, _>>()?
                };
                for (mid, wid) in byes {
                    propagate_bracket_winner(&tx, id, mid, wid)?;
                }
                promote_ready_bracket_round(&tx, id, 2, stage_id, meta.behavior.bye_grants_win)?;
            }
            "league" => {
                let teams = load_active_teams(&tx, id)?;
                if teams.len() < 2 {
                    return Err(DbError::Validation(
                        "Precisas de pelo menos 2 equipas inscritas para iniciar.".into(),
                    ));
                }
                let ordered_ids = order_team_ids_for_draw(&teams, meta.behavior.draw_order, meta.seed);
                let schedule = generate_round_robin(&ordered_ids, meta.turns);
                for (round, ta, tb_opt) in schedule {
                    if let Some(tb) = tb_opt {
                        tx.execute(
                            "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage, stage_id)
                             VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6, ?7)",
                            params![id, round, ta, tb, if round == 1 { "pending" } else { "draft" }, stage_name, stage_id],
                        )?;
                    } else if round == 1 {
                        insert_bye_match(&tx, id, round, ta, meta.behavior.bye_grants_win, &stage_name, stage_id)?;
                    } else {
                        tx.execute(
                            "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, result_type, status, stage, stage_id)
                             VALUES (?1, ?2, 0, ?3, NULL, 'bye', 'draft', ?4, ?5)",
                            params![id, round, ta, stage_name, stage_id],
                        )?;
                    }
                }
            }
            other => return Err(DbError::Validation(format!("Modo não suportado: {}", other))),
        }

        tx.execute("UPDATE tournaments SET status = 'running' WHERE id = ?1", params![id])?;
        if let Some(sid) = stage_id {
            tx.execute(
                "UPDATE tournament_stages SET status = 'running' WHERE id = ?1 AND status = 'pending'",
                params![sid],
            )?;
        }
        audit(&tx, "admin", "start", "tournament", Some(id), None);
        tx.commit()?;
    }

    get_tournament_impl(conn, id)
}

pub fn next_round_impl(conn: &mut Connection, id: i64) -> Result<TournamentView, DbError> {
    let meta = load_tournament_meta(conn, id)?;
    if meta.status != "running" {
        return Err(DbError::Validation("O torneio não está em execução.".into()));
    }

    let running_stage: Option<(i64, usize, String, String, u32)> = conn
        .query_row(
            "SELECT id, stage_index, name, format, team_size
             FROM tournament_stages WHERE tournament_id = ?1 AND status = 'running'
             ORDER BY stage_index ASC LIMIT 1",
            params![id],
            |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;

    let effective_stage_id = running_stage.as_ref().map(|s| s.0);
    let effective_stage_index = running_stage.as_ref().map(|s| s.1).unwrap_or(0);
    let effective_stage_name = running_stage.as_ref().map(|s| s.2.as_str()).unwrap_or("main").to_string();
    let effective_mode = running_stage
        .as_ref()
        .map(|s| s.3.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(meta.mode.as_str())
        .to_string();
    let effective_team_size = running_stage.as_ref().map(|s| s.4).unwrap_or(meta.team_size);

    let current_round: u32 = if let Some(sid) = effective_stage_id {
        conn.query_row(
            "SELECT COALESCE(MAX(CASE WHEN status != 'draft' THEN round ELSE 0 END), 0)
             FROM matches WHERE tournament_id = ?1 AND stage_id = ?2",
            params![id, sid],
            |r| r.get(0),
        )?
    } else {
        conn.query_row(
            "SELECT COALESCE(MAX(CASE WHEN status != 'draft' THEN round ELSE 0 END), 0)
             FROM matches WHERE tournament_id = ?1",
            params![id],
            |r| r.get(0),
        )?
    };
    let open_in_round: bool = if let Some(sid) = effective_stage_id {
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND stage_id = ?2 AND round = ?3 AND status != 'finished')",
            params![id, sid, current_round],
            |r| r.get(0),
        )?
    } else {
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND round = ?2 AND status != 'finished')",
            params![id, current_round],
            |r| r.get(0),
        )?
    };
    if open_in_round {
        return Err(DbError::Validation(format!(
            "Ainda há jogos por terminar na ronda {}.", current_round
        )));
    }

    {
        let tx = conn.transaction()?;
        let next_r = current_round + 1;
        let cooldown = meta.behavior.effective_cooldown();

        match effective_mode.as_str() {
            "knockout" => {
                let has_next: bool = if let Some(sid) = effective_stage_id {
                    tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND stage_id = ?2 AND round = ?3)",
                        params![id, sid, next_r],
                        |r| r.get(0),
                    )?
                } else {
                    tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND round = ?2)",
                        params![id, next_r],
                        |r| r.get(0),
                    )?
                };
                if !has_next {
                    if let Some(sid) = effective_stage_id {
                        tx.execute(
                            "UPDATE tournament_stages SET status = 'finished' WHERE id = ?1",
                            params![sid],
                        )?;
                    }
                    let has_pending_stage: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM tournament_stages WHERE tournament_id = ?1 AND status = 'pending')",
                        params![id],
                        |r| r.get(0),
                    )?;
                    if !has_pending_stage {
                        tx.execute(
                            "UPDATE tournaments SET status = 'finished', finished_at = ?1 WHERE id = ?2",
                            params![now()?, id],
                        )?;
                    }
                } else {
                    promote_ready_bracket_round(&tx, id, next_r, effective_stage_id, meta.behavior.bye_grants_win)?;
                }
            }
            "league" => {
                let has_next: bool = if let Some(sid) = effective_stage_id {
                    tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND stage_id = ?2 AND round = ?3)",
                        params![id, sid, next_r],
                        |r| r.get(0),
                    )?
                } else {
                    tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND round = ?2)",
                        params![id, next_r],
                        |r| r.get(0),
                    )?
                };
                if !has_next {
                    if let Some(sid) = effective_stage_id {
                        tx.execute(
                            "UPDATE tournament_stages SET status = 'finished' WHERE id = ?1",
                            params![sid],
                        )?;
                    }
                    let has_pending_stage: bool = tx.query_row(
                        "SELECT EXISTS(SELECT 1 FROM tournament_stages WHERE tournament_id = ?1 AND status = 'pending')",
                        params![id],
                        |r| r.get(0),
                    )?;
                    if !has_pending_stage {
                        tx.execute(
                            "UPDATE tournaments SET status = 'finished', finished_at = ?1 WHERE id = ?2",
                            params![now()?, id],
                        )?;
                    }
                } else {
                    if let Some(sid) = effective_stage_id {
                        tx.execute(
                            "UPDATE matches SET status = 'pending' WHERE tournament_id = ?1 AND stage_id = ?2 AND round = ?3 AND status = 'draft' AND result_type IS NULL",
                            params![id, sid, next_r],
                        )?;
                    } else {
                        tx.execute(
                            "UPDATE matches SET status = 'pending' WHERE tournament_id = ?1 AND round = ?2 AND status = 'draft' AND result_type IS NULL",
                            params![id, next_r],
                        )?;
                    }
                    let byes: Vec<(i64, i64)> = if let Some(sid) = effective_stage_id {
                        let mut s = tx.prepare(
                            "SELECT id, team_a_id FROM matches WHERE tournament_id = ?1 AND stage_id = ?2 AND round = ?3 AND status = 'draft' AND result_type = 'bye'",
                        )?;
                        s.query_map(params![id, sid, next_r], |r| Ok((r.get(0)?, r.get(1)?)))?
                            .collect::<Result<Vec<_>, _>>()?
                    } else {
                        let mut s = tx.prepare(
                            "SELECT id, team_a_id FROM matches WHERE tournament_id = ?1 AND round = ?2 AND status = 'draft' AND result_type = 'bye'",
                        )?;
                        s.query_map(params![id, next_r], |r| Ok((r.get(0)?, r.get(1)?)))?
                            .collect::<Result<Vec<_>, _>>()?
                    };
                    let ts = now()?;
                    for (mid, tid) in byes {
                        tx.execute(
                            "UPDATE matches SET status = 'finished', score_a = ?1, score_b = 0, finished_at = ?2 WHERE id = ?3",
                            params![if meta.behavior.bye_grants_win { 1u32 } else { 0u32 }, ts, mid],
                        )?;
                        if meta.behavior.bye_grants_win {
                            apply_team_stat_delta(&tx, tid, 1, 0, 0, 0, 0)?;
                        }
                    }
                }
            }
            "fixed_pairs" | "random_once" => {
                let mut teams = load_active_teams(&tx, id)?;
                if let (Some(sid), true) = (effective_stage_id, effective_stage_index > 0) {
                    let allowed: HashSet<i64> = {
                        let mut s = tx.prepare(
                            "SELECT DISTINCT team_id FROM stage_participants WHERE stage_id = ?1 AND team_id IS NOT NULL",
                        )?;
                        s.query_map(params![sid], |r| r.get(0))?
                            .collect::<Result<HashSet<_>, _>>()?
                    };
                    if !allowed.is_empty() {
                        teams.retain(|t| allowed.contains(&t.id));
                    }
                }
                if teams.len() < 2 {
                    return Err(DbError::Validation(
                        "Não há equipas ativas suficientes para nova ronda.".into(),
                    ));
                }
                let history = load_opponent_history(&tx, id)?;
                let (pairs, bye) = if meta.behavior.pairing == Pairing::Random {
                    pair_random(&teams, meta.seed.wrapping_add((next_r as u64).wrapping_mul(4099)))
                } else {
                    pair_by_level_opts(&teams, &history, next_r, cooldown)
                };
                for (ta, tb) in pairs {
                    tx.execute(
                        "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage, stage_id) VALUES (?1, ?2, 0, ?3, ?4, 'pending', ?5, ?6)",
                        params![id, next_r, ta, tb, effective_stage_name, effective_stage_id],
                    )?;
                }
                if let Some(bye_tid) = bye {
                    insert_bye_match(&tx, id, next_r, bye_tid, meta.behavior.bye_grants_win, &effective_stage_name, effective_stage_id)?;
                }
            }
            "rotating" => {
                let mut players = load_players(&tx, id)?;
                if let (Some(sid), true) = (effective_stage_id, effective_stage_index > 0) {
                    let allowed: HashSet<i64> = {
                        let mut s = tx.prepare(
                            "SELECT DISTINCT player_id FROM stage_participants WHERE stage_id = ?1",
                        )?;
                        s.query_map(params![sid], |r| r.get(0))?
                            .collect::<Result<HashSet<_>, _>>()?
                    };
                    if !allowed.is_empty() {
                        players.retain(|p| allowed.contains(&p.id));
                    }
                }
                let min_needed = (effective_team_size * 2) as usize;
                if players.len() < min_needed {
                    return Err(DbError::Validation(format!(
                        "Precisas de pelo menos {} jogadores ativos para nova ronda.", min_needed
                    )));
                }
                schedule_rotating_round(&tx, &meta, &players, next_r, &effective_stage_name, effective_stage_id, Some(effective_team_size))?;
            }
            other => return Err(DbError::Validation(format!("Modo inválido: {}", other))),
        }

        audit(&tx, "admin", "next_round", "tournament", Some(id), Some(&format!("round={}", next_r)));
        tx.commit()?;
    }

    get_tournament_impl(conn, id)
}

pub fn promote_to_knockout_impl(
    conn: &mut Connection,
    input: PromoteToKnockoutInput,
) -> Result<Vec<i64>, DbError> {
    crate::engine::promote_to_knockout(conn, input.tournament_id, input.top_per_group, &input.tiebreakers)
}

pub fn set_tournament_pipeline_impl(
    conn: &mut Connection,
    tournament_id: i64,
    stages: Vec<StageConfig>,
    priority_rules: Vec<PriorityCriterion>,
) -> Result<(), DbError> {
    let meta = load_tournament_meta(conn, tournament_id)?;
    let tx = conn.transaction()?;

    let old_id_to_idx: HashMap<i64, usize> = {
        let mut s = tx.prepare(
            "SELECT id, stage_index FROM tournament_stages WHERE tournament_id = ?1 ORDER BY stage_index ASC",
        )?;
        s.query_map(params![tournament_id], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))?
            .collect::<Result<HashMap<_, _>, _>>()?
    };

    struct MatchSnapshot {
        id: i64,
        stage_index: usize,
        stage: String,
    }
    let match_snapshots: Vec<MatchSnapshot> = {
        let mut s = tx.prepare("SELECT id, stage_id, stage FROM matches WHERE tournament_id = ?1")?;
        s.query_map(params![tournament_id], |r| {
            let sid: Option<i64> = r.get(1)?;
            let idx = sid.and_then(|v| old_id_to_idx.get(&v).copied()).unwrap_or(0);
            Ok(MatchSnapshot {
                id: r.get(0)?,
                stage_index: idx,
                stage: r.get(2)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?
    };

    let old_participants: Vec<(i64, Option<i64>, Option<i64>, usize)> = {
        let mut s = tx.prepare(
            "SELECT sp.player_id, sp.team_id, sp.advanced_at, st.stage_index
             FROM stage_participants sp
             JOIN tournament_stages st ON st.id = sp.stage_id
             WHERE st.tournament_id = ?1",
        )?;
        s.query_map(params![tournament_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? as usize))
        })?
        .collect::<Result<Vec<_>, _>>()?
    };

    // Detach matches before deleting old stages so ON DELETE CASCADE never wipes matches
    tx.execute("UPDATE matches SET stage_id = NULL WHERE tournament_id = ?1", params![tournament_id])?;
    tx.execute("DELETE FROM tournament_stages WHERE tournament_id = ?1", params![tournament_id])?;

    let mut new_idx_to_id: HashMap<usize, i64> = HashMap::new();
    for (idx, st) in stages.iter().enumerate() {
        tx.execute(
            "INSERT INTO tournament_stages (
                tournament_id, stage_index, name, format, team_size,
                team_formation_json, advancement_json, scoring_override_json,
                scheduling_policy_json, match_priority, status
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'pending')",
            params![
                tournament_id,
                idx as i64,
                st.name,
                st.format.as_str(),
                st.team_size,
                serde_json::to_string(&st.team_formation).map_err(|e| DbError::Internal(e.to_string()))?,
                serde_json::to_string(&st.advancement).map_err(|e| DbError::Internal(e.to_string()))?,
                st.scoring_override
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(|e| DbError::Internal(e.to_string()))?,
                serde_json::to_string(&st.scheduling).map_err(|e| DbError::Internal(e.to_string()))?,
                st.match_priority,
            ],
        )?;
        new_idx_to_id.insert(idx, tx.last_insert_rowid());
    }

    for ms in &match_snapshots {
        if let Some(&target_idx) = if new_idx_to_id.contains_key(&ms.stage_index) {
            Some(&ms.stage_index)
        } else if !new_idx_to_id.is_empty() {
            Some(&0usize)
        } else {
            None
        } {
            let sid = new_idx_to_id[&target_idx];
            let st_name = stages
                .get(target_idx)
                .map(|s| s.name.as_str())
                .unwrap_or(&ms.stage);
            tx.execute(
                "UPDATE matches SET stage_id = ?1, stage = ?2 WHERE id = ?3",
                params![sid, st_name, ms.id],
            )?;
        }
    }

    for (pid, tid, adv_at, sidx) in old_participants {
        if let Some(&sid) = new_idx_to_id.get(&sidx) {
            tx.execute(
                "INSERT INTO stage_participants (stage_id, player_id, team_id, advanced_at) VALUES (?1, ?2, ?3, ?4)",
                params![sid, pid, tid, adv_at],
            )?;
        }
    }

    let mut has_pending_stage = false;
    for idx in 0..stages.len() {
        let sid = new_idx_to_id[&idx];
        let (total, open_cnt): (i64, i64) = tx.query_row(
            "SELECT COUNT(*), COALESCE(SUM(CASE WHEN status != 'finished' THEN 1 ELSE 0 END), 0)
             FROM matches WHERE tournament_id = ?1 AND stage_id = ?2",
            params![tournament_id, sid],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let next_status = if total > 0 {
            if open_cnt > 0 { "running" } else { "finished" }
        } else if meta.status != "registration" && idx == 0 && match_snapshots.is_empty() {
            "running"
        } else {
            "pending"
        };
        if next_status == "pending" {
            has_pending_stage = true;
        }
        tx.execute(
            "UPDATE tournament_stages SET status = ?1 WHERE id = ?2",
            params![next_status, sid],
        )?;
    }

    if meta.status == "finished" && has_pending_stage {
        tx.execute(
            "UPDATE tournaments SET status = 'running', finished_at = NULL WHERE id = ?1",
            params![tournament_id],
        )?;
    }

    let mut cfg_map = meta.raw_config.as_object().cloned().unwrap_or_default();
    cfg_map.insert("priority_rules".into(), serde_json::json!(priority_rules));
    tx.execute(
        "UPDATE tournaments SET config_json = ?1 WHERE id = ?2",
        params![serde_json::Value::Object(cfg_map).to_string(), tournament_id],
    )?;
    audit(
        &tx,
        "admin",
        "set_pipeline",
        "tournament",
        Some(tournament_id),
        Some(&format!("stages={}", stages.len())),
    );
    tx.commit()?;
    Ok(())
}

pub fn get_tournament_pipeline_impl(
    conn: &Connection,
    tournament_id: i64,
) -> Result<PipelineView, DbError> {
    let meta = load_tournament_meta(conn, tournament_id)?;
    let priority_rules = meta
        .raw_config
        .get("priority_rules")
        .and_then(|v| serde_json::from_value::<Vec<PriorityCriterion>>(v.clone()).ok())
        .unwrap_or_default();

    let mut s = conn.prepare(
        "SELECT id, tournament_id, stage_index, name, format, team_size,
                team_formation_json, advancement_json, scoring_override_json,
                scheduling_policy_json, match_priority, status
         FROM tournament_stages WHERE tournament_id = ?1 ORDER BY stage_index ASC",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        let fmt_str: String = r.get(4)?;
        let tf_str: String = r.get(6)?;
        let adv_str: String = r.get(7)?;
        let sc_str: Option<String> = r.get(8)?;
        let pol_str: String = r.get(9)?;
        Ok(StageView {
            id: r.get(0)?,
            tournament_id: r.get(1)?,
            stage_index: r.get::<_, i64>(2)? as usize,
            name: r.get(3)?,
            format: TournamentMode::from_str(&fmt_str).unwrap_or(TournamentMode::League),
            team_size: r.get(5)?,
            team_formation: serde_json::from_str(&tf_str).unwrap_or(TeamFormationRule::Manual),
            advancement: serde_json::from_str(&adv_str).unwrap_or(AdvancementRule::None),
            scoring_override: sc_str.and_then(|s| serde_json::from_str(&s).ok()),
            scheduling: serde_json::from_str(&pol_str).unwrap_or_default(),
            match_priority: r.get(10)?,
            status: r.get(11)?,
        })
    })?;
    let stages = rows.collect::<Result<Vec<_>, _>>()?;

    Ok(PipelineView {
        tournament_id,
        stages,
        priority_rules,
    })
}

fn select_advancing_teams(
    conn: &Connection,
    tournament_id: i64,
    advancement: &AdvancementRule,
    fallback_count: u32,
    fallback_tb: &[Tiebreaker],
    target_team_size: u32,
) -> Result<Vec<i64>, DbError> {
    let ctx = build_team_tiebreak_ctx(conn, tournament_id)?;
    let mut teams: Vec<(i64, u32, u32, u32, u32, u32, i32)> = {
        let mut s = conn.prepare(
            "SELECT id, wins, draws, losses, points_for, points_against, penalty_points
             FROM teams WHERE tournament_id = ?1 AND withdrawn = 0 AND round_formed IS NULL ORDER BY id ASC",
        )?;
        s.query_map(params![tournament_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
        })?
        .collect::<Result<Vec<_>, _>>()?
    };

    if teams.is_empty() {
        let mut players: Vec<(i64, String, u32, u32, u32, u32, u32, i32)> = {
            let mut s = conn.prepare(
                "SELECT id, name, wins, draws, losses, points_for, points_against, penalty_points
                 FROM players WHERE tournament_id = ?1 AND withdrawn = 0 ORDER BY id ASC",
            )?;
            s.query_map(params![tournament_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
            })?
            .collect::<Result<Vec<_>, _>>()?
        };
        let empty_ctx = crate::engine::TiebreakContext::default();
        let tb = match advancement {
            AdvancementRule::TopN { tiebreakers, .. } | AdvancementRule::TopNPerGroup { tiebreakers, .. } => {
                if tiebreakers.is_empty() { fallback_tb } else { tiebreakers.as_slice() }
            }
            _ => fallback_tb,
        };
        sort_by_tiebreakers_with_ctx(&mut players, tb, &empty_ctx, |p| (p.0, p.2, p.3, p.4, p.5, p.6, p.7));
        let desired = match advancement {
            AdvancementRule::TopN { count, .. } => *count as usize,
            AdvancementRule::TopNPerGroup { groups, per_group, .. } => (*groups as usize) * (*per_group as usize),
            AdvancementRule::WinningTeam => 1,
            AdvancementRule::None => fallback_count as usize,
        };
        let team_sz = (target_team_size as usize).max(1);
        let mut formed = Vec::new();
        if team_sz == 1 {
            for p in players.into_iter().take(desired) {
                formed.push(insert_team_with_members(conn, tournament_id, Some(&p.1), &[p.0], None)?);
            }
        } else {
            let cap = players.len().min(desired * team_sz);
            let pool: Vec<i64> = players.into_iter().take(cap).map(|p| p.0).collect();
            for chunk in pool.chunks_exact(team_sz) {
                formed.push(insert_team_with_members(conn, tournament_id, None, chunk, None)?);
            }
        }
        return Ok(formed);
    }

    match advancement {
        AdvancementRule::TopN { count, tiebreakers } => {
            let tb = if tiebreakers.is_empty() { fallback_tb } else { tiebreakers.as_slice() };
            sort_by_tiebreakers_with_ctx(&mut teams, tb, &ctx, |t| *t);
            Ok(teams.into_iter().take(*count as usize).map(|t| t.0).collect())
        }
        AdvancementRule::TopNPerGroup { groups, per_group, tiebreakers } => {
            let g_count = (*groups as usize).max(1);
            let tb = if tiebreakers.is_empty() { fallback_tb } else { tiebreakers.as_slice() };
            let mut buckets: Vec<Vec<(i64, u32, u32, u32, u32, u32, i32)>> = vec![Vec::new(); g_count];
            for (idx, t) in teams.into_iter().enumerate() {
                buckets[idx % g_count].push(t);
            }
            let mut selected = Vec::new();
            for bucket in &mut buckets {
                sort_by_tiebreakers_with_ctx(bucket, tb, &ctx, |t| *t);
                selected.extend(bucket.iter().take(*per_group as usize).map(|t| t.0));
            }
            Ok(selected)
        }
        AdvancementRule::WinningTeam => {
            sort_by_tiebreakers_with_ctx(&mut teams, fallback_tb, &ctx, |t| *t);
            Ok(teams.into_iter().take(1).map(|t| t.0).collect())
        }
        AdvancementRule::None => {
            sort_by_tiebreakers_with_ctx(&mut teams, fallback_tb, &ctx, |t| *t);
            Ok(teams.into_iter().take(fallback_count as usize).map(|t| t.0).collect())
        }
    }
}

pub fn advance_stage_impl(
    conn: &mut Connection,
    tournament_id: i64,
    stage_index: usize,
) -> Result<Vec<i64>, DbError> {
    let meta = load_tournament_meta(conn, tournament_id)?;
    let pipeline = get_tournament_pipeline_impl(conn, tournament_id)?;
    let stage = pipeline
        .stages
        .iter()
        .find(|s| s.stage_index == stage_index)
        .ok_or(DbError::NotFound)?
        .clone();

    if stage.status != "pending" {
        return Err(DbError::Validation("Esta fase já foi iniciada ou concluída.".into()));
    }

    let prev_stage = if stage_index > 0 {
        pipeline.stages.iter().find(|s| s.stage_index == stage_index - 1).cloned()
    } else {
        None
    };

    if let Some(ref ps) = prev_stage {
        let open_prev: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND stage_id = ?2 AND status != 'finished')",
            params![tournament_id, ps.id],
            |r| r.get(0),
        )?;
        if open_prev {
            return Err(DbError::Validation(format!(
                "Ainda há jogos por terminar na fase '{}'.", ps.name
            )));
        }
    }

    let prev_advancement = prev_stage
        .as_ref()
        .map(|s| s.advancement.clone())
        .unwrap_or(AdvancementRule::None);

    let def_tb = default_tiebreakers();
    let tx = conn.transaction()?;
    let selected_teams: Vec<i64> = match &stage.team_formation {
        TeamFormationRule::RegisterAll { draw_order } => {
            let mut ids: Vec<i64> = load_active_teams(&tx, tournament_id)?.into_iter().map(|t| t.id).collect();
            if *draw_order == DrawOrder::Shuffle {
                shuffle(&mut ids, meta.seed.wrapping_add((stage_index as u64).wrapping_mul(7919)));
            }
            ids
        }
        TeamFormationRule::PromoteTopN { from_stage_index, count, tiebreakers, draw_order } => {
            let source_adv = pipeline
                .stages
                .iter()
                .find(|s| s.stage_index == *from_stage_index)
                .map(|s| &s.advancement)
                .unwrap_or(&prev_advancement);
            let eff_adv = match source_adv {
                AdvancementRule::TopNPerGroup { .. } => source_adv.clone(),
                AdvancementRule::TopN { count: src_c, tiebreakers: src_tb } => AdvancementRule::TopN {
                    count: if *src_c > 0 { *src_c } else { *count },
                    tiebreakers: if src_tb.is_empty() { tiebreakers.clone() } else { src_tb.clone() },
                },
                AdvancementRule::WinningTeam => AdvancementRule::WinningTeam,
                _ => AdvancementRule::TopN {
                    count: *count,
                    tiebreakers: tiebreakers.clone(),
                },
            };
            let mut ids = select_advancing_teams(&tx, tournament_id, &eff_adv, *count, tiebreakers, stage.team_size)?;
            if *draw_order == DrawOrder::Shuffle {
                shuffle(&mut ids, meta.seed.wrapping_add((stage_index as u64).wrapping_mul(7919)));
            }
            ids
        }
        TeamFormationRule::WinnersPlusFill { from_stage_index, target_team_size, fill_from } => {
            let source_adv = pipeline
                .stages
                .iter()
                .find(|s| s.stage_index == *from_stage_index)
                .map(|s| &s.advancement)
                .unwrap_or(&prev_advancement);
            let mut base = select_advancing_teams(&tx, tournament_id, source_adv, 2, &def_tb, stage.team_size)?;
            let pool_players: Vec<i64> = match fill_from {
                FillPool::FreshRegistrations => {
                    let mut s = tx.prepare(
                        "SELECT id FROM players WHERE tournament_id = ?1 AND withdrawn = 0 AND id NOT IN (SELECT player_id FROM team_members)",
                    )?;
                    s.query_map(params![tournament_id], |r| r.get(0))?
                        .collect::<Result<Vec<_>, _>>()?
                }
                _ => {
                    let base_set: HashSet<i64> = base.iter().copied().collect();
                    load_active_teams(&tx, tournament_id)?
                        .into_iter()
                        .filter(|t| !base_set.contains(&t.id))
                        .map(|t| t.player_a_id)
                        .collect()
                }
            };
            if *target_team_size > 1 && !pool_players.is_empty() {
                let mut idx = 0usize;
                for tid in &mut base {
                    let mut members = load_team_member_ids(&tx, *tid)?;
                    while members.len() < *target_team_size as usize && idx < pool_players.len() {
                        members.push(pool_players[idx]);
                        idx += 1;
                    }
                    *tid = insert_team_with_members(&tx, tournament_id, None, &members, None)?;
                }
            }
            base
        }
        TeamFormationRule::ConsolationFromLosers { from_stage_index, count } => {
            let source_adv = pipeline
                .stages
                .iter()
                .find(|s| s.stage_index == *from_stage_index)
                .map(|s| &s.advancement)
                .unwrap_or(&prev_advancement);
            let winners: HashSet<i64> =
                select_advancing_teams(&tx, tournament_id, source_adv, 2, &def_tb, stage.team_size)?
                    .into_iter()
                    .collect();
            let losers: Vec<i64> = load_active_teams(&tx, tournament_id)?
                .into_iter()
                .map(|t| t.id)
                .filter(|id| !winners.contains(id))
                .collect();
            match count {
                Some(c) => losers.into_iter().take(*c as usize).collect(),
                None => losers,
            }
        }
        TeamFormationRule::Manual => {
            let mut s = tx.prepare(
                "SELECT DISTINCT team_id FROM stage_participants WHERE stage_id = ?1 AND team_id IS NOT NULL",
            )?;
            s.query_map(params![stage.id], |r| r.get(0))?
                .collect::<Result<Vec<_>, _>>()?
        }
    };

    if selected_teams.len() < 2 {
        return Err(DbError::Validation(
            "Precisas de pelo menos 2 equipas para avançar esta fase.".into(),
        ));
    }

    let ts = now()?;
    for &tid in &selected_teams {
        for pid in load_team_member_ids(&tx, tid)? {
            tx.execute(
                "INSERT INTO stage_participants (stage_id, player_id, team_id, advanced_at) VALUES (?1, ?2, ?3, ?4)",
                params![stage.id, pid, tid, ts],
            )?;
        }
    }

    match stage.format {
        TournamentMode::Knockout => {
            let bracket = generate_bracket(&selected_teams);
            let bsize = selected_teams.len().next_power_of_two();
            for bm in &bracket {
                let is_bye = bm.winner_id.is_some();
                let sa = if is_bye {
                    Some(if meta.behavior.bye_grants_win && bm.winner_id == bm.team_a_id { 1u32 } else { 0u32 })
                } else {
                    None
                };
                let sb = if is_bye {
                    Some(if meta.behavior.bye_grants_win && bm.winner_id == bm.team_b_id { 1u32 } else { 0u32 })
                } else {
                    None
                };
                tx.execute(
                    "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status, score_a, score_b, result_type, finished_at, stage, stage_id)
                     VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        tournament_id,
                        bm.round,
                        bm.position,
                        bm.team_a_id.unwrap_or(0),
                        bm.team_b_id,
                        if is_bye { "finished" } else { "pending" },
                        sa,
                        sb,
                        if is_bye { Some("bye") } else { None },
                        if is_bye { Some(ts) } else { None },
                        stage.name,
                        stage.id,
                    ],
                )?;
                if is_bye && meta.behavior.bye_grants_win {
                    if let Some(wid) = bm.winner_id {
                        apply_team_stat_delta(&tx, wid, 1, 0, 0, 0, 0)?;
                    }
                }
            }
            let max_r = bracket_rounds(selected_teams.len());
            for r in 2..=max_r {
                for pos in 0..bracket_slots(bsize, r) {
                    tx.execute(
                        "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status, stage, stage_id)
                         VALUES (?1, ?2, ?3, 0, 0, NULL, 'draft', ?4, ?5)",
                        params![tournament_id, r, pos as u32, stage.name, stage.id],
                    )?;
                }
            }
            let byes: Vec<(i64, i64)> = {
                let mut s = tx.prepare(
                    "SELECT id, COALESCE(NULLIF(team_a_id, 0), team_b_id)
                     FROM matches WHERE tournament_id = ?1 AND stage_id = ?2 AND round = 1 AND result_type = 'bye'",
                )?;
                s.query_map(params![tournament_id, stage.id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<Vec<_>, _>>()?
            };
            for (mid, wid) in byes {
                propagate_bracket_winner(&tx, tournament_id, mid, wid)?;
            }
            promote_ready_bracket_round(&tx, tournament_id, 2, Some(stage.id), meta.behavior.bye_grants_win)?;
        }
        TournamentMode::League => {
            let sched = generate_round_robin(&selected_teams, 1);
            for (r, ta, tb_opt) in sched {
                if let Some(tb) = tb_opt {
                    tx.execute(
                        "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage, stage_id)
                         VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6, ?7)",
                        params![
                            tournament_id,
                            r,
                            ta,
                            tb,
                            if r == 1 { "pending" } else { "draft" },
                            stage.name,
                            stage.id
                        ],
                    )?;
                } else if r == 1 {
                    insert_bye_match(&tx, tournament_id, r, ta, meta.behavior.bye_grants_win, &stage.name, Some(stage.id))?;
                } else {
                    tx.execute(
                        "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, result_type, status, stage, stage_id)
                         VALUES (?1, ?2, 0, ?3, NULL, 'bye', 'draft', ?4, ?5)",
                        params![tournament_id, r, ta, stage.name, stage.id],
                    )?;
                }
            }
        }
        TournamentMode::Rotating => {
            let mut pids = HashSet::new();
            for &tid in &selected_teams {
                for pid in load_team_member_ids(&tx, tid)? {
                    pids.insert(pid);
                }
            }
            let stage_players: Vec<Player> = load_players(&tx, tournament_id)?
                .into_iter()
                .filter(|p| pids.contains(&p.id))
                .collect();
            schedule_rotating_round(&tx, &meta, &stage_players, 1, &stage.name, Some(stage.id), Some(stage.team_size))?;
        }
        _ => {
            let dummy_teams: Vec<Team> = selected_teams
                .iter()
                .map(|&tid| Team {
                    id: tid,
                    tournament_id,
                    name: None,
                    player_a_id: 0,
                    player_b_id: None,
                    round_formed: None,
                    wins: 0,
                    losses: 0,
                    draws: 0,
                    points_for: 0,
                    points_against: 0,
                    penalty_points: 0,
                })
                .collect();
            let (pairs, bye) = pair_by_level_opts(&dummy_teams, &HashMap::new(), 1, None);
            for (ta, tb) in pairs {
                tx.execute(
                    "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage, stage_id)
                     VALUES (?1, 1, 0, ?2, ?3, 'pending', ?4, ?5)",
                    params![tournament_id, ta, tb, stage.name, stage.id],
                )?;
            }
            if let Some(bye_tid) = bye {
                insert_bye_match(
                    &tx,
                    tournament_id,
                    1,
                    bye_tid,
                    meta.behavior.bye_grants_win,
                    &stage.name,
                    Some(stage.id),
                )?;
            }
        }
    }

    tx.execute(
        "UPDATE tournament_stages SET status = 'finished' WHERE tournament_id = ?1 AND stage_index < ?2 AND status != 'finished'",
        params![tournament_id, stage_index as i64],
    )?;
    tx.execute(
        "UPDATE tournament_stages SET status = 'running' WHERE id = ?1",
        params![stage.id],
    )?;
    if meta.status == "finished" || meta.status == "registration" {
        tx.execute(
            "UPDATE tournaments SET status = 'running', finished_at = NULL WHERE id = ?1",
            params![tournament_id],
        )?;
    }
    audit(
        &tx,
        "admin",
        "advance_stage",
        "tournament_stage",
        Some(stage.id),
        Some(&format!("teams={}", selected_teams.len())),
    );
    tx.commit()?;

    Ok(selected_teams)
}

pub fn check_team_readiness_impl(
    conn: &Connection,
    team_id: i64,
    stage_id: i64,
) -> Result<ReadinessReport, DbError> {
    let pol_str: String = conn
        .query_row(
            "SELECT scheduling_policy_json FROM tournament_stages WHERE id = ?1",
            params![stage_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(DbError::NotFound)?;
    let policy: SchedulingPolicy = serde_json::from_str(&pol_str).unwrap_or_default();
    evaluate_readiness(conn, team_id, stage_id, &policy, now()?)
}

// ═══════════════════════════════════════════════════════════════════════════
// MATCHES, RESULTS & REVERTS
// ═══════════════════════════════════════════════════════════════════════════

pub fn list_matches_impl(conn: &Connection, tournament_id: i64) -> Result<Vec<MatchView>, DbError> {
    struct RawMatch {
        id: i64,
        tournament_id: i64,
        round: u32,
        table_no: u32,
        table_id: Option<i64>,
        table_name: Option<String>,
        bracket_position: Option<u32>,
        team_a_id: i64,
        team_b_id: Option<i64>,
        score_a: Option<u32>,
        score_b: Option<u32>,
        result_type: Option<String>,
        status: String,
        started_at: Option<i64>,
        finished_at: Option<i64>,
        assigned_at: Option<i64>,
        sets_json: Option<String>,
        stage: String,
        stage_id: Option<i64>,
    }

    let raw_rows: Vec<RawMatch> = {
        let mut s = conn.prepare(
            "SELECT m.id, m.tournament_id, m.round, m.table_no, m.table_id, t.name AS table_name,
                    m.bracket_position, m.team_a_id, m.team_b_id,
                    m.score_a, m.score_b, m.result_type, m.status,
                    m.started_at, m.finished_at, m.assigned_at, m.sets_json,
                    m.stage, m.stage_id
             FROM matches m
             LEFT JOIN tables t ON t.id = m.table_id
             WHERE m.tournament_id = ?1
             ORDER BY m.round ASC, COALESCE(m.bracket_position, m.table_no, m.id) ASC, m.id ASC",
        )?;
        s.query_map(params![tournament_id], |r| {
            Ok(RawMatch {
                id: r.get(0)?,
                tournament_id: r.get(1)?,
                round: r.get(2)?,
                table_no: r.get(3)?,
                table_id: r.get(4)?,
                table_name: r.get(5)?,
                bracket_position: r.get(6)?,
                team_a_id: r.get(7)?,
                team_b_id: r.get(8)?,
                score_a: r.get(9)?,
                score_b: r.get(10)?,
                result_type: r.get(11)?,
                status: r.get(12)?,
                started_at: r.get(13)?,
                finished_at: r.get(14)?,
                assigned_at: r.get(15)?,
                sets_json: r.get(16)?,
                stage: r.get(17)?,
                stage_id: r.get(18)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?
    };

    let mut out = Vec::with_capacity(raw_rows.len());
    for r in raw_rows {
        let sets: Vec<SetScore> = r
            .sets_json
            .as_deref()
            .and_then(|s| serde_json::from_str::<Vec<SetScore>>(s).ok())
            .unwrap_or_default();
        let team_a_name = team_display_name(conn, r.team_a_id)?;
        let team_b_name = match r.team_b_id {
            Some(tb) if tb > 0 => team_display_name(conn, tb)?,
            _ if r.result_type.as_deref() == Some("bye") => "BYE".into(),
            _ => "A definir".into(),
        };
        out.push(MatchView {
            id: r.id,
            tournament_id: r.tournament_id,
            round: r.round,
            table_no: r.table_no,
            table_id: r.table_id,
            table_name: r.table_name,
            bracket_position: r.bracket_position,
            team_a_id: r.team_a_id,
            team_b_id: r.team_b_id,
            team_a_name,
            team_b_name,
            score_a: r.score_a,
            score_b: r.score_b,
            result_type: r.result_type,
            status: r.status,
            started_at: r.started_at,
            finished_at: r.finished_at,
            assigned_at: r.assigned_at,
            sets,
            stage: r.stage,
            stage_id: r.stage_id,
        });
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Outcome {
    A,
    B,
    Draw,
}

struct ComputedResult {
    tournament_id: i64,
    round: u32,
    team_a_id: i64,
    team_b_id: i64,
    stage_id: Option<i64>,
    meta: TournamentMeta,
    is_knockout_match: bool,
    result_type: String,
    score_a: u32,
    score_b: u32,
    sets_json: Option<String>,
    outcome: Outcome,
}

fn validate_and_compute_result(
    conn: &Connection,
    input: &RegisterResultInput,
    is_admin: bool,
) -> Result<ComputedResult, DbError> {
    let row: Option<(i64, u32, i64, Option<i64>, String, String, Option<i64>)> = conn
        .query_row(
            "SELECT tournament_id, round, team_a_id, team_b_id, status, stage, stage_id FROM matches WHERE id = ?1",
            params![input.match_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .optional()?;

    let (tournament_id, round, team_a_id, team_b_opt, status, stage, stage_id) =
        row.ok_or(DbError::NotFound)?;

    if status == "finished" {
        return Err(DbError::Validation(
            "Este jogo já tem resultado registado. Reverte primeiro se quiseres alterar.".into(),
        ));
    }
    if status == "draft" {
        return Err(DbError::Validation("Este jogo ainda não está ativo.".into()));
    }

    let meta = load_tournament_meta(conn, tournament_id)?;
    let mut effective_mode = if stage == "knockout" {
        "knockout".to_string()
    } else {
        meta.mode.clone()
    };
    let mut scoring = meta.scoring.clone();
    if let Some(sid) = stage_id {
        let ov: Option<(String, Option<String>)> = conn
            .query_row(
                "SELECT format, scoring_override_json FROM tournament_stages WHERE id = ?1",
                params![sid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((fmt, json_opt)) = ov {
            if !fmt.is_empty() {
                effective_mode = fmt;
            }
            if let Some(json_str) = json_opt {
                if let Ok(mut parsed) = serde_json::from_str::<Scoring>(&json_str) {
                    parsed.normalize(&effective_mode);
                    scoring = parsed;
                } else {
                    scoring.normalize(&effective_mode);
                }
            } else {
                scoring.normalize(&effective_mode);
            }
        } else {
            scoring.normalize(&effective_mode);
        }
    } else {
        scoring.normalize(&effective_mode);
    }
    let is_knockout_match = effective_mode == "knockout";

    let team_b_id = team_b_opt.unwrap_or(0);
    let size_a = load_team_member_ids(conn, team_a_id)?.len();
    let size_b = if team_b_id > 0 {
        load_team_member_ids(conn, team_b_id)?.len()
    } else {
        0
    };
    let result_type = input.result_type.clone();
    let normalized_sets = input.sets.clone().unwrap_or_default();

    let (score_a, score_b, sets_json, outcome): (u32, u32, Option<String>, Outcome) = match result_type.as_str() {
        "wo_a" | "forfeit_b" => {
            if team_b_id <= 0 {
                return Err(DbError::Validation(
                    "Falta o adversário para registar falta de comparência.".into(),
                ));
            }
            let sa = if scoring.mode == ScoreMode::Free {
                input.score_a.unwrap_or(1).max(1)
            } else {
                scoring.target
            };
            (sa, 0, None, Outcome::A)
        }
        "wo_b" | "forfeit_a" => {
            if team_b_id <= 0 {
                return Err(DbError::Validation(
                    "Falta o adversário para registar falta de comparência.".into(),
                ));
            }
            let sb = if scoring.mode == ScoreMode::Free {
                input.score_b.unwrap_or(1).max(1)
            } else {
                scoring.target
            };
            (0, sb, None, Outcome::B)
        }
        "forfeit" => {
            if team_b_id <= 0 {
                return Err(DbError::Validation(
                    "Falta o adversário para registar falta de comparência.".into(),
                ));
            }
            let explicit_winner = match input.winner.as_deref() {
                Some("a") => Some("a"),
                Some("b") => Some("b"),
                _ => None,
            };
            let inferred_winner = explicit_winner.or_else(|| {
                let a_val = input.score_a.unwrap_or(0);
                let b_val = input.score_b.unwrap_or(0);
                if a_val > b_val {
                    Some("a")
                } else if b_val > a_val {
                    Some("b")
                } else {
                    None
                }
            });
            match inferred_winner {
                Some("a") => {
                    let win_sc = if scoring.mode == ScoreMode::Free {
                        input.score_a.or(input.score_b).unwrap_or(1).max(1)
                    } else {
                        scoring.target
                    };
                    (win_sc, 0, None, Outcome::A)
                }
                Some("b") => {
                    let win_sc = if scoring.mode == ScoreMode::Free {
                        input.score_b.or(input.score_a).unwrap_or(1).max(1)
                    } else {
                        scoring.target
                    };
                    (0, win_sc, None, Outcome::B)
                }
                _ => {
                    return Err(DbError::Validation(
                        "Indica o vencedor da falta de comparência.".into(),
                    ))
                }
            }
        }
        "soft_draw" => {
            if !is_admin {
                return Err(DbError::Unauthorized(
                    "Apenas o administrador pode encerrar com Soft Draw.".into(),
                ));
            }
            if team_b_id <= 0 {
                return Err(DbError::Validation("Jogo sem adversário definido.".into()));
            }
            if is_knockout_match {
                return Err(DbError::Validation(
                    "Soft Draw não é permitido em jogos a eliminar.".into(),
                ));
            }
            if !normalized_sets.is_empty() {
                let mut sets_a = 0u32;
                let mut sets_b = 0u32;
                for (i, s) in normalized_sets.iter().enumerate() {
                    let is_last = i + 1 == normalized_sets.len();
                    if s.a == s.b {
                        if !is_last {
                            return Err(DbError::Validation(format!(
                                "Set {}: um set intermédio não pode terminar empatado.",
                                i + 1
                            )));
                        }
                    } else {
                        if matches!(scoring.mode, ScoreMode::Split | ScoreMode::Race) {
                            scoring.resolve_with_opts(s.a, s.b, 1, 1, &effective_mode, true)?;
                        }
                        if s.a > s.b {
                            sets_a += 1;
                        } else {
                            sets_b += 1;
                        }
                    }
                }
                if sets_a != sets_b {
                    return Err(DbError::Validation(
                        "Para fechar como Soft Draw, o total de sets tem de estar empatado.".into(),
                    ));
                }
                let sj = serde_json::to_string(&normalized_sets)
                    .map_err(|e| DbError::Internal(e.to_string()))?;
                (sets_a, sets_b, Some(sj), Outcome::Draw)
            } else {
                let ra = input.score_a.unwrap_or(0);
                let rb = input.score_b.unwrap_or(ra);
                let (sa, sb) = scoring.resolve_with_opts(ra, rb, size_a, size_b, &effective_mode, true)?;
                if sa != sb {
                    return Err(DbError::Validation(
                        "Para fechar como Soft Draw, as pontuações têm de estar empatadas.".into(),
                    ));
                }
                (sa, sb, None, Outcome::Draw)
            }
        }
        _ => {
            if team_b_id <= 0 {
                return Err(DbError::Validation("Jogo sem adversário definido.".into()));
            }
            if !normalized_sets.is_empty() {
                let mut sets_a = 0u32;
                let mut sets_b = 0u32;
                for (i, s) in normalized_sets.iter().enumerate() {
                    if s.a == s.b {
                        return Err(DbError::Validation(format!(
                            "Set {}: um set não pode terminar empatado.",
                            i + 1
                        )));
                    }
                    if matches!(scoring.mode, ScoreMode::Split | ScoreMode::Race) {
                        scoring.resolve_with_opts(s.a, s.b, 1, 1, &effective_mode, false)?;
                    }
                    if s.a > s.b {
                        sets_a += 1;
                    } else {
                        sets_b += 1;
                    }
                }
                if sets_a == sets_b && !scoring.allow_draws {
                    return Err(DbError::Validation(
                        "O total de sets ganhos não pode ficar empatado.".into(),
                    ));
                }
                let sj = serde_json::to_string(&normalized_sets)
                    .map_err(|e| DbError::Internal(e.to_string()))?;
                let out = if sets_a > sets_b {
                    Outcome::A
                } else if sets_b > sets_a {
                    Outcome::B
                } else {
                    Outcome::Draw
                };
                (sets_a, sets_b, Some(sj), out)
            } else {
                let ra = input
                    .score_a
                    .ok_or_else(|| DbError::Validation("Indica a pontuação da equipa A.".into()))?;
                let rb = input
                    .score_b
                    .ok_or_else(|| DbError::Validation("Indica a pontuação da equipa B.".into()))?;
                let (sa, sb) = scoring.resolve(ra, rb, size_a, size_b, &effective_mode)?;
                let out = if sa > sb {
                    Outcome::A
                } else if sb > sa {
                    Outcome::B
                } else {
                    Outcome::Draw
                };
                (sa, sb, None, out)
            }
        }
    };

    if is_knockout_match && outcome == Outcome::Draw {
        return Err(DbError::Validation(
            "Jogos a eliminar não podem terminar empatados.".into(),
        ));
    }

    Ok(ComputedResult {
        tournament_id,
        round,
        team_a_id,
        team_b_id,
        stage_id,
        meta,
        is_knockout_match,
        result_type,
        score_a,
        score_b,
        sets_json,
        outcome,
    })
}

fn register_result_tx(
    conn: &Connection,
    input: &RegisterResultInput,
    is_admin: bool,
) -> Result<(), DbError> {
    let computed = validate_and_compute_result(conn, input, is_admin)?;
    let ts = now()?;
    conn.execute(
        "UPDATE matches SET score_a = ?1, score_b = ?2, result_type = ?3, status = 'finished', finished_at = ?4, sets_json = ?5 WHERE id = ?6",
        params![computed.score_a, computed.score_b, computed.result_type, ts, computed.sets_json, input.match_id],
    )?;

    conn.execute(
        "UPDATE referee_requests
         SET status = 'cancelled', resolved_by = 'admin', resolution_note = 'Resultado registado pela organização.', resolved_at = ?1
         WHERE match_id = ?2 AND status = 'pending'",
        params![ts, input.match_id],
    )?;

    match computed.outcome {
        Outcome::A => {
            apply_team_stat_delta(conn, computed.team_a_id, 1, 0, 0, computed.score_a as i64, computed.score_b as i64)?;
            apply_team_stat_delta(conn, computed.team_b_id, 0, 1, 0, computed.score_b as i64, computed.score_a as i64)?;
        }
        Outcome::B => {
            apply_team_stat_delta(conn, computed.team_a_id, 0, 1, 0, computed.score_a as i64, computed.score_b as i64)?;
            apply_team_stat_delta(conn, computed.team_b_id, 1, 0, 0, computed.score_b as i64, computed.score_a as i64)?;
        }
        Outcome::Draw => {
            apply_team_stat_delta(conn, computed.team_a_id, 0, 0, 1, computed.score_a as i64, computed.score_b as i64)?;
            apply_team_stat_delta(conn, computed.team_b_id, 0, 0, 1, computed.score_b as i64, computed.score_a as i64)?;
        }
    }

    if computed.is_knockout_match {
        let winner_tid = if computed.outcome == Outcome::A { computed.team_a_id } else { computed.team_b_id };
        propagate_bracket_winner(conn, computed.tournament_id, input.match_id, winner_tid)?;
        promote_ready_bracket_round(conn, computed.tournament_id, computed.round + 1, computed.stage_id, computed.meta.behavior.bye_grants_win)?;
    }

    audit(
        conn,
        if is_admin { "admin" } else { "referee" },
        "register_result",
        "match",
        Some(input.match_id),
        Some(&format!("{}-{}", computed.score_a, computed.score_b)),
    );
    check_victory_auto_finish(conn, &computed.meta)?;
    Ok(())
}

pub fn register_result_impl(conn: &mut Connection, input: RegisterResultInput) -> Result<(), DbError> {
    register_result_with_role(conn, input, true)
}

pub fn register_result_with_role(
    conn: &mut Connection,
    input: RegisterResultInput,
    is_admin: bool,
) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    register_result_tx(&tx, &input, is_admin)?;
    tx.commit()?;
    Ok(())
}

fn unwind_downstream_bracket_slot(
    conn: &Connection,
    tournament_id: i64,
    stage_id: Option<i64>,
    round: u32,
    pos: u32,
    bye_grants_win: bool,
) -> Result<(), DbError> {
    let next_pos = pos / 2;
    let next_m: Option<(i64, String, Option<String>, i64, Option<i64>, Option<u32>, Option<u32>)> =
        conn.query_row(
            "SELECT id, status, result_type, team_a_id, team_b_id, score_a, score_b
             FROM matches WHERE tournament_id = ?1 AND stage_id IS ?2 AND round = ?3 AND COALESCE(bracket_position, table_no) = ?4",
            params![tournament_id, stage_id, round + 1, next_pos],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .optional()?;

    let Some((next_id, next_status, next_rt, next_ta, next_tb, next_sa, next_sb)) = next_m else {
        return Ok(());
    };

    if next_status == "finished" {
        if next_rt.as_deref() != Some("bye") {
            return Err(DbError::Validation(
                "Reverte primeiro o jogo da eliminatória seguinte.".into(),
            ));
        }
        let winner_tid = if next_ta > 0 { next_ta } else { next_tb.unwrap_or(0) };
        if bye_grants_win && winner_tid > 0 && (next_sa.unwrap_or(0) > 0 || next_sb.unwrap_or(0) > 0) {
            apply_team_stat_delta(conn, winner_tid, -1, 0, 0, 0, 0)?;
        }
        unwind_downstream_bracket_slot(conn, tournament_id, stage_id, round + 1, next_pos, bye_grants_win)?;
        conn.execute(
            "UPDATE matches SET score_a = NULL, score_b = NULL, result_type = NULL, finished_at = NULL, status = 'draft' WHERE id = ?1",
            params![next_id],
        )?;
    }

    if pos % 2 == 0 {
        conn.execute(
            "UPDATE matches SET team_a_id = 0, status = 'draft' WHERE id = ?1",
            params![next_id],
        )?;
    } else {
        conn.execute(
            "UPDATE matches SET team_b_id = NULL, status = 'draft' WHERE id = ?1",
            params![next_id],
        )?;
    }
    Ok(())
}

pub fn revert_result_impl(conn: &mut Connection, match_id: i64) -> Result<(), DbError> {
    let row: Option<(i64, u32, Option<u32>, i64, Option<i64>, Option<u32>, Option<u32>, Option<String>, String, String, Option<i64>)> =
        conn.query_row(
            "SELECT tournament_id, round, COALESCE(bracket_position, table_no),
                    team_a_id, team_b_id, score_a, score_b, result_type, status, stage, stage_id
             FROM matches WHERE id = ?1",
            params![match_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                ))
            },
        )
        .optional()?;

    let (tournament_id, round, bpos, team_a_id, team_b_opt, sa_opt, sb_opt, rt_opt, status, stage, stage_id) =
        row.ok_or(DbError::NotFound)?;

    if status != "finished" {
        return Err(DbError::Validation("Este jogo ainda não está terminado.".into()));
    }
    if rt_opt.as_deref() == Some("bye") {
        return Err(DbError::Validation("Não é possível reverter um bye automático.".into()));
    }

    let meta = load_tournament_meta(conn, tournament_id)?;
    let mut effective_mode = if stage == "knockout" {
        "knockout".to_string()
    } else {
        meta.mode.clone()
    };
    if let Some(sid) = stage_id {
        if let Some(fmt) = conn
            .query_row("SELECT format FROM tournament_stages WHERE id = ?1", params![sid], |r| r.get::<_, String>(0))
            .optional()?
        {
            if !fmt.is_empty() {
                effective_mode = fmt;
            }
        }
    }
    let is_knockout_match = effective_mode == "knockout";

    let max_round: u32 = if is_knockout_match {
        conn.query_row(
            "SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1 AND stage_id IS ?2 AND status != 'draft'",
            params![tournament_id, stage_id],
            |r| r.get(0),
        )?
    } else {
        conn.query_row(
            "SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1 AND stage_id IS ?2",
            params![tournament_id, stage_id],
            |r| r.get(0),
        )?
    };
    if round < max_round && !meta.behavior.revert_any_round && effective_mode != "league" {
        return Err(DbError::Validation(
            "Só podes reverter jogos da ronda atual (ativa 'Reverter qualquer ronda' nas regras para alterar anteriores).".into(),
        ));
    }

    let sa = sa_opt.unwrap_or(0) as i64;
    let sb = sb_opt.unwrap_or(0) as i64;
    let team_b_id = team_b_opt.unwrap_or(0);
    let rt = rt_opt.as_deref().unwrap_or("");

    let tx = conn.transaction()?;
    if is_knockout_match {
        if let Some(pos) = bpos {
            unwind_downstream_bracket_slot(
                &tx,
                tournament_id,
                stage_id,
                round,
                pos,
                meta.behavior.bye_grants_win,
            )?;
        }
    }

    match rt {
        "wo_a" | "forfeit_b" => {
            apply_team_stat_delta(&tx, team_a_id, -1, 0, 0, -sa, -sb)?;
            apply_team_stat_delta(&tx, team_b_id, 0, -1, 0, -sb, -sa)?;
        }
        "wo_b" | "forfeit_a" => {
            apply_team_stat_delta(&tx, team_a_id, 0, -1, 0, -sa, -sb)?;
            apply_team_stat_delta(&tx, team_b_id, -1, 0, 0, -sb, -sa)?;
        }
        "soft_draw" => {
            apply_team_stat_delta(&tx, team_a_id, 0, 0, -1, -sa, -sb)?;
            apply_team_stat_delta(&tx, team_b_id, 0, 0, -1, -sb, -sa)?;
        }
        _ if sa > sb => {
            apply_team_stat_delta(&tx, team_a_id, -1, 0, 0, -sa, -sb)?;
            apply_team_stat_delta(&tx, team_b_id, 0, -1, 0, -sb, -sa)?;
        }
        _ if sb > sa => {
            apply_team_stat_delta(&tx, team_a_id, 0, -1, 0, -sa, -sb)?;
            apply_team_stat_delta(&tx, team_b_id, -1, 0, 0, -sb, -sa)?;
        }
        _ if rt != "withdrawal" => {
            apply_team_stat_delta(&tx, team_a_id, 0, 0, -1, -sa, -sb)?;
            apply_team_stat_delta(&tx, team_b_id, 0, 0, -1, -sb, -sa)?;
        }
        _ => {}
    }

    tx.execute(
        "UPDATE matches SET score_a = NULL, score_b = NULL, result_type = NULL, status = 'pending', finished_at = NULL, sets_json = NULL WHERE id = ?1",
        params![match_id],
    )?;

    if meta.status == "finished" {
        tx.execute(
            "UPDATE tournaments SET status = 'running', finished_at = NULL WHERE id = ?1",
            params![tournament_id],
        )?;
    }

    audit(&tx, "admin", "revert_result", "match", Some(match_id), None);
    tx.commit()?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
// TABLES, AUTO-ASSIGN, REFEREE PINS, STANDINGS & TV DASHBOARD
// ═══════════════════════════════════════════════════════════════════════════

pub fn create_table_impl(conn: &mut Connection, input: CreateTableInput) -> Result<TableView, DbError> {
    let trimmed = input.name.trim().to_string();
    if trimmed.is_empty() {
        return Err(DbError::Validation("O nome da mesa não pode estar vazio.".into()));
    }
    let tags = input.tags.unwrap_or_default();
    let order = match input.display_order {
        Some(o) => o,
        None => conn.query_row(
            "SELECT COALESCE(MAX(display_order), 0) + 1 FROM tables WHERE tournament_id = ?1",
            params![input.tournament_id],
            |r| r.get(0),
        )?,
    };

    let id = {
        let tx = conn.transaction()?;
        let tags_json = serde_json::to_string(&tags).map_err(|e| DbError::Internal(e.to_string()))?;
        tx.execute(
            "INSERT INTO tables (tournament_id, name, tags_json, is_active, display_order) VALUES (?1, ?2, ?3, 1, ?4)",
            params![input.tournament_id, trimmed, tags_json, order],
        )?;
        let tid = tx.last_insert_rowid();
        audit(&tx, "admin", "create_table", "table", Some(tid), Some(&trimmed));
        tx.commit()?;
        tid
    };

    Ok(TableView {
        id,
        tournament_id: input.tournament_id,
        name: trimmed,
        tags,
        is_active: true,
        display_order: order,
    })
}

pub fn list_tables_impl(conn: &Connection, tournament_id: i64) -> Result<Vec<TableView>, DbError> {
    let mut s = conn.prepare(
        "SELECT id, tournament_id, name, tags_json, is_active, display_order
         FROM tables WHERE tournament_id = ?1 ORDER BY display_order ASC, id ASC",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        let tags_str: String = r.get(3)?;
        let active_i: i64 = r.get(4)?;
        Ok(TableView {
            id: r.get(0)?,
            tournament_id: r.get(1)?,
            name: r.get(2)?,
            tags: serde_json::from_str(&tags_str).unwrap_or_default(),
            is_active: active_i != 0,
            display_order: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn update_table_impl(
    conn: &mut Connection,
    table_id: i64,
    input: UpdateTableInput,
) -> Result<TableView, DbError> {
    let row: Option<(i64, String, String, i64, i32)> = conn
        .query_row(
            "SELECT tournament_id, name, tags_json, is_active, display_order FROM tables WHERE id = ?1",
            params![table_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let (tournament_id, cur_name, cur_tags_str, cur_active_i, cur_order) = row.ok_or(DbError::NotFound)?;

    let new_name = input.name.as_deref().map(str::trim).unwrap_or(&cur_name).to_string();
    if new_name.is_empty() {
        return Err(DbError::Validation("O nome da mesa não pode estar vazio.".into()));
    }
    let new_tags = input
        .tags
        .unwrap_or_else(|| serde_json::from_str(&cur_tags_str).unwrap_or_default());
    let new_active = input.is_active.unwrap_or(cur_active_i != 0);
    let new_order = input.display_order.unwrap_or(cur_order);

    let tx = conn.transaction()?;
    let tags_json = serde_json::to_string(&new_tags).map_err(|e| DbError::Internal(e.to_string()))?;
    tx.execute(
        "UPDATE tables SET name = ?1, tags_json = ?2, is_active = ?3, display_order = ?4 WHERE id = ?5",
        params![new_name, tags_json, if new_active { 1 } else { 0 }, new_order, table_id],
    )?;
    audit(&tx, "admin", "update_table", "table", Some(table_id), Some(&new_name));
    tx.commit()?;

    Ok(TableView {
        id: table_id,
        tournament_id,
        name: new_name,
        tags: new_tags,
        is_active: new_active,
        display_order: new_order,
    })
}

pub fn delete_table_impl(conn: &mut Connection, table_id: i64) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE matches SET table_id = NULL, table_no = 0 WHERE table_id = ?1 AND status != 'finished'",
        params![table_id],
    )?;
    let changes = tx.execute("DELETE FROM tables WHERE id = ?1", params![table_id])?;
    if changes == 0 {
        return Err(DbError::NotFound);
    }
    audit(&tx, "admin", "delete_table", "table", Some(table_id), None);
    tx.commit()?;
    Ok(())
}

pub fn assign_table_impl(conn: &mut Connection, match_id: i64, table_ref: i64) -> Result<(), DbError> {
    let tid: i64 = conn
        .query_row("SELECT tournament_id FROM matches WHERE id = ?1", params![match_id], |r| r.get(0))
        .optional()?
        .ok_or(DbError::NotFound)?;

    let tbl: Option<(i64, i32)> = conn
        .query_row(
            "SELECT id, display_order FROM tables
             WHERE tournament_id = ?1 AND (display_order = ?2 OR id = ?2)
             ORDER BY CASE WHEN display_order = ?2 THEN 0 ELSE 1 END, id ASC
             LIMIT 1",
            params![tid, table_ref],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;

    let (table_id, table_no) = match tbl {
        Some((id, ord)) => (Some(id), ord.max(1)),
        None => (None, table_ref.max(0) as i32),
    };
    let ts = now()?;

    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE matches SET table_id = ?1, table_no = ?2, assigned_at = ?3 WHERE id = ?4",
        params![table_id, table_no, ts, match_id],
    )?;
    audit(&tx, "admin", "assign_table", "match", Some(match_id), Some(&format!("table={}", table_ref)));
    tx.commit()?;
    Ok(())
}

pub fn unassign_table_impl(conn: &mut Connection, match_id: i64) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    let changes = tx.execute(
        "UPDATE matches SET table_id = NULL, table_no = 0, assigned_at = NULL WHERE id = ?1",
        params![match_id],
    )?;
    if changes == 0 {
        return Err(DbError::NotFound);
    }
    audit(&tx, "admin", "unassign_table", "match", Some(match_id), None);
    tx.commit()?;
    Ok(())
}

fn start_match_tx(conn: &Connection, match_id: i64) -> Result<(), DbError> {
    let ts = now()?;
    let changes = conn.execute(
        "UPDATE matches SET status = 'playing', started_at = COALESCE(started_at, ?1) WHERE id = ?2 AND status = 'pending'",
        params![ts, match_id],
    )?;
    if changes == 0 {
        return Err(DbError::Validation("Este jogo não está pronto para arrancar.".into()));
    }
    conn.execute(
        "UPDATE referee_requests
         SET status = 'approved', resolved_by = 'admin', resolution_note = 'Partida iniciada pela organização.', resolved_at = ?1
         WHERE match_id = ?2 AND request_type = 'start' AND status = 'pending'",
        params![ts, match_id],
    )?;
    audit(conn, "admin", "start_match", "match", Some(match_id), None);
    Ok(())
}

pub fn start_match_impl(conn: &mut Connection, match_id: i64) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    start_match_tx(&tx, match_id)?;
    tx.commit()?;
    Ok(())
}

fn compute_auto_assign_plan(
    conn: &Connection,
    tournament_id: i64,
    dry_run: bool,
) -> Result<AutoAssignReport, DbError> {
    let meta = load_tournament_meta(conn, tournament_id)?;
    let all_tables = list_tables_impl(conn, tournament_id)?;

    let busy_set: HashSet<i64> = {
        let mut s = conn.prepare(
            "SELECT DISTINCT table_id FROM matches WHERE tournament_id = ?1 AND status IN ('playing', 'pending') AND table_id IS NOT NULL",
        )?;
        s.query_map(params![tournament_id], |r| r.get(0))?
            .collect::<Result<HashSet<_>, _>>()?
    };

    let mut free_tables: Vec<TableView> = all_tables
        .iter()
        .filter(|t| t.is_active && !busy_set.contains(&t.id))
        .cloned()
        .collect();

    let max_round: u32 = conn.query_row(
        "SELECT COALESCE(MAX(round), 1) FROM matches WHERE tournament_id = ?1",
        params![tournament_id],
        |r| r.get(0),
    )?;

    let candidates: Vec<(i64, u32, i64, i64, Option<i64>)> = {
        let mut s = conn.prepare(
            "SELECT m.id, m.round, m.team_a_id, m.team_b_id, m.stage_id
             FROM matches m
             LEFT JOIN tournament_stages st ON st.id = m.stage_id
             WHERE m.tournament_id = ?1 AND m.status = 'pending' AND m.table_id IS NULL AND m.table_no = 0
               AND m.team_a_id > 0 AND m.team_b_id IS NOT NULL AND m.team_b_id > 0
             ORDER BY COALESCE(st.match_priority, 100) ASC, m.round ASC, m.id ASC",
        )?;
        s.query_map(params![tournament_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<Vec<_>, _>>()?
    };

    let now_ts = now()?;
    let mut assigned = Vec::new();
    let mut skipped = Vec::new();

    for (mid, round, ta, tb, stage_id_opt) in candidates {
        let team_a_name = team_display_name(conn, ta)?;
        let team_b_name = team_display_name(conn, tb)?;

        if free_tables.is_empty() {
            skipped.push(AutoAssignSkipped {
                match_id: mid,
                team_a_name,
                team_b_name,
                reason: if all_tables.is_empty() {
                    "Sem mesas criadas".into()
                } else {
                    "Todas as mesas ativas estão ocupadas".into()
                },
            });
            continue;
        }

        let mut excluded_tables = HashSet::new();
        if let Some(sid) = stage_id_opt {
            let pol_opt: Option<String> = conn
                .query_row(
                    "SELECT scheduling_policy_json FROM tournament_stages WHERE id = ?1",
                    params![sid],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(pol_str) = pol_opt {
                if let Ok(pol) = serde_json::from_str::<SchedulingPolicy>(&pol_str) {
                    let rep_a = evaluate_readiness(conn, ta, sid, &pol, now_ts)?;
                    if !rep_a.ready {
                        skipped.push(AutoAssignSkipped {
                            match_id: mid,
                            team_a_name,
                            team_b_name,
                            reason: rep_a.waiting_for.unwrap_or_else(|| "Equipa A não pronta".into()),
                        });
                        continue;
                    }
                    let rep_b = evaluate_readiness(conn, tb, sid, &pol, now_ts)?;
                    if !rep_b.ready {
                        skipped.push(AutoAssignSkipped {
                            match_id: mid,
                            team_a_name,
                            team_b_name,
                            reason: rep_b.waiting_for.unwrap_or_else(|| "Equipa B não pronta".into()),
                        });
                        continue;
                    }
                    for cond in &pol.conditions {
                        if let crate::engine::ReadinessCondition::ExcludeTables { table_ids } = cond {
                            for &tid in table_ids {
                                excluded_tables.insert(tid);
                            }
                        }
                    }
                }
            }
        }

        if let Some(idx) = free_tables.iter().position(|t| {
            !excluded_tables.contains(&t.id)
                && table_matches_requirements(&t.tags, round, max_round, meta.team_size)
        }) {
            let tbl = free_tables.remove(idx);
            if !dry_run {
                conn.execute(
                    "UPDATE matches SET table_id = ?1, table_no = ?2, assigned_at = ?3 WHERE id = ?4",
                    params![tbl.id, tbl.display_order.max(1), now_ts, mid],
                )?;
            }
            assigned.push(AutoAssignItem {
                match_id: mid,
                table_id: tbl.id,
                table_name: tbl.name,
                table_order: tbl.display_order,
                team_a_name,
                team_b_name,
                round,
            });
        } else {
            skipped.push(AutoAssignSkipped {
                match_id: mid,
                team_a_name,
                team_b_name,
                reason: "Nenhuma mesa livre compatível".into(),
            });
        }
    }

    if !dry_run && !assigned.is_empty() {
        audit(
            conn,
            "admin",
            "auto_assign",
            "tournament",
            Some(tournament_id),
            Some(&format!("assigned={}", assigned.len())),
        );
    }
    Ok(AutoAssignReport { assigned, skipped })
}

pub fn preview_auto_assign_impl(conn: &Connection, tournament_id: i64) -> Result<AutoAssignReport, DbError> {
    compute_auto_assign_plan(conn, tournament_id, true)
}

pub fn auto_assign_next_impl(conn: &mut Connection, tournament_id: i64) -> Result<AutoAssignReport, DbError> {
    let tx = conn.transaction()?;
    let report = compute_auto_assign_plan(&tx, tournament_id, false)?;
    tx.commit()?;
    Ok(report)
}

pub fn generate_referee_pin_impl(
    conn: &mut Connection,
    table_id: i64,
    duration_secs: u64,
) -> Result<String, DbError> {
    use argon2::password_hash::rand_core::{OsRng, RngCore};

    let tournament_id: i64 = conn
        .query_row("SELECT tournament_id FROM tables WHERE id = ?1", params![table_id], |r| r.get(0))
        .optional()?
        .ok_or(DbError::NotFound)?;

    let ts = now()?;
    let dur = duration_secs.clamp(60, 86_400) as i64;
    let expires_at = ts + dur;

    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM table_referee_pins WHERE expires_at < ?1 OR table_id = ?2",
        params![ts, table_id],
    )?;
    // Novo PIN = nova entrega da mesa: reinicia o bloqueio de árbitro único.
    tx.execute("DELETE FROM referee_claims WHERE table_id = ?1", params![table_id])?;

    let mut pin = String::new();
    for _ in 0..20 {
        let n = 100_000 + (OsRng.next_u32() % 900_000);
        let cand = n.to_string();
        let ex: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM table_referee_pins WHERE pin = ?1)",
            params![cand],
            |r| r.get(0),
        )?;
        if !ex {
            pin = cand;
            break;
        }
    }
    if pin.is_empty() {
        return Err(DbError::Internal("Não foi possível gerar PIN único.".into()));
    }

    tx.execute(
        "INSERT INTO table_referee_pins (pin, table_id, tournament_id, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![pin, table_id, tournament_id, ts, expires_at],
    )?;
    audit(&tx, "admin", "generate_pin", "table", Some(table_id), None);
    tx.commit()?;
    Ok(pin)
}

fn verify_referee_pin(conn: &Connection, pin: &str) -> Result<(i64, i64, i64), DbError> {
    let ts = now()?;
    let row: Option<(i64, i64, i64)> = conn
        .query_row(
            "SELECT table_id, tournament_id, expires_at FROM table_referee_pins WHERE pin = ?1",
            params![pin.trim()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((table_id, tournament_id, expires_at)) = row else {
        return Err(DbError::InvalidPin);
    };
    if expires_at < ts {
        return Err(DbError::InvalidPin);
    }
    Ok((table_id, tournament_id, expires_at))
}

fn active_match_for_table(
    conn: &Connection,
    tournament_id: i64,
    table_id: i64,
) -> Result<Option<(i64, u32, String)>, DbError> {
    let row: Option<(i64, u32, String)> = conn
        .query_row(
            "SELECT id, round, status FROM matches
             WHERE tournament_id = ?1 AND table_id = ?2 AND status IN ('playing', 'pending')
             ORDER BY CASE status WHEN 'playing' THEN 0 ELSE 1 END, round ASC, id ASC LIMIT 1",
            params![tournament_id, table_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    Ok(row)
}

pub fn get_active_table_pin_impl(
    conn: &Connection,
    table_id: i64,
) -> Result<Option<TablePinView>, DbError> {
    let ts = now()?;
    let row: Option<(String, i64)> = conn
        .query_row(
            "SELECT pin, expires_at FROM table_referee_pins
             WHERE table_id = ?1 AND expires_at >= ?2
             ORDER BY expires_at DESC LIMIT 1",
            params![table_id, ts],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row.map(|(pin, expires_at)| TablePinView { pin, expires_at }))
}

/// Reclama (ou renova) o lugar de árbitro único da mesa para a partida ativa.
/// O segundo elemento do retorno indica se o estado do bloqueio mudou (para broadcast).
pub fn claim_referee_with_flag(
    conn: &mut Connection,
    pin: &str,
    client_id: &str,
) -> Result<(RefereeClaimView, bool), DbError> {
    let cid = client_id.trim();
    if cid.is_empty() {
        return Err(DbError::Validation("Identificador do dispositivo obrigatório.".into()));
    }
    let (table_id, tournament_id, _) = verify_referee_pin(conn, pin)?;
    let ts = now()?;
    let tx = conn.transaction()?;

    let (match_id, round, _) = active_match_for_table(&tx, tournament_id, table_id)?
        .ok_or_else(|| DbError::Validation("Não há nenhum jogo ativo atribuído a esta mesa.".into()))?;

    let existing: Option<(Option<i64>, String, i64, i64, i64)> = tx
        .query_row(
            "SELECT match_id, referee_client_id, claimed_at, last_seen_at, released
             FROM referee_claims WHERE table_id = ?1",
            params![table_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;

    let mut claimed_at = ts;
    let mut changed = true;
    if let Some((ex_match, ex_client, ex_claimed_at, ex_last_seen, ex_released)) = existing {
        let released = ex_released != 0;
        let fresh = ex_last_seen + REFEREE_CLAIM_TTL_SECS >= ts;
        let same_match = ex_match == Some(match_id);
        let same_client = ex_client == cid;
        let held = !released && fresh && same_match;
        if held && !same_client {
            return Err(DbError::Conflict(REFEREE_TAKEN_MSG.to_string()));
        }
        if released && same_client {
            // O dispositivo foi libertado pela organização e não pode reocupar sozinho.
            return Err(DbError::Conflict(REFEREE_RELEASED_MSG.to_string()));
        }
        if held && same_client {
            claimed_at = ex_claimed_at;
            changed = false;
        }
    }

    tx.execute(
        "INSERT INTO referee_claims
           (table_id, tournament_id, match_id, round, referee_client_id, claimed_at, last_seen_at, released)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)
         ON CONFLICT(table_id) DO UPDATE SET
           tournament_id = excluded.tournament_id,
           match_id = excluded.match_id,
           round = excluded.round,
           referee_client_id = excluded.referee_client_id,
           claimed_at = excluded.claimed_at,
           last_seen_at = excluded.last_seen_at,
           released = 0",
        params![table_id, tournament_id, match_id, round, cid, claimed_at, ts],
    )?;
    if changed {
        audit(&tx, "referee", "claim", "table", Some(table_id), Some(&format!("match={}", match_id)));
    }
    tx.commit()?;

    let table_name: String = conn
        .query_row("SELECT name FROM tables WHERE id = ?1", params![table_id], |r| r.get(0))
        .optional()?
        .unwrap_or_else(|| format!("Mesa {}", table_id));

    Ok((
        RefereeClaimView {
            table_id,
            tournament_id,
            table_name,
            match_id,
            round,
            claimed_at,
            last_seen_at: ts,
        },
        changed,
    ))
}

pub fn release_referee_impl(
    conn: &mut Connection,
    pin: &str,
    client_id: &str,
) -> Result<(), DbError> {
    let cid = client_id.trim();
    if cid.is_empty() {
        return Ok(());
    }
    let (table_id, _, _) = verify_referee_pin(conn, pin)?;
    conn.execute(
        "DELETE FROM referee_claims WHERE table_id = ?1 AND referee_client_id = ?2 AND released = 0",
        params![table_id, cid],
    )?;
    Ok(())
}

pub fn get_table_referee_claim_impl(
    conn: &Connection,
    table_id: i64,
) -> Result<TableRefereeClaimView, DbError> {
    let ts = now()?;
    let row: Option<(Option<u32>, i64, i64, i64)> = conn
        .query_row(
            "SELECT round, claimed_at, last_seen_at, released FROM referee_claims WHERE table_id = ?1",
            params![table_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let mut view = TableRefereeClaimView {
        table_id,
        claimed: false,
        round: None,
        claimed_at: None,
        last_seen_at: None,
    };
    if let Some((round, claimed_at, last_seen_at, released)) = row {
        let fresh = last_seen_at + REFEREE_CLAIM_TTL_SECS >= ts;
        if released == 0 && fresh {
            view.claimed = true;
            view.round = round;
            view.claimed_at = Some(claimed_at);
            view.last_seen_at = Some(last_seen_at);
        }
    }
    Ok(view)
}

pub fn release_table_referee_impl(
    conn: &mut Connection,
    table_id: i64,
) -> Result<TableRefereeClaimView, DbError> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM tables WHERE id = ?1)",
        params![table_id],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(DbError::NotFound);
    }
    let ts = now()?;
    let updated = conn.execute(
        "UPDATE referee_claims SET released = 1, last_seen_at = ?1 WHERE table_id = ?2",
        params![ts, table_id],
    )?;
    if updated > 0 {
        audit(conn, "admin", "release_table_referee", "table", Some(table_id), None);
    }
    get_table_referee_claim_impl(conn, table_id)
}

fn ensure_active_referee(
    conn: &Connection,
    table_id: i64,
    match_id: i64,
    client_id: Option<&str>,
) -> Result<(), DbError> {
    let Some(cid) = client_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let ts = now()?;
    let row: Option<(Option<i64>, String, i64, i64)> = conn
        .query_row(
            "SELECT match_id, referee_client_id, last_seen_at, released
             FROM referee_claims WHERE table_id = ?1",
            params![table_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    if let Some((claim_match, holder, last_seen, released)) = row {
        let fresh = last_seen + REFEREE_CLAIM_TTL_SECS >= ts;
        if released != 0 && holder == cid {
            return Err(DbError::Conflict(REFEREE_RELEASED_MSG.to_string()));
        }
        if released == 0 && fresh && claim_match == Some(match_id) && holder != cid {
            return Err(DbError::Conflict(REFEREE_TAKEN_MSG.to_string()));
        }
    }
    Ok(())
}

struct RawReqRow {
    id: i64,
    tournament_id: i64,
    tournament_name: String,
    match_id: i64,
    round: u32,
    table_id: i64,
    table_name: String,
    team_a_id: i64,
    team_b_id: Option<i64>,
    request_type: String,
    payload_json: Option<String>,
    status: String,
    ignored_by_json: String,
    resolved_by: Option<String>,
    resolution_note: Option<String>,
    created_at: i64,
    resolved_at: Option<i64>,
}

fn load_referee_request_row(conn: &Connection, id: i64) -> Result<Option<RawReqRow>, DbError> {
    conn.query_row(
        "SELECT rr.id, rr.tournament_id, t.name, rr.match_id, m.round,
                rr.table_id, tbl.name, m.team_a_id, m.team_b_id,
                rr.request_type, rr.payload_json, rr.status, rr.ignored_by_json,
                rr.resolved_by, rr.resolution_note, rr.created_at, rr.resolved_at
         FROM referee_requests rr
         JOIN tournaments t ON t.id = rr.tournament_id
         JOIN matches m ON m.id = rr.match_id
         JOIN tables tbl ON tbl.id = rr.table_id
         WHERE rr.id = ?1",
        params![id],
        |r| {
            Ok(RawReqRow {
                id: r.get(0)?,
                tournament_id: r.get(1)?,
                tournament_name: r.get(2)?,
                match_id: r.get(3)?,
                round: r.get(4)?,
                table_id: r.get(5)?,
                table_name: r.get(6)?,
                team_a_id: r.get(7)?,
                team_b_id: r.get(8)?,
                request_type: r.get(9)?,
                payload_json: r.get(10)?,
                status: r.get(11)?,
                ignored_by_json: r.get(12)?,
                resolved_by: r.get(13)?,
                resolution_note: r.get(14)?,
                created_at: r.get(15)?,
                resolved_at: r.get(16)?,
            })
        },
    )
    .optional()
    .map_err(DbError::from)
}

#[derive(Deserialize)]
struct ReqPayloadWire {
    #[serde(default)]
    score_a: Option<u32>,
    #[serde(default)]
    score_b: Option<u32>,
    #[serde(default)]
    sets: Vec<SetScore>,
}

fn hydrate_referee_request(
    conn: &Connection,
    r: RawReqRow,
    active_admin_ids: &[String],
    current_client_id: Option<&str>,
) -> Result<RefereeRequestView, DbError> {
    let payload = r
        .payload_json
        .as_deref()
        .and_then(|s| serde_json::from_str::<ReqPayloadWire>(s).ok());
    let ignored_by: Vec<String> = serde_json::from_str(&r.ignored_by_json).unwrap_or_default();
    let ignored_set: HashSet<&str> = ignored_by.iter().map(|s| s.as_str()).collect();

    let mut effective_active: Vec<String> = active_admin_ids.to_vec();
    if let Some(cid) = current_client_id {
        if !cid.is_empty() && !effective_active.iter().any(|x| x == cid) {
            effective_active.push(cid.to_string());
        }
    }
    let others_remaining = match current_client_id {
        Some(cid) if !cid.is_empty() => effective_active
            .iter()
            .filter(|x| x.as_str() != cid && !ignored_set.contains(x.as_str()))
            .count(),
        _ => effective_active
            .iter()
            .filter(|x| !ignored_set.contains(x.as_str()))
            .count()
            .saturating_sub(1),
    };

    Ok(RefereeRequestView {
        id: r.id,
        tournament_id: r.tournament_id,
        tournament_name: r.tournament_name,
        match_id: r.match_id,
        round: r.round,
        table_id: r.table_id,
        table_name: r.table_name,
        team_a_name: team_display_name(conn, r.team_a_id)?,
        team_b_name: match r.team_b_id {
            Some(tb) if tb > 0 => team_display_name(conn, tb)?,
            _ => "A definir".into(),
        },
        request_type: r.request_type,
        score_a: payload.as_ref().and_then(|p| p.score_a),
        score_b: payload.as_ref().and_then(|p| p.score_b),
        sets: payload.map(|p| p.sets).unwrap_or_default(),
        status: r.status,
        ignored_by,
        can_ignore: others_remaining > 0,
        active_admin_count: effective_active.len(),
        resolved_by: r.resolved_by,
        resolution_note: r.resolution_note,
        created_at: r.created_at,
        resolved_at: r.resolved_at,
    })
}

pub fn get_referee_context_impl(conn: &Connection, pin: &str) -> Result<RefereeContext, DbError> {
    let (table_id, tournament_id, _) = verify_referee_pin(conn, pin)?;

    let meta = load_tournament_meta(conn, tournament_id)?;
    let table_name: String = conn
        .query_row("SELECT name FROM tables WHERE id = ?1", params![table_id], |r| r.get(0))
        .optional()?
        .unwrap_or_else(|| format!("Mesa {}", table_id));

    let m_opt: Option<(i64, u32, i64, Option<i64>, String, String, Option<i64>)> = conn
        .query_row(
            "SELECT id, round, team_a_id, team_b_id, status, stage, stage_id FROM matches
             WHERE tournament_id = ?1 AND table_id = ?2 AND status IN ('playing', 'pending')
             ORDER BY CASE status WHEN 'playing' THEN 0 ELSE 1 END, round ASC, id ASC LIMIT 1",
            params![tournament_id, table_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .optional()?;
    let (match_id, round, team_a_id, team_b_opt, status, stage, stage_id) =
        m_opt.ok_or_else(|| DbError::Validation("Não há nenhum jogo ativo atribuído a esta mesa.".into()))?;
    let team_b_id = team_b_opt.filter(|&id| id > 0).ok_or_else(|| {
        DbError::Validation("Este jogo ainda aguarda definição do adversário.".into())
    })?;

    let mut effective_mode = if stage == "knockout" {
        "knockout".to_string()
    } else {
        meta.mode.clone()
    };
    let mut scoring = meta.scoring.clone();
    scoring.normalize(&effective_mode);
    if let Some(sid) = stage_id {
        let ov: Option<(String, Option<String>)> = conn
            .query_row(
                "SELECT format, scoring_override_json FROM tournament_stages WHERE id = ?1",
                params![sid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((fmt, json_opt)) = ov {
            if !fmt.is_empty() {
                effective_mode = fmt;
            }
            if let Some(json_str) = json_opt {
                if let Ok(mut parsed) = serde_json::from_str::<Scoring>(&json_str) {
                    parsed.normalize(&effective_mode);
                    scoring = parsed;
                }
            } else {
                scoring.normalize(&effective_mode);
            }
        }
    }

    let pend_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM referee_requests WHERE match_id = ?1 AND status = 'pending' ORDER BY id DESC LIMIT 1",
            params![match_id],
            |r| r.get(0),
        )
        .optional()?;
    let last_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM referee_requests WHERE match_id = ?1 ORDER BY id DESC LIMIT 1",
            params![match_id],
            |r| r.get(0),
        )
        .optional()?;

    let pending_request = match pend_id.and_then(|id| load_referee_request_row(conn, id).ok().flatten()) {
        Some(row) => Some(hydrate_referee_request(conn, row, &[], None)?),
        None => None,
    };
    let last_request = match last_id.and_then(|id| load_referee_request_row(conn, id).ok().flatten()) {
        Some(row) => Some(hydrate_referee_request(conn, row, &[], None)?),
        None => None,
    };

    let team_a_name = team_display_name(conn, team_a_id)?;
    let team_b_name = team_display_name(conn, team_b_id)?;
    let size_a = load_team_member_ids(conn, team_a_id)?.len().max(1);
    let size_b = load_team_member_ids(conn, team_b_id)?.len().max(1);

    Ok(RefereeContext {
        tournament_id: meta.id,
        tournament_name: meta.name,
        mode: effective_mode,
        table_id,
        table_name,
        match_id,
        round,
        status,
        team_a_name,
        team_b_name,
        size_a,
        size_b,
        scoring,
        pending_request,
        last_request,
    })
}

pub fn request_referee_start_impl(
    conn: &mut Connection,
    pin: &str,
    client_id: Option<&str>,
) -> Result<RefereeRequestView, DbError> {
    let (table_id, tournament_id, _) = verify_referee_pin(conn, pin)?;
    let m_opt: Option<(i64, Option<i64>, String)> = conn
        .query_row(
            "SELECT id, team_b_id, status FROM matches
             WHERE tournament_id = ?1 AND table_id = ?2 AND status IN ('playing', 'pending')
             ORDER BY CASE status WHEN 'playing' THEN 0 ELSE 1 END, round ASC, id ASC LIMIT 1",
            params![tournament_id, table_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (match_id, team_b_opt, status) =
        m_opt.ok_or_else(|| DbError::Validation("Não há nenhum jogo ativo atribuído a esta mesa.".into()))?;
    ensure_active_referee(conn, table_id, match_id, client_id)?;
    if team_b_opt.unwrap_or(0) <= 0 {
        return Err(DbError::Validation("Este jogo ainda aguarda definição do adversário.".into()));
    }
    if status == "playing" {
        return Err(DbError::Validation("Este jogo já foi iniciado.".into()));
    }

    let req_id = {
        let tx = conn.transaction()?;
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM referee_requests WHERE match_id = ?1 AND request_type = 'start' AND status = 'pending' ORDER BY id DESC LIMIT 1",
                params![match_id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(eid) = existing {
            eid
        } else {
            tx.execute(
                "INSERT INTO referee_requests
                   (tournament_id, match_id, table_id, pin, request_type, payload_json, status, ignored_by_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'start', NULL, 'pending', '[]', ?5)",
                params![tournament_id, match_id, table_id, pin.trim(), now()?],
            )?;
            let id = tx.last_insert_rowid();
            audit(&tx, "referee", "request_start", "match", Some(match_id), Some(&format!("table={}", table_id)));
            tx.commit()?;
            id
        }
    };

    let row = load_referee_request_row(conn, req_id)?.ok_or(DbError::NotFound)?;
    hydrate_referee_request(conn, row, &[], None)
}

pub fn request_referee_result_impl(
    conn: &mut Connection,
    input: RefereeSubmitInput,
) -> Result<RefereeRequestView, DbError> {
    let (table_id, tournament_id, _) = verify_referee_pin(conn, &input.pin)?;
    let m_opt: Option<(i64, String)> = conn
        .query_row(
            "SELECT id, status FROM matches
             WHERE tournament_id = ?1 AND table_id = ?2 AND status IN ('playing', 'pending')
             ORDER BY CASE status WHEN 'playing' THEN 0 ELSE 1 END, round ASC, id ASC LIMIT 1",
            params![tournament_id, table_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (match_id, status) =
        m_opt.ok_or_else(|| DbError::Validation("Não há nenhum jogo ativo atribuído a esta mesa.".into()))?;
    ensure_active_referee(conn, table_id, match_id, input.client_id.as_deref())?;
    if status != "playing" {
        return Err(DbError::Validation(
            "A partida tem de ser iniciada pela organização antes de enviar o resultado.".into(),
        ));
    }

    let normalized_sets = input.sets.unwrap_or_default();
    let reg_input = RegisterResultInput {
        match_id,
        result_type: "manual".into(),
        winner: None,
        score_a: Some(input.score_a),
        score_b: Some(input.score_b),
        sets: if normalized_sets.is_empty() { None } else { Some(normalized_sets.clone()) },
    };
    validate_and_compute_result(conn, &reg_input, false)?;

    let ts = now()?;
    let payload_json = serde_json::json!({
        "score_a": input.score_a,
        "score_b": input.score_b,
        "sets": normalized_sets,
    })
    .to_string();

    let req_id = {
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE referee_requests
             SET status = 'cancelled', resolved_by = 'referee', resolution_note = 'Substituído por novo envio.', resolved_at = ?1
             WHERE match_id = ?2 AND request_type = 'result' AND status = 'pending'",
            params![ts, match_id],
        )?;
        tx.execute(
            "INSERT INTO referee_requests
               (tournament_id, match_id, table_id, pin, request_type, payload_json, status, ignored_by_json, created_at)
             VALUES (?1, ?2, ?3, ?4, 'result', ?5, 'pending', '[]', ?6)",
            params![tournament_id, match_id, table_id, input.pin.trim(), payload_json, ts],
        )?;
        let id = tx.last_insert_rowid();
        audit(&tx, "referee", "request_result", "match", Some(match_id), Some(&format!("{}-{}", input.score_a, input.score_b)));
        tx.commit()?;
        id
    };

    let row = load_referee_request_row(conn, req_id)?.ok_or(DbError::NotFound)?;
    hydrate_referee_request(conn, row, &[], None)
}

pub fn submit_referee_result_impl(
    conn: &mut Connection,
    input: RefereeSubmitInput,
) -> Result<(), DbError> {
    let _ = request_referee_result_impl(conn, input)?;
    Ok(())
}

pub fn get_referee_request_status_impl(
    conn: &Connection,
    pin: &str,
) -> Result<RefereeRequestStatusResponse, DbError> {
    let (table_id, tournament_id, _) = verify_referee_pin(conn, pin)?;
    let table_name: String = conn
        .query_row("SELECT name FROM tables WHERE id = ?1", params![table_id], |r| r.get(0))
        .optional()?
        .unwrap_or_else(|| format!("Mesa {}", table_id));

    let active_match: Option<(i64, String)> = conn
        .query_row(
            "SELECT id, status FROM matches
             WHERE tournament_id = ?1 AND table_id = ?2 AND status IN ('playing', 'pending')
             ORDER BY CASE status WHEN 'playing' THEN 0 ELSE 1 END, round ASC, id ASC LIMIT 1",
            params![tournament_id, table_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;

    let req_id: Option<i64> = match active_match {
        Some((mid, _)) => conn
            .query_row(
                "SELECT id FROM referee_requests WHERE match_id = ?1 AND pin = ?2 ORDER BY id DESC LIMIT 1",
                params![mid, pin.trim()],
                |r| r.get(0),
            )
            .optional()?,
        None => conn
            .query_row(
                "SELECT id FROM referee_requests WHERE pin = ?1 ORDER BY id DESC LIMIT 1",
                params![pin.trim()],
                |r| r.get(0),
            )
            .optional()?,
    };

    let hydrated = match req_id.and_then(|id| load_referee_request_row(conn, id).ok().flatten()) {
        Some(row) => Some((row.match_id, hydrate_referee_request(conn, row, &[], None)?)),
        None => None,
    };

    Ok(RefereeRequestStatusResponse {
        pin_valid: true,
        table_id,
        table_name,
        match_id: active_match.as_ref().map(|m| m.0).or_else(|| hydrated.as_ref().map(|h| h.0)),
        match_status: active_match.map(|m| m.1),
        request: hydrated.map(|h| h.1),
    })
}

pub fn list_referee_requests_impl(
    conn: &Connection,
    active_admin_ids: &[String],
    current_client_id: Option<&str>,
) -> Result<Vec<RefereeRequestView>, DbError> {
    let mut effective_active = active_admin_ids.to_vec();
    if let Some(cid) = current_client_id {
        if !cid.is_empty() && !effective_active.iter().any(|x| x == cid) {
            effective_active.push(cid.to_string());
        }
    }
    let active_set: HashSet<&str> = effective_active.iter().map(|s| s.as_str()).collect();

    let rows: Vec<(i64, String)> = {
        let mut s = conn.prepare(
            "SELECT id, ignored_by_json FROM referee_requests WHERE status = 'pending' ORDER BY created_at ASC, id ASC",
        )?;
        s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<Vec<_>, _>>()?
    };

    let mut out = Vec::new();
    for (id, raw_ignored) in rows {
        let parsed: Vec<String> = serde_json::from_str(&raw_ignored).unwrap_or_default();
        let mut ignored: Vec<String> = parsed.into_iter().filter(|c| active_set.contains(c.as_str())).collect();
        let non_ignoring_count = effective_active
            .iter()
            .filter(|cid| !ignored.iter().any(|x| x == *cid))
            .count();
        if !effective_active.is_empty() && non_ignoring_count == 0 {
            ignored.clear();
        }
        let serialized = serde_json::to_string(&ignored).unwrap_or_else(|_| "[]".into());
        if serialized != raw_ignored {
            conn.execute(
                "UPDATE referee_requests SET ignored_by_json = ?1 WHERE id = ?2",
                params![serialized, id],
            )?;
        }
        if let Some(cid) = current_client_id {
            if ignored.iter().any(|x| x == cid) {
                continue;
            }
        }
        if let Some(full) = load_referee_request_row(conn, id)? {
            out.push(hydrate_referee_request(conn, full, &effective_active, current_client_id)?);
        }
    }
    Ok(out)
}

pub fn respond_referee_request_impl(
    conn: &mut Connection,
    request_id: i64,
    action: &str,
    client_id: &str,
    active_admin_ids: &[String],
    note: Option<&str>,
) -> Result<RefereeRequestView, DbError> {
    let existing = load_referee_request_row(conn, request_id)?
        .ok_or_else(|| DbError::Validation("Pedido não encontrado.".into()))?;
    if existing.status != "pending" {
        return Err(DbError::Validation("Este pedido já foi tratado.".into()));
    }

    let mut effective_active = active_admin_ids.to_vec();
    if !client_id.is_empty() && !effective_active.iter().any(|x| x == client_id) {
        effective_active.push(client_id.to_string());
    }
    let active_set: HashSet<&str> = effective_active.iter().map(|s| s.as_str()).collect();
    let ts = now()?;

    match action {
        "ignore" => {
            if client_id.is_empty() {
                return Err(DbError::Validation("Identificador de sessão inválido.".into()));
            }
            let parsed: Vec<String> = serde_json::from_str(&existing.ignored_by_json).unwrap_or_default();
            let mut ignored: Vec<String> = parsed.into_iter().filter(|c| active_set.contains(c.as_str())).collect();
            let non_ignoring_others = effective_active
                .iter()
                .filter(|cid| cid.as_str() != client_id && !ignored.iter().any(|x| x == *cid))
                .count();
            if non_ignoring_others == 0 {
                return Err(DbError::Validation(
                    "És o último administrador ativo a ver este pedido - tens de Confirmar ou Recusar.".into(),
                ));
            }
            if !ignored.iter().any(|x| x == client_id) {
                ignored.push(client_id.to_string());
            }
            let serialized = serde_json::to_string(&ignored).unwrap_or_else(|_| "[]".into());
            conn.execute(
                "UPDATE referee_requests SET ignored_by_json = ?1 WHERE id = ?2",
                params![serialized, request_id],
            )?;
            audit(conn, "admin", "ignore_referee_request", "referee_request", Some(request_id), Some(client_id));
            let updated = load_referee_request_row(conn, request_id)?.ok_or(DbError::NotFound)?;
            hydrate_referee_request(conn, updated, &effective_active, Some(client_id))
        }
        "deny" => {
            let clean_note = note.map(str::trim).filter(|s| !s.is_empty());
            let changes = conn.execute(
                "UPDATE referee_requests
                 SET status = 'rejected', resolved_by = ?1, resolution_note = ?2, resolved_at = ?3
                 WHERE id = ?4 AND status = 'pending'",
                params![if client_id.is_empty() { "admin" } else { client_id }, clean_note, ts, request_id],
            )?;
            if changes == 0 {
                return Err(DbError::Validation("Este pedido já foi tratado.".into()));
            }
            audit(conn, "admin", "deny_referee_request", "referee_request", Some(request_id), clean_note);
            let updated = load_referee_request_row(conn, request_id)?.ok_or(DbError::NotFound)?;
            hydrate_referee_request(conn, updated, &effective_active, Some(client_id))
        }
        "confirm" => {
            let tx = conn.transaction()?;
            if existing.request_type == "start" {
                let m_status: String = tx
                    .query_row("SELECT status FROM matches WHERE id = ?1", params![existing.match_id], |r| r.get(0))
                    .optional()?
                    .ok_or(DbError::NotFound)?;
                if m_status == "pending" {
                    start_match_tx(&tx, existing.match_id)?;
                } else if m_status != "playing" {
                    return Err(DbError::Validation("Esta partida já não pode ser iniciada.".into()));
                }
            } else {
                let payload = existing
                    .payload_json
                    .as_deref()
                    .and_then(|s| serde_json::from_str::<ReqPayloadWire>(s).ok());
                register_result_tx(
                    &tx,
                    &RegisterResultInput {
                        match_id: existing.match_id,
                        result_type: "manual".into(),
                        winner: None,
                        score_a: payload.as_ref().and_then(|p| p.score_a),
                        score_b: payload.as_ref().and_then(|p| p.score_b),
                        sets: payload.and_then(|p| if p.sets.is_empty() { None } else { Some(p.sets) }),
                    },
                    true,
                )?;
            }

            let clean_note = note.map(str::trim).filter(|s| !s.is_empty());
            tx.execute(
                "UPDATE referee_requests
                 SET status = 'approved', resolved_by = ?1, resolution_note = ?2, resolved_at = ?3
                 WHERE id = ?4",
                params![if client_id.is_empty() { "admin" } else { client_id }, clean_note, ts, request_id],
            )?;
            audit(&tx, "admin", "confirm_referee_request", "referee_request", Some(request_id), Some(&existing.request_type));
            tx.commit()?;
            let updated = load_referee_request_row(conn, request_id)?.ok_or(DbError::NotFound)?;
            hydrate_referee_request(conn, updated, &effective_active, Some(client_id))
        }
        _ => Err(DbError::Validation("Ação desconhecida.".into())),
    }
}

fn load_penalty_sums(conn: &Connection, tournament_id: i64) -> Result<HashMap<(String, i64), i32>, DbError> {
    let mut map = HashMap::new();
    let mut s = conn.prepare(
        "SELECT target_type, target_id, COALESCE(SUM(points), 0) FROM penalties WHERE tournament_id = ?1 GROUP BY target_type, target_id",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i32>(2)?))
    })?;
    for row in rows {
        let (tt, tid, total) = row?;
        map.insert((tt, tid), total);
    }
    Ok(map)
}

pub fn get_standings_impl(conn: &Connection, tournament_id: i64) -> Result<Vec<StandingRow>, DbError> {
    let meta = load_tournament_meta(conn, tournament_id)?;
    let ctx = build_team_tiebreak_ctx(conn, tournament_id)?;
    let penalty_map = load_penalty_sums(conn, tournament_id)?;

    let mut rows: Vec<StandingRow> = if presets::is_individual(&meta.mode) {
        list_players_impl(conn, tournament_id)?
            .into_iter()
            .map(|p| {
                let pen = penalty_map
                    .get(&("player".to_string(), p.id))
                    .copied()
                    .unwrap_or(p.penalty_points);
                let mp = meta.scoring.points(p.wins, p.draws, p.losses);
                StandingRow {
                    rank: 0,
                    id: p.id,
                    name: p.name.clone(),
                    display_name: p.name,
                    played: p.wins + p.draws + p.losses,
                    wins: p.wins,
                    draws: p.draws,
                    losses: p.losses,
                    points_for: p.points_for,
                    points_against: p.points_against,
                    point_diff: p.points_for as i64 - p.points_against as i64,
                    match_points: mp,
                    penalty_points: pen,
                    points: mp as i64 + pen as i64,
                    withdrawn: p.withdrawn,
                }
            })
            .collect()
    } else {
        list_teams_impl(conn, tournament_id)?
            .into_iter()
            .filter(|t| t.round_formed.is_none())
            .map(|t| {
                let pen = penalty_map
                    .get(&("team".to_string(), t.id))
                    .copied()
                    .unwrap_or(t.penalty_points);
                let mp = meta.scoring.points(t.wins, t.draws, t.losses);
                StandingRow {
                    rank: 0,
                    id: t.id,
                    name: t.name.unwrap_or_else(|| t.display_name.clone()),
                    display_name: t.display_name,
                    played: t.wins + t.draws + t.losses,
                    wins: t.wins,
                    draws: t.draws,
                    losses: t.losses,
                    points_for: t.points_for,
                    points_against: t.points_against,
                    point_diff: t.points_for as i64 - t.points_against as i64,
                    match_points: mp,
                    penalty_points: pen,
                    points: mp as i64 + pen as i64,
                    withdrawn: t.withdrawn,
                }
            })
            .collect()
    };

    let (mut active, withdrawn): (Vec<StandingRow>, Vec<StandingRow>) =
        rows.drain(..).partition(|r| !r.withdrawn);

    sort_by_tiebreakers_with_ctx(&mut active, &meta.tiebreakers, &ctx, |r| {
        (r.id, r.wins, r.draws, r.losses, r.points_for, r.points_against, r.penalty_points)
    });

    active.extend(withdrawn);
    for (idx, r) in active.iter_mut().enumerate() {
        r.rank = (idx + 1) as u32;
    }
    Ok(active)
}

pub fn tv_dashboard_impl(conn: &Connection, tournament_id: i64) -> Result<TvDashboard, DbError> {
    let meta = load_tournament_meta(conn, tournament_id)?;
    let now_ts = now()?;
    let max_round: u32 = conn.query_row(
        "SELECT COALESCE(MAX(round), 1) FROM matches WHERE tournament_id = ?1",
        params![tournament_id],
        |r| r.get(0),
    )?;

    let matches = list_matches_impl(conn, tournament_id)?;
    let mut active_matches = Vec::new();
    let mut up_next = Vec::new();

    for m in matches {
        let is_final = m.round == max_round && max_round > 1 && m.bracket_position.unwrap_or(0) == 0;
        let table_name = m.table_name.unwrap_or_else(|| {
            if m.table_no > 0 {
                format!("Mesa {}", m.table_no)
            } else {
                "Por atribuir".into()
            }
        });
        let view = TvMatchView {
            match_id: m.id,
            round: m.round,
            table_name,
            table_id: m.table_id.unwrap_or(0),
            team_a_name: m.team_a_name,
            team_b_name: m.team_b_name,
            score_a: m.score_a,
            score_b: m.score_b,
            status: m.status.clone(),
            started_at: m.started_at,
            elapsed_secs: m.started_at.map(|st| (now_ts - st).max(0)),
            is_final,
        };
        if m.status == "playing" {
            active_matches.push(view);
        } else if m.status == "pending" {
            up_next.push(view);
        }
    }

    let standings: Vec<TvStandingRow> = get_standings_impl(conn, tournament_id)?
        .into_iter()
        .filter(|r| !r.withdrawn)
        .take(16)
        .enumerate()
        .map(|(i, r)| TvStandingRow {
            rank: (i + 1) as u32,
            name: r.display_name,
            points: r.points.max(0) as u32,
            wins: r.wins,
            draws: r.draws,
            losses: r.losses,
            rank_delta: 0,
        })
        .collect();

    let active_tables: Vec<TableView> = list_tables_impl(conn, tournament_id)?
        .into_iter()
        .filter(|t| t.is_active)
        .collect();
    let busy_ids: HashSet<i64> = active_matches
        .iter()
        .filter(|m| m.table_id > 0)
        .map(|m| m.table_id)
        .collect();
    let total_tables = active_tables.len() as u32;
    let free_tables = active_tables.iter().filter(|t| !busy_ids.contains(&t.id)).count() as u32;

    Ok(TvDashboard {
        tournament_id,
        tournament_name: meta.name,
        mode: meta.mode,
        status: meta.status,
        generated_at: now_ts,
        active_matches,
        up_next,
        standings,
        total_tables,
        free_tables,
    })
}

// ═══════════════════════════════════════════════════════════════════════════
// EXPORTS, BACKUPS & AUDIT LOG
// ═══════════════════════════════════════════════════════════════════════════

pub fn export_tournament_csv_impl(conn: &Connection, tournament_id: i64) -> Result<String, DbError> {
    let matches = list_matches_impl(conn, tournament_id)?;
    let mut lines = vec!["ronda,mesa,equipa_a,pontos_a,pontos_b,equipa_b,estado,tipo".to_string()];
    let esc = |s: &str| s.replace('"', "\"\"");
    for m in matches {
        let tbl = m
            .table_name
            .unwrap_or_else(|| if m.table_no > 0 { m.table_no.to_string() } else { String::new() });
        let sa = m.score_a.map(|v| v.to_string()).unwrap_or_default();
        let sb = m.score_b.map(|v| v.to_string()).unwrap_or_default();
        let rt = m.result_type.unwrap_or_default();
        lines.push(format!(
            "{},\"{}\",\"{}\",{},{},\"{}\",{},{}",
            m.round,
            esc(&tbl),
            esc(&m.team_a_name),
            sa,
            sb,
            esc(&m.team_b_name),
            m.status,
            rt
        ));
    }
    Ok(format!("{}\n", lines.join("\n")))
}

pub fn export_tournament_json_impl(conn: &Connection, tournament_id: i64) -> Result<String, DbError> {
    let payload = serde_json::json!({
        "tournament": get_tournament_impl(conn, tournament_id)?,
        "teams": list_teams_impl(conn, tournament_id)?,
        "players": list_players_impl(conn, tournament_id)?,
        "matches": list_matches_impl(conn, tournament_id)?,
    });
    serde_json::to_string_pretty(&payload).map_err(|e| DbError::Internal(e.to_string()))
}

pub fn manual_backup_impl(conn: &Connection, data_dir: &std::path::Path) -> Result<String, DbError> {
    let backup_dir = data_dir.join("backups");
    std::fs::create_dir_all(&backup_dir).map_err(|e| DbError::Internal(e.to_string()))?;
    let dest = backup_dir.join(format!("manual-{}.sqlite3", now()?));
    let dest_str = dest.to_string_lossy().replace('\'', "''");
    conn.execute_batch(&format!("VACUUM INTO '{}';", dest_str))?;
    Ok(dest.to_string_lossy().into_owned())
}

pub fn list_audit_log_impl(conn: &Connection, limit: Option<u32>) -> Result<Vec<AuditEntry>, DbError> {
    let lim = limit.unwrap_or(100).clamp(1, 500) as i64;
    let mut s = conn.prepare(
        "SELECT id, ts, actor, action, entity, entity_id, detail FROM audit_log ORDER BY id DESC LIMIT ?1",
    )?;
    let rows = s.query_map(params![lim], |r| {
        Ok(AuditEntry {
            id: r.get(0)?,
            ts: r.get(1)?,
            actor: r.get(2)?,
            action: r.get(3)?,
            entity: r.get(4)?,
            entity_id: r.get(5)?,
            detail: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

// ═══════════════════════════════════════════════════════════════════════════
// TAURI COMMANDS & REMOTE SERVER CONTROLS
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize)]
pub struct RemoteInfo {
    pub running: bool,
    pub ip: String,
    pub port: Option<u16>,
    pub has_password: bool,
}

fn local_ip_str() -> String {
    local_ip_address::local_ip()
        .map(|i| i.to_string())
        .unwrap_or_else(|_| "127.0.0.1".into())
}

fn broadcast_change(app: &AppHandle, tournament_id: Option<i64>) {
    if let Some(rt) = app.try_state::<Arc<AppRuntime>>() {
        if let Ok(guard) = rt.remote.try_lock() {
            if let Some(srv) = guard.as_ref() {
                srv.state.broadcast_refresh(tournament_id);
            }
        }
    }
}

#[tauri::command]
pub fn list_presets() -> Vec<Preset> {
    presets::all()
}

#[tauri::command]
pub fn create_tournament(
    app: AppHandle,
    db: State<'_, AppDb>,
    input: CreateTournamentInput,
) -> Result<TournamentView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let v = create_tournament_impl(&mut conn, input)?;
    broadcast_change(&app, Some(v.id));
    Ok(v)
}

#[tauri::command]
pub fn get_tournament(db: State<'_, AppDb>, id: i64) -> Result<TournamentView, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    get_tournament_impl(&conn, id)
}

#[tauri::command]
pub fn list_tournaments(db: State<'_, AppDb>) -> Result<Vec<TournamentView>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_tournaments_impl(&conn)
}

#[tauri::command]
pub fn delete_tournament(app: AppHandle, db: State<'_, AppDb>, id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    delete_tournament_impl(&mut conn, id)?;
    broadcast_change(&app, Some(id));
    Ok(())
}

#[tauri::command]
pub fn plan_tournament_update(
    db: State<'_, AppDb>,
    id: i64,
    patch: TournamentPatch,
) -> Result<UpdatePlan, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    plan_tournament_update_impl(&conn, id, &patch)
}

#[tauri::command]
pub fn update_tournament(
    app: AppHandle,
    db: State<'_, AppDb>,
    id: i64,
    patch: TournamentPatch,
    reset: Option<String>,
) -> Result<TournamentView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let v = update_tournament_impl(&mut conn, id, patch, reset)?;
    broadcast_change(&app, Some(id));
    Ok(v)
}

#[tauri::command]
pub fn set_tournament_pipeline(
    app: AppHandle,
    db: State<'_, AppDb>,
    tournament_id: i64,
    stages: Vec<StageConfig>,
    priority_rules: Option<Vec<PriorityCriterion>>,
) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    set_tournament_pipeline_impl(&mut conn, tournament_id, stages, priority_rules.unwrap_or_default())?;
    broadcast_change(&app, Some(tournament_id));
    Ok(())
}

#[tauri::command]
pub fn get_tournament_pipeline(
    db: State<'_, AppDb>,
    tournament_id: i64,
) -> Result<PipelineView, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    get_tournament_pipeline_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn add_player(
    app: AppHandle,
    db: State<'_, AppDb>,
    tournament_id: i64,
    name: String,
) -> Result<PlayerView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let v = add_player_impl(&mut conn, tournament_id, name)?;
    broadcast_change(&app, Some(tournament_id));
    Ok(v)
}

#[tauri::command]
pub fn list_players(db: State<'_, AppDb>, tournament_id: i64) -> Result<Vec<PlayerView>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_players_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn remove_player(app: AppHandle, db: State<'_, AppDb>, player_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    remove_player_impl(&mut conn, player_id)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn withdraw_player(app: AppHandle, db: State<'_, AppDb>, player_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    withdraw_player_impl(&mut conn, player_id)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn set_player_pot(app: AppHandle, db: State<'_, AppDb>, player_id: i64, pot: u32) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    set_player_pot_impl(&mut conn, player_id, pot)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn list_player_preferences(
    db: State<'_, AppDb>,
    tournament_id: i64,
) -> Result<Vec<PlayerPrefView>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_player_preferences_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn set_player_preference(
    app: AppHandle,
    db: State<'_, AppDb>,
    player_id: i64,
    pref_type: String,
    target_id: i64,
) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    set_player_preference_impl(&mut conn, player_id, &pref_type, target_id)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn remove_player_preference(
    app: AppHandle,
    db: State<'_, AppDb>,
    player_id: i64,
    pref_type: String,
    target_id: i64,
) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    remove_player_preference_impl(&mut conn, player_id, &pref_type, target_id)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn add_team(
    app: AppHandle,
    db: State<'_, AppDb>,
    tournament_id: i64,
    player_names: Vec<String>,
    team_name: Option<String>,
) -> Result<TeamView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let v = add_team_impl(&mut conn, tournament_id, player_names, team_name)?;
    broadcast_change(&app, Some(tournament_id));
    Ok(v)
}

#[tauri::command]
pub fn add_team_pair(
    app: AppHandle,
    db: State<'_, AppDb>,
    tournament_id: i64,
    player_a_name: String,
    player_b_name: String,
    team_name: Option<String>,
) -> Result<TeamView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let v = add_team_impl(&mut conn, tournament_id, vec![player_a_name, player_b_name], team_name)?;
    broadcast_change(&app, Some(tournament_id));
    Ok(v)
}

#[tauri::command]
pub fn update_team(
    app: AppHandle,
    db: State<'_, AppDb>,
    team_id: i64,
    name: Option<String>,
    player_names: Option<Vec<String>>,
) -> Result<TeamView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let v = update_team_impl(&mut conn, team_id, name, player_names)?;
    broadcast_change(&app, Some(v.tournament_id));
    Ok(v)
}

#[tauri::command]
pub fn list_teams(db: State<'_, AppDb>, tournament_id: i64) -> Result<Vec<TeamView>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_teams_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn remove_team(app: AppHandle, db: State<'_, AppDb>, team_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    remove_team_impl(&mut conn, team_id)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn withdraw_team(app: AppHandle, db: State<'_, AppDb>, team_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    withdraw_team_impl(&mut conn, team_id)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn substitute_player(
    app: AppHandle,
    db: State<'_, AppDb>,
    team_id: i64,
    old_player_id: i64,
    new_player_name: String,
) -> Result<TeamView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let v = substitute_player_impl(&mut conn, team_id, old_player_id, new_player_name)?;
    broadcast_change(&app, Some(v.tournament_id));
    Ok(v)
}

#[tauri::command]
pub fn start_tournament(app: AppHandle, db: State<'_, AppDb>, id: i64) -> Result<TournamentView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let v = start_tournament_impl(&mut conn, id)?;
    broadcast_change(&app, Some(id));
    Ok(v)
}

#[tauri::command]
pub fn next_round(app: AppHandle, db: State<'_, AppDb>, id: i64) -> Result<TournamentView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let v = next_round_impl(&mut conn, id)?;
    broadcast_change(&app, Some(id));
    Ok(v)
}

#[tauri::command]
pub fn advance_stage(
    app: AppHandle,
    db: State<'_, AppDb>,
    tournament_id: i64,
    stage_index: usize,
) -> Result<Vec<i64>, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let res = advance_stage_impl(&mut conn, tournament_id, stage_index)?;
    broadcast_change(&app, Some(tournament_id));
    Ok(res)
}

#[tauri::command]
pub fn check_team_readiness(
    db: State<'_, AppDb>,
    team_id: i64,
    stage_id: i64,
) -> Result<ReadinessReport, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    check_team_readiness_impl(&conn, team_id, stage_id)
}

#[tauri::command]
pub fn list_matches(db: State<'_, AppDb>, tournament_id: i64) -> Result<Vec<MatchView>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_matches_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn register_result(
    app: AppHandle,
    db: State<'_, AppDb>,
    input: RegisterResultInput,
) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    register_result_impl(&mut conn, input)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn revert_result(app: AppHandle, db: State<'_, AppDb>, match_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    revert_result_impl(&mut conn, match_id)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn assign_table(
    app: AppHandle,
    db: State<'_, AppDb>,
    match_id: i64,
    table_no: i64,
) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    assign_table_impl(&mut conn, match_id, table_no)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn unassign_table(app: AppHandle, db: State<'_, AppDb>, match_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    unassign_table_impl(&mut conn, match_id)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn start_match(app: AppHandle, db: State<'_, AppDb>, match_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    start_match_impl(&mut conn, match_id)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn restart_tournament(
    app: AppHandle,
    db: State<'_, AppDb>,
    id: i64,
    shuffle_seed: Option<bool>,
) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    restart_tournament_impl(&mut conn, id, shuffle_seed.unwrap_or(false))?;
    broadcast_change(&app, Some(id));
    Ok(())
}

#[tauri::command]
pub fn export_tournament_csv(db: State<'_, AppDb>, tournament_id: i64) -> Result<String, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    export_tournament_csv_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn export_tournament_json(db: State<'_, AppDb>, tournament_id: i64) -> Result<String, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    export_tournament_json_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn manual_backup(db: State<'_, AppDb>, dir: State<'_, DataDir>) -> Result<String, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    manual_backup_impl(&conn, &dir.0)
}

#[tauri::command]
pub fn list_audit_log(db: State<'_, AppDb>, limit: Option<u32>) -> Result<Vec<AuditEntry>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_audit_log_impl(&conn, limit)
}

#[tauri::command]
pub async fn start_remote_server(
    rt: State<'_, Arc<AppRuntime>>,
    port: Option<u16>,
) -> Result<RemoteInfo, DbError> {
    let mut guard = rt.remote.lock().await;
    if let Some(srv) = guard.as_ref() {
        return Ok(RemoteInfo {
            running: true,
            ip: local_ip_str(),
            port: Some(srv.port),
            has_password: auth::has_password(&rt.data_dir),
        });
    }
    let srv = server::start(rt.db.conn.clone(), rt.data_dir.clone(), port.unwrap_or(3000))
        .await
        .map_err(DbError::Internal)?;
    let port = srv.port;
    *guard = Some(srv);
    Ok(RemoteInfo {
        running: true,
        ip: local_ip_str(),
        port: Some(port),
        has_password: auth::has_password(&rt.data_dir),
    })
}

#[tauri::command]
pub async fn stop_remote_server(rt: State<'_, Arc<AppRuntime>>) -> Result<(), DbError> {
    let mut guard = rt.remote.lock().await;
    if let Some(srv) = guard.take() {
        let _ = srv.state.shutdown.send(());
    }
    Ok(())
}

#[tauri::command]
pub async fn get_remote_info(rt: State<'_, Arc<AppRuntime>>) -> Result<RemoteInfo, DbError> {
    let guard = rt.remote.lock().await;
    Ok(RemoteInfo {
        running: guard.is_some(),
        ip: local_ip_str(),
        port: guard.as_ref().map(|s| s.port),
        has_password: auth::has_password(&rt.data_dir),
    })
}

#[tauri::command]
pub async fn set_admin_password(
    rt: State<'_, Arc<AppRuntime>>,
    password: String,
) -> Result<(), DbError> {
    let trimmed = password.trim();
    if trimmed.is_empty() {
        auth::clear_password(&rt.data_dir).map_err(DbError::Validation)?;
    } else {
        auth::set_password(&rt.data_dir, &password).map_err(DbError::Validation)?;
    }
    let guard = rt.remote.lock().await;
    if let Some(srv) = guard.as_ref() {
        srv.state.clear_sessions().await;
    }
    Ok(())
}

#[tauri::command]
pub fn has_admin_password(rt: State<'_, Arc<AppRuntime>>) -> bool {
    auth::has_password(&rt.data_dir)
}

#[tauri::command]
pub fn create_table(
    app: AppHandle,
    db: State<'_, AppDb>,
    input: CreateTableInput,
) -> Result<TableView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let tid = input.tournament_id;
    let v = create_table_impl(&mut conn, input)?;
    broadcast_change(&app, Some(tid));
    Ok(v)
}

#[tauri::command]
pub fn list_tables(db: State<'_, AppDb>, tournament_id: i64) -> Result<Vec<TableView>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_tables_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn update_table(
    app: AppHandle,
    db: State<'_, AppDb>,
    table_id: i64,
    input: UpdateTableInput,
) -> Result<TableView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let v = update_table_impl(&mut conn, table_id, input)?;
    broadcast_change(&app, Some(v.tournament_id));
    Ok(v)
}

#[tauri::command]
pub fn delete_table(app: AppHandle, db: State<'_, AppDb>, table_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    delete_table_impl(&mut conn, table_id)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn preview_auto_assign(
    db: State<'_, AppDb>,
    tournament_id: i64,
) -> Result<AutoAssignReport, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    preview_auto_assign_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn auto_assign_next(
    app: AppHandle,
    db: State<'_, AppDb>,
    tournament_id: i64,
) -> Result<AutoAssignReport, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let r = auto_assign_next_impl(&mut conn, tournament_id)?;
    broadcast_change(&app, Some(tournament_id));
    Ok(r)
}

#[tauri::command]
pub fn generate_referee_pin(
    app: AppHandle,
    db: State<'_, AppDb>,
    table_id: i64,
    duration_secs: Option<u64>,
) -> Result<String, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let pin = generate_referee_pin_impl(&mut conn, table_id, duration_secs.unwrap_or(3600))?;
    broadcast_change(&app, None);
    Ok(pin)
}

#[tauri::command]
pub fn get_table_pin(db: State<'_, AppDb>, table_id: i64) -> Result<Option<TablePinView>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    get_active_table_pin_impl(&conn, table_id)
}

#[tauri::command]
pub fn get_table_referee_claim(
    db: State<'_, AppDb>,
    table_id: i64,
) -> Result<TableRefereeClaimView, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    get_table_referee_claim_impl(&conn, table_id)
}

#[tauri::command]
pub fn release_table_referee(
    app: AppHandle,
    db: State<'_, AppDb>,
    table_id: i64,
) -> Result<TableRefereeClaimView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let view = release_table_referee_impl(&mut conn, table_id)?;
    broadcast_change(&app, None);
    Ok(view)
}

#[tauri::command]
pub fn claim_referee(
    app: AppHandle,
    db: State<'_, AppDb>,
    pin: String,
    client_id: String,
) -> Result<RefereeClaimView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let (view, changed) = claim_referee_with_flag(&mut conn, &pin, &client_id)?;
    if changed {
        broadcast_change(&app, Some(view.tournament_id));
    }
    Ok(view)
}

#[tauri::command]
pub fn release_referee(
    app: AppHandle,
    db: State<'_, AppDb>,
    pin: String,
    client_id: String,
) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    release_referee_impl(&mut conn, &pin, &client_id)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn get_referee_context(db: State<'_, AppDb>, pin: String) -> Result<RefereeContext, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    get_referee_context_impl(&conn, &pin)
}

#[tauri::command]
pub fn request_referee_start(
    app: AppHandle,
    db: State<'_, AppDb>,
    pin: String,
    client_id: Option<String>,
) -> Result<RefereeRequestView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let req = request_referee_start_impl(&mut conn, &pin, client_id.as_deref())?;
    broadcast_change(&app, Some(req.tournament_id));
    Ok(req)
}

#[tauri::command]
pub fn request_referee_result(
    app: AppHandle,
    db: State<'_, AppDb>,
    input: RefereeSubmitInput,
) -> Result<RefereeRequestView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let req = request_referee_result_impl(&mut conn, input)?;
    broadcast_change(&app, Some(req.tournament_id));
    Ok(req)
}

#[tauri::command]
pub fn submit_referee_result(
    app: AppHandle,
    db: State<'_, AppDb>,
    input: RefereeSubmitInput,
) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    submit_referee_result_impl(&mut conn, input)?;
    broadcast_change(&app, None);
    Ok(())
}

#[tauri::command]
pub fn get_referee_request_status(
    db: State<'_, AppDb>,
    pin: String,
) -> Result<RefereeRequestStatusResponse, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    get_referee_request_status_impl(&conn, &pin)
}

async fn collect_active_admin_ids_desktop(app: &AppHandle, include_host: bool) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    if include_host {
        ids.push("desktop-host".to_string());
    }
    if let Some(rt) = app.try_state::<Arc<AppRuntime>>() {
        let guard = rt.remote.lock().await;
        if let Some(srv) = guard.as_ref() {
            for cid in srv.state.active_admin_ids().await {
                if !ids.contains(&cid) {
                    ids.push(cid);
                }
            }
        }
    }
    ids
}

#[tauri::command]
pub async fn list_referee_requests(
    app: AppHandle,
    db: State<'_, AppDb>,
    client_id: Option<String>,
) -> Result<Vec<RefereeRequestView>, DbError> {
    let cid = client_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("desktop-host")
        .to_string();
    let active_ids = collect_active_admin_ids_desktop(&app, true).await;
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_referee_requests_impl(&conn, &active_ids, Some(&cid))
}

#[tauri::command]
pub async fn respond_referee_request(
    app: AppHandle,
    db: State<'_, AppDb>,
    request_id: i64,
    action: String,
    client_id: Option<String>,
    note: Option<String>,
) -> Result<RefereeRequestView, DbError> {
    let cid = client_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("desktop-host")
        .to_string();
    let active_ids = collect_active_admin_ids_desktop(&app, true).await;
    let updated = {
        let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        respond_referee_request_impl(&mut conn, request_id, &action, &cid, &active_ids, note.as_deref())?
    };
    broadcast_change(&app, Some(updated.tournament_id));
    Ok(updated)
}

#[tauri::command]
pub async fn heartbeat_admin_presence(
    rt: State<'_, Arc<AppRuntime>>,
    client_id: String,
) -> Result<usize, DbError> {
    let guard = rt.remote.lock().await;
    if let Some(srv) = guard.as_ref() {
        srv.state.touch_admin(&client_id).await;
        return Ok(srv.state.active_admin_ids().await.len() + 1);
    }
    Ok(1)
}

#[tauri::command]
pub async fn leave_admin_presence(
    app: AppHandle,
    rt: State<'_, Arc<AppRuntime>>,
    client_id: String,
) -> Result<(), DbError> {
    let guard = rt.remote.lock().await;
    if let Some(srv) = guard.as_ref() {
        srv.state.remove_admin(&client_id).await;
        srv.state.broadcast_refresh(None);
    } else {
        broadcast_change(&app, None);
    }
    Ok(())
}

#[tauri::command]
pub fn tv_dashboard(db: State<'_, AppDb>, tournament_id: i64) -> Result<TvDashboard, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    tv_dashboard_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn get_standings(db: State<'_, AppDb>, tournament_id: i64) -> Result<Vec<StandingRow>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    get_standings_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn apply_penalty(
    app: AppHandle,
    db: State<'_, AppDb>,
    input: ApplyPenaltyInput,
) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let tid = input.tournament_id;
    apply_penalty_impl(&mut conn, input)?;
    broadcast_change(&app, Some(tid));
    Ok(())
}

#[tauri::command]
pub fn promote_to_knockout_cmd(
    app: AppHandle,
    db: State<'_, AppDb>,
    input: PromoteToKnockoutInput,
) -> Result<Vec<i64>, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let tid = input.tournament_id;
    let res = promote_to_knockout_impl(&mut conn, input)?;
    broadcast_change(&app, Some(tid));
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{ConditionLogic, SchedulingPolicy};

    fn mem_db() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        AppDb::run_migrations_on(&mut conn).unwrap();
        conn
    }

    #[test]
    fn full_lifecycle_and_cooldown_flow() {
        let mut conn = mem_db();
        let t = create_tournament_impl(
            &mut conn,
            CreateTournamentInput {
                preset_id: "fixed_teams".into(),
                name: "Torneio Teste".into(),
                mode: None,
                team_size: None,
                tables_count: Some(2),
                turns: None,
                scoring: None,
                behavior: Some(serde_json::json!({ "rematch_cooldown": 2 })),
                tiebreakers: None,
                seed: Some(42),
            },
        )
        .unwrap();

        for i in 1..=4 {
            add_team_impl(
                &mut conn,
                t.id,
                vec![format!("A{}", i), format!("B{}", i)],
                Some(format!("Equipa {}", i)),
            )
            .unwrap();
        }
        start_tournament_impl(&mut conn, t.id).unwrap();
        let matches = list_matches_impl(&conn, t.id).unwrap();
        assert_eq!(matches.len(), 2);

        for m in &matches {
            register_result_impl(
                &mut conn,
                RegisterResultInput {
                    match_id: m.id,
                    result_type: "manual".into(),
                    winner: None,
                    score_a: Some(61),
                    score_b: Some(59),
                    sets: None,
                },
            )
            .unwrap();
        }
        let t2 = next_round_impl(&mut conn, t.id).unwrap();
        assert_eq!(t2.current_round, 2);
    }

    #[test]
    fn ko_bye_no_win_soft_draw_rejected_and_withdrawal_forfeit() {
        let mut conn = mem_db();
        let t = create_tournament_impl(
            &mut conn,
            CreateTournamentInput {
                preset_id: "knockout".into(),
                name: "KO".into(),
                mode: Some("knockout".into()),
                team_size: Some(1),
                tables_count: Some(2),
                turns: None,
                scoring: None,
                behavior: Some(serde_json::json!({ "bye_grants_win": false })),
                tiebreakers: None,
                seed: Some(1),
            },
        )
        .unwrap();

        let t1 = add_team_impl(&mut conn, t.id, vec!["J1".into()], None).unwrap();
        let _t2 = add_team_impl(&mut conn, t.id, vec!["J2".into()], None).unwrap();
        let t3 = add_team_impl(&mut conn, t.id, vec!["J3".into()], None).unwrap();

        start_tournament_impl(&mut conn, t.id).unwrap();
        let matches = list_matches_impl(&conn, t.id).unwrap();
        let r1_bye = matches.iter().find(|m| m.round == 1 && m.result_type.as_deref() == Some("bye")).unwrap();
        assert_eq!(r1_bye.score_a, Some(0));

        let teams_after_start = list_teams_impl(&conn, t.id).unwrap();
        let bye_team = teams_after_start.iter().find(|tm| tm.id == r1_bye.team_a_id).unwrap();
        assert_eq!(bye_team.wins, 0);

        let r1_open = matches.iter().find(|m| m.round == 1 && m.status == "pending").unwrap();
        let sd_res = register_result_impl(
            &mut conn,
            RegisterResultInput {
                match_id: r1_open.id,
                result_type: "soft_draw".into(),
                winner: None,
                score_a: Some(1),
                score_b: Some(1),
                sets: None,
            },
        );
        assert!(sd_res.is_err());

        withdraw_team_impl(&mut conn, t3.id).unwrap();
        let updated = list_matches_impl(&conn, t.id).unwrap();
        let forfeited = updated.iter().find(|m| m.id == r1_open.id).unwrap();
        assert_eq!(forfeited.status, "finished");
        assert_eq!(forfeited.result_type.as_deref(), Some("withdrawal"));
        assert_eq!(t1.id, r1_bye.team_a_id);
    }

    #[test]
    fn admin_vs_referee_soft_draw_and_league_penalties_standings() {
        let mut conn = mem_db();
        let t = create_tournament_impl(
            &mut conn,
            CreateTournamentInput {
                preset_id: "league".into(),
                name: "Liga".into(),
                mode: Some("league".into()),
                team_size: Some(1),
                tables_count: Some(1),
                turns: Some(1),
                scoring: Some(ScoringPatch {
                    mode: Some(ScoreMode::Race),
                    target: Some(21),
                    min_lead: Some(Some(2)),
                    allow_draws: Some(false),
                    allow_soft_draw: Some(true),
                    ..Default::default()
                }),
                behavior: None,
                tiebreakers: None,
                seed: Some(7),
            },
        )
        .unwrap();

        let ta = add_team_impl(&mut conn, t.id, vec!["Ana".into()], Some("Ana".into())).unwrap();
        let tb = add_team_impl(&mut conn, t.id, vec!["Bia".into()], Some("Bia".into())).unwrap();
        start_tournament_impl(&mut conn, t.id).unwrap();

        let m = list_matches_impl(&conn, t.id).unwrap().into_iter().next().unwrap();

        let ref_err = register_result_with_role(
            &mut conn,
            RegisterResultInput {
                match_id: m.id,
                result_type: "soft_draw".into(),
                winner: None,
                score_a: Some(18),
                score_b: Some(18),
                sets: None,
            },
            false,
        );
        assert!(matches!(ref_err, Err(DbError::Unauthorized(_))));

        register_result_with_role(
            &mut conn,
            RegisterResultInput {
                match_id: m.id,
                result_type: "soft_draw".into(),
                winner: None,
                score_a: Some(18),
                score_b: Some(18),
                sets: None,
            },
            true,
        )
        .unwrap();

        apply_penalty_impl(
            &mut conn,
            ApplyPenaltyInput {
                tournament_id: t.id,
                target_type: "team".into(),
                target_id: ta.id,
                points: -2,
                reason: Some("atraso".into()),
            },
        )
        .unwrap();

        let standings = get_standings_impl(&conn, t.id).unwrap();
        assert_eq!(standings[0].id, tb.id);
        assert_eq!(standings[1].id, ta.id);
        assert_eq!(standings[1].penalty_points, -2);
        assert_eq!(standings[1].points, standings[1].match_points as i64 - 2);
    }

    #[test]
    fn stage_advancement_top_n_per_group() {
        let mut conn = mem_db();
        let t = create_tournament_impl(
            &mut conn,
            CreateTournamentInput {
                preset_id: "league".into(),
                name: "Grupos".into(),
                mode: Some("league".into()),
                team_size: Some(1),
                tables_count: Some(2),
                turns: None,
                scoring: None,
                behavior: None,
                tiebreakers: None,
                seed: Some(9),
            },
        )
        .unwrap();

        for i in 1..=4 {
            add_team_impl(&mut conn, t.id, vec![format!("E{}", i)], Some(format!("E{}", i))).unwrap();
        }

        let stages = vec![
            StageConfig {
                name: "Grupos".into(),
                format: TournamentMode::League,
                team_size: 1,
                team_formation: TeamFormationRule::RegisterAll {
                    draw_order: DrawOrder::Arrival,
                },
                advancement: AdvancementRule::TopNPerGroup {
                    groups: 2,
                    per_group: 1,
                    tiebreakers: vec![Tiebreaker::Wins],
                },
                scoring_override: None,
                scheduling: SchedulingPolicy {
                    conditions: vec![],
                    logic: ConditionLogic::All,
                    enabled: false,
                },
                match_priority: 100,
            },
            StageConfig {
                name: "Final".into(),
                format: TournamentMode::Knockout,
                team_size: 1,
                team_formation: TeamFormationRule::PromoteTopN {
                    from_stage_index: 0,
                    count: 2,
                    tiebreakers: vec![Tiebreaker::Wins],
                    draw_order: DrawOrder::Seeded,
                },
                advancement: AdvancementRule::WinningTeam,
                scoring_override: None,
                scheduling: SchedulingPolicy::default(),
                match_priority: 200,
            },
        ];

        set_tournament_pipeline_impl(&mut conn, t.id, stages, vec![]).unwrap();
        let selected = advance_stage_impl(&mut conn, t.id, 1).unwrap();
        assert_eq!(selected.len(), 2);
        let pipe = get_tournament_pipeline_impl(&conn, t.id).unwrap();
        assert_eq!(pipe.stages[1].status, "running");
    }

    #[test]
    fn mid_tournament_pipeline_reopens_and_advances_stage_two() {
        let mut conn = mem_db();
        let t = create_tournament_impl(
            &mut conn,
            CreateTournamentInput {
                preset_id: "knockout".into(),
                name: "KO 2 Fases".into(),
                mode: Some("knockout".into()),
                team_size: Some(1),
                tables_count: Some(2),
                turns: None,
                scoring: None,
                behavior: None,
                tiebreakers: None,
                seed: Some(11),
            },
        )
        .unwrap();

        for i in 1..=4 {
            add_team_impl(&mut conn, t.id, vec![format!("T{}", i)], Some(format!("T{}", i))).unwrap();
        }
        start_tournament_impl(&mut conn, t.id).unwrap();
        for round in [1u32, 2u32] {
            let ms = list_matches_impl(&conn, t.id).unwrap();
            for m in ms.into_iter().filter(|m| m.round == round && m.status == "pending") {
                register_result_impl(
                    &mut conn,
                    RegisterResultInput {
                        match_id: m.id,
                        result_type: "manual".into(),
                        winner: None,
                        score_a: Some(2),
                        score_b: Some(0),
                        sets: None,
                    },
                )
                .unwrap();
            }
        }
        assert_eq!(get_tournament_impl(&conn, t.id).unwrap().status, "finished");

        let stages = vec![
            StageConfig {
                name: "Fase 1".into(),
                format: TournamentMode::Knockout,
                team_size: 1,
                team_formation: TeamFormationRule::RegisterAll { draw_order: DrawOrder::Arrival },
                advancement: AdvancementRule::TopN { count: 3, tiebreakers: vec![Tiebreaker::Wins] },
                scoring_override: None,
                scheduling: SchedulingPolicy::default(),
                match_priority: 100,
            },
            StageConfig {
                name: "Final Top 3".into(),
                format: TournamentMode::Knockout,
                team_size: 1,
                team_formation: TeamFormationRule::PromoteTopN {
                    from_stage_index: 0,
                    count: 3,
                    tiebreakers: vec![Tiebreaker::Wins],
                    draw_order: DrawOrder::Seeded,
                },
                advancement: AdvancementRule::WinningTeam,
                scoring_override: None,
                scheduling: SchedulingPolicy::default(),
                match_priority: 200,
            },
        ];

        set_tournament_pipeline_impl(&mut conn, t.id, stages, vec![]).unwrap();
        let reopened = get_tournament_impl(&conn, t.id).unwrap();
        assert_eq!(reopened.status, "running");
        assert_eq!(list_matches_impl(&conn, t.id).unwrap().len(), 3);

        let advanced = advance_stage_impl(&mut conn, t.id, 1).unwrap();
        assert_eq!(advanced.len(), 3);
        let pipe = get_tournament_pipeline_impl(&conn, t.id).unwrap();
        assert_eq!(pipe.stages[0].status, "finished");
        assert_eq!(pipe.stages[1].status, "running");
    }

    #[test]
    fn zero_trust_referee_quorum_and_sequential_auto_assign() {
        let mut conn = mem_db();
        let t = create_tournament_impl(
            &mut conn,
            CreateTournamentInput {
                preset_id: "league".into(),
                name: "Arbitragem".into(),
                mode: Some("league".into()),
                team_size: Some(1),
                tables_count: Some(0),
                turns: Some(1),
                scoring: None,
                behavior: None,
                tiebreakers: None,
                seed: Some(3),
            },
        )
        .unwrap();

        for i in 1..=4 {
            add_team_impl(&mut conn, t.id, vec![format!("E{}", i)], Some(format!("E{}", i))).unwrap();
        }
        let m1 = create_table_impl(&mut conn, CreateTableInput { tournament_id: t.id, name: "Mesa 1".into(), tags: None, display_order: Some(1) }).unwrap();
        let m2 = create_table_impl(&mut conn, CreateTableInput { tournament_id: t.id, name: "Mesa 2".into(), tags: None, display_order: Some(2) }).unwrap();
        let m4 = create_table_impl(&mut conn, CreateTableInput { tournament_id: t.id, name: "Mesa 4".into(), tags: None, display_order: Some(4) }).unwrap();
        let _ = m2;
        start_tournament_impl(&mut conn, t.id).unwrap();

        let preview = preview_auto_assign_impl(&conn, t.id).unwrap();
        assert_eq!(preview.assigned.len(), 2);
        assert_eq!(preview.assigned[0].table_id, m1.id);
        assert_eq!(preview.assigned[1].table_id, m2.id);

        let applied = auto_assign_next_impl(&mut conn, t.id).unwrap();
        assert_eq!(applied.assigned.len(), 2);

        let pin = generate_referee_pin_impl(&mut conn, m1.id, 3600).unwrap();
        let req_start = request_referee_start_impl(&mut conn, &pin, None).unwrap();
        let admins = vec!["a1".to_string(), "a2".to_string()];

        // a1 can ignore while a2 is still active
        let ign = respond_referee_request_impl(&mut conn, req_start.id, "ignore", "a1", &admins, None).unwrap();
        assert!(!ign.can_ignore);

        // a2 cannot ignore because a2 is the last active admin not ignoring
        let err = respond_referee_request_impl(&mut conn, req_start.id, "ignore", "a2", &admins, None);
        assert!(err.is_err());

        // confirm start
        respond_referee_request_impl(&mut conn, req_start.id, "confirm", "a2", &admins, None).unwrap();
        let req_res = request_referee_result_impl(&mut conn, RefereeSubmitInput { pin: pin.clone(), score_a: 2, score_b: 1, sets: None, client_id: None }).unwrap();
        respond_referee_request_impl(&mut conn, req_res.id, "confirm", "a1", &admins, None).unwrap();
        let st = get_referee_request_status_impl(&conn, &pin).unwrap();
        assert_eq!(st.request.unwrap().status, "approved");
        assert!(m4.id > 0);
    }

    #[test]
    fn referee_claim_single_holder_release_and_pin_rotation() {
        let mut conn = mem_db();
        let t = create_tournament_impl(
            &mut conn,
            CreateTournamentInput {
                preset_id: "league".into(),
                name: "Claim".into(),
                mode: Some("league".into()),
                team_size: Some(1),
                tables_count: Some(1),
                turns: Some(1),
                scoring: None,
                behavior: None,
                tiebreakers: None,
                seed: Some(5),
            },
        )
        .unwrap();
        for i in 1..=4 {
            add_team_impl(&mut conn, t.id, vec![format!("E{}", i)], Some(format!("E{}", i))).unwrap();
        }
        start_tournament_impl(&mut conn, t.id).unwrap();
        let table = list_tables_impl(&conn, t.id).unwrap()[0].clone();
        let mid = list_matches_impl(&conn, t.id).unwrap()[0].id;
        assign_table_impl(&mut conn, mid, table.id).unwrap();

        let pin = generate_referee_pin_impl(&mut conn, table.id, 3600).unwrap();

        let (claim, changed) = claim_referee_with_flag(&mut conn, &pin, "phone-a").unwrap();
        assert!(changed);
        assert_eq!(claim.match_id, mid);

        let (_v, changed) = claim_referee_with_flag(&mut conn, &pin, "phone-a").unwrap();
        assert!(!changed, "heartbeat do mesmo dispositivo não muda o estado");

        let err = claim_referee_with_flag(&mut conn, &pin, "phone-b").unwrap_err();
        assert!(matches!(err, DbError::Conflict(_)));

        let err = request_referee_start_impl(&mut conn, &pin, Some("phone-b")).unwrap_err();
        assert!(matches!(err, DbError::Conflict(_)));

        assert!(get_table_referee_claim_impl(&conn, table.id).unwrap().claimed);

        let released = release_table_referee_impl(&mut conn, table.id).unwrap();
        assert!(!released.claimed);
        let err = claim_referee_with_flag(&mut conn, &pin, "phone-a").unwrap_err();
        assert!(matches!(err, DbError::Conflict(_)));

        let (claim_b, _) = claim_referee_with_flag(&mut conn, &pin, "phone-b").unwrap();
        assert_eq!(claim_b.match_id, mid);

        let new_pin = generate_referee_pin_impl(&mut conn, table.id, 3600).unwrap();
        assert!(!get_table_referee_claim_impl(&conn, table.id).unwrap().claimed);
        let err = claim_referee_with_flag(&mut conn, &pin, "phone-a").unwrap_err();
        assert!(matches!(err, DbError::InvalidPin));
        let (claim_c, _) = claim_referee_with_flag(&mut conn, &new_pin, "phone-a").unwrap();
        assert_eq!(claim_c.table_id, table.id);
    }
}
