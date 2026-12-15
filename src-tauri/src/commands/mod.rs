use crate::behavior::{Behavior, DrawOrder, Pairing};
use crate::db::{audit, checkpoint, AppDb, DbError};
use crate::engine::{
    bracket_rounds, bracket_slots, build_team_tiebreak_ctx, canonical, evaluate_readiness,
    form_teams_with_constraints, generate_americano_round, generate_bracket,
    generate_mexicano_round, generate_round_robin, group_people_pots, pair_by_level_opts,
    pair_groups_opts, pair_random, promote_to_knockout, propagate_bracket_winner, shuffle,
    sort_by_tiebreakers_with_ctx, table_matches_requirements, AdvancementRule, FillPool, Player,
    PriorityCriterion, ReadinessReport, SchedulingPolicy, StageConfig, Table, Team,
    TeamFormationRule, Tiebreaker, TournamentMode, TournamentStatus, TvDashboard, TvMatchView,
    TvStandingRow,
};
use crate::presets::{self, Preset};
use crate::scoring::{Scoring, ScoringPatch, Victory};
use crate::server::{self, auth};
use crate::AppRuntime;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::State;

pub struct DataDir(pub PathBuf);

fn now_secs() -> Result<i64, DbError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .map_err(|_| DbError::TimeError)
}

fn gen_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
        ^ 0x9E37_79B9_7F4A_7C15
}

fn default_tiebreakers() -> Vec<Tiebreaker> {
    vec![
        Tiebreaker::Wins,
        Tiebreaker::PointDiff,
        Tiebreaker::PointsFor,
        Tiebreaker::HeadToHead,
    ]
}

fn parse_tiebreakers(v: &serde_json::Value) -> Vec<Tiebreaker> {
    v.get("tiebreakers")
        .and_then(|x| serde_json::from_value::<Vec<Tiebreaker>>(x.clone()).ok())
        .filter(|list| !list.is_empty())
        .unwrap_or_else(default_tiebreakers)
}

// ═══════════════════════════════════════════════════════════════════════════
// DTOs & VIEW MODELS
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayerPrefView {
    pub player_id: i64,
    pub pref_type: String,
    pub target_id: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamMemberView {
    pub player_id: i64,
    pub name: String,
    pub slot: u32,
    pub withdrawn: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetScore {
    pub a: u32,
    pub b: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    #[serde(default = "default_result_type")]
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

fn default_result_type() -> String {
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
}

#[derive(Debug, Clone, Serialize)]
pub struct AutoAssignItem {
    pub match_id: i64,
    pub table_id: i64,
    pub table_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AutoAssignSkipped {
    pub match_id: i64,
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
// INTERNAL LOADERS & HELPERS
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
            "SELECT preset_id, name, mode, status, config_json, created_at, finished_at, seed
             FROM tournaments WHERE id = ?1",
            params![id],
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
                ))
            },
        )
        .optional()?;
    let (preset_id, name, mode, status, config_str, created_at, finished_at, seed_signed) =
        row.ok_or(DbError::NotFound)?;

    let cfg: serde_json::Value =
        serde_json::from_str(&config_str).unwrap_or_else(|_| serde_json::json!({}));
    let preset_default_size = presets::resolve(&preset_id).map(|p| p.team_size).unwrap_or(2);
    let team_size = cfg
        .get("team_size")
        .and_then(|x| x.as_u64())
        .map(|x| x as u32)
        .unwrap_or(preset_default_size);
    let tables_count = cfg
        .get("tables_count")
        .and_then(|x| x.as_u64())
        .map(|x| x as u32)
        .unwrap_or(0);
    let turns = cfg
        .get("turns")
        .and_then(|x| x.as_u64())
        .map(|x| (x as u32).max(1))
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
        seed: seed_signed as u64,
        raw_config: cfg,
    })
}

fn meta_to_view(conn: &Connection, m: &TournamentMeta) -> Result<TournamentView, DbError> {
    let (current_round, total_rounds): (u32, u32) = conn.query_row(
        "SELECT COALESCE(MAX(CASE WHEN status != 'draft' THEN round ELSE 0 END), 0),
                COALESCE(MAX(round), 0)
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
        current_round,
        total_rounds,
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
        .and_then(|v| v.as_object().cloned())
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
        "SELECT id, tournament_id, name, player_a_id, player_b_id, round_formed,
                wins, losses, draws, points_for, points_against, penalty_points
         FROM teams WHERE tournament_id = ?1 AND withdrawn = 0 AND round_formed IS NULL
         ORDER BY id ASC",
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
    if ids.is_empty() {
        let legacy: Option<(i64, Option<i64>)> = conn
            .query_row(
                "SELECT player_a_id, player_b_id FROM teams WHERE id = ?1",
                params![team_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((a, b)) = legacy {
            if a > 0 {
                ids.push(a);
            }
            if let Some(bid) = b {
                if bid > 0 && bid != a {
                    ids.push(bid);
                }
            }
        }
    }
    Ok(ids)
}

fn team_display_name(conn: &Connection, team_id: i64) -> Result<String, DbError> {
    if team_id <= 0 {
        return Ok("A definir".into());
    }
    let custom: Option<Option<String>> = conn
        .query_row(
            "SELECT name FROM teams WHERE id = ?1",
            params![team_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(custom_opt) = custom else {
        return Ok(format!("Equipa #{}", team_id));
    };
    if let Some(n) = custom_opt {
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
    let mut history: HashMap<(i64, i64), u32> = HashMap::new();
    let mut s = conn.prepare(
        "SELECT round, team_a_id, team_b_id FROM matches
         WHERE tournament_id = ?1 AND team_a_id > 0 AND team_b_id IS NOT NULL AND team_b_id > 0",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
    })?;
    for row in rows {
        let (round, a, b) = row?;
        let pair = canonical(a, b);
        history
            .entry(pair)
            .and_modify(|r| {
                if round > *r {
                    *r = round;
                }
            })
            .or_insert(round);
    }
    Ok(history)
}

fn load_player_opponent_history(
    conn: &Connection,
    tournament_id: i64,
) -> Result<HashMap<(i64, i64), u32>, DbError> {
    let mut history: HashMap<(i64, i64), u32> = HashMap::new();
    let mut s = conn.prepare(
        "SELECT round, team_a_id, team_b_id FROM matches
         WHERE tournament_id = ?1 AND team_a_id > 0 AND team_b_id IS NOT NULL AND team_b_id > 0",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        Ok((r.get::<_, u32>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
    })?;
    for row in rows {
        let (round, ta, tb) = row?;
        let ma = load_team_member_ids(conn, ta)?;
        let mb = load_team_member_ids(conn, tb)?;
        for x in &ma {
            for y in &mb {
                let pair = canonical(*x, *y);
                history
                    .entry(pair)
                    .and_modify(|r| {
                        if round > *r {
                            *r = round;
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
    for r in rows {
        let (a, b) = r?;
        if a > 0 && b > 0 && a != b {
            set.insert(canonical(a, b));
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
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (pid, ptype, tid) = row?;
        if pid == tid {
            continue;
        }
        match ptype.as_str() {
            "must_play_with" => {
                must.entry(pid).or_default().insert(tid);
                must.entry(tid).or_default().insert(pid);
            }
            "must_not_play_with" => {
                forbid.entry(pid).or_default().insert(tid);
                forbid.entry(tid).or_default().insert(pid);
            }
            _ => {}
        }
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
        "INSERT INTO teams (tournament_id, name, player_a_id, player_b_id, round_formed)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![tournament_id, name, pa, pb, round_formed],
    )?;
    let team_id = conn.last_insert_rowid();
    for (idx, &pid) in member_ids.iter().enumerate() {
        conn.execute(
            "INSERT OR IGNORE INTO team_members (team_id, player_id, slot) VALUES (?1, ?2, ?3)",
            params![team_id, pid, (idx + 1) as u32],
        )?;
    }
    if let Some(r) = round_formed {
        for i in 0..member_ids.len() {
            for j in (i + 1)..member_ids.len() {
                let (a, b) = canonical(member_ids[i], member_ids[j]);
                conn.execute(
                    "INSERT INTO partnerships (tournament_id, player_a_id, player_b_id, round, team_id)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![tournament_id, a, b, r, team_id],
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
    let ts = now_secs()?;
    conn.execute(
        "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, score_a, score_b, result_type, status, finished_at, stage, stage_id)
         VALUES (?1, ?2, 0, ?3, NULL, ?4, ?5, 'bye', 'finished', ?6, ?7, ?8)",
        params![
            tournament_id,
            round,
            team_id,
            if grant_win { Some(1u32) } else { Some(0u32) },
            Some(0u32),
            ts,
            stage,
            stage_id,
        ],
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
    let pending_any: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND status != 'finished')",
        params![meta.id],
        |r| r.get(0),
    )?;
    if !pending_any && matches!(meta.mode.as_str(), "knockout" | "league") {
        let ts = now_secs()?;
        conn.execute(
            "UPDATE tournaments SET status = 'finished', finished_at = ?1 WHERE id = ?2",
            params![ts, meta.id],
        )?;
        audit(conn, "system", "auto_finish", "tournament", Some(meta.id), Some("all_matches_finished"));
        return Ok(());
    }

    if presets::is_closed(&meta.mode) {
        return Ok(());
    }

    let reached = match meta.scoring.victory {
        Victory::Wins => {
            if presets::is_individual(&meta.mode) {
                let max_w: i64 = conn.query_row(
                    "SELECT COALESCE(MAX(wins - penalty_points), 0) FROM players WHERE tournament_id = ?1 AND withdrawn = 0",
                    params![meta.id],
                    |r| r.get(0),
                )?;
                max_w >= meta.scoring.target_wins as i64
            } else {
                let max_w: i64 = conn.query_row(
                    "SELECT COALESCE(MAX(wins - penalty_points), 0) FROM teams WHERE tournament_id = ?1 AND withdrawn = 0",
                    params![meta.id],
                    |r| r.get(0),
                )?;
                max_w >= meta.scoring.target_wins as i64
            }
        }
        Victory::Points => {
            let expr = meta.scoring.points_expr();
            if presets::is_individual(&meta.mode) {
                let max_p: i64 = conn.query_row(
                    &format!(
                        "SELECT COALESCE(MAX({} - penalty_points), 0) FROM players WHERE tournament_id = ?1 AND withdrawn = 0",
                        expr
                    ),
                    params![meta.id],
                    |r| r.get(0),
                )?;
                max_p >= meta.scoring.target_wins as i64
            } else {
                let max_p: i64 = conn.query_row(
                    &format!(
                        "SELECT COALESCE(MAX({} - penalty_points), 0) FROM teams WHERE tournament_id = ?1 AND withdrawn = 0",
                        expr
                    ),
                    params![meta.id],
                    |r| r.get(0),
                )?;
                max_p >= meta.scoring.target_wins as i64
            }
        }
        Victory::Rounds => {
            let current_round: u32 = conn.query_row(
                "SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1",
                params![meta.id],
                |r| r.get(0),
            )?;
            let round_open: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND round = ?2 AND status != 'finished')",
                params![meta.id, current_round],
                |r| r.get(0),
            )?;
            !round_open && current_round >= meta.scoring.target_wins
        }
    };

    if reached {
        let round_open: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND status != 'finished')",
            params![meta.id],
            |r| r.get(0),
        )?;
        if !round_open {
            let ts = now_secs()?;
            conn.execute(
                "UPDATE tournaments SET status = 'finished', finished_at = ?1 WHERE id = ?2",
                params![ts, meta.id],
            )?;
            audit(conn, "system", "auto_finish", "tournament", Some(meta.id), Some("target_reached"));
        }
    }
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
// TOURNAMENT CRUD & CONFIGURATION
// ═══════════════════════════════════════════════════════════════════════════

pub fn list_tournaments_impl(conn: &Connection) -> Result<Vec<TournamentView>, DbError> {
    let ids: Vec<i64> = {
        let mut s = conn.prepare("SELECT id FROM tournaments ORDER BY created_at DESC, id DESC")?;
        s.query_map([], |r| r.get(0))?.collect::<Result<Vec<_>, _>>()?
    };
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
    let name = input.name.trim();
    if name.is_empty() {
        return Err(DbError::Validation("O nome do torneio não pode estar vazio.".into()));
    }
    let preset = presets::resolve(&input.preset_id);
    let mode = input
        .mode
        .clone()
        .or_else(|| preset.as_ref().map(|p| p.mode.clone()))
        .unwrap_or_else(|| "fixed_pairs".into());
    if TournamentMode::from_str(&mode).is_none() {
        return Err(DbError::Validation(format!("Modo desconhecido: {}", mode)));
    }

    let (min_sz, max_sz) = presets::size_bounds(&mode);
    let team_size = input
        .team_size
        .or_else(|| preset.as_ref().map(|p| p.team_size))
        .unwrap_or(2);
    if !(min_sz..=max_sz).contains(&team_size) {
        return Err(DbError::Validation(format!(
            "O tamanho da equipa tem de estar entre {} e {}",
            min_sz, max_sz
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
    if let Some(bv) = &input.behavior {
        behavior.apply_json(bv);
    }

    let tiebreakers = input
        .tiebreakers
        .filter(|t| !t.is_empty())
        .unwrap_or_else(default_tiebreakers);
    let tables_count = input.tables_count.unwrap_or(0).min(64);
    let turns = input.turns.unwrap_or(1).clamp(1, 4);
    let seed = input.seed.unwrap_or_else(gen_seed);
    let ts = now_secs()?;

    let cfg_json = serialize_config(
        team_size,
        tables_count,
        turns,
        &scoring,
        &behavior,
        &tiebreakers,
        None,
    );

    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO tournaments (preset_id, name, mode, status, config_json, created_at, seed)
         VALUES (?1, ?2, ?3, 'registration', ?4, ?5, ?6)",
        params![input.preset_id, name, mode, cfg_json, ts, seed as i64],
    )?;
    let tid = tx.last_insert_rowid();

    for i in 1..=tables_count {
        tx.execute(
            "INSERT INTO tables (tournament_id, name, tags_json, is_active, display_order)
             VALUES (?1, ?2, '[]', 1, ?3)",
            params![tid, format!("Mesa {}", i), i as i32],
        )?;
    }

    audit(&tx, "admin", "create", "tournament", Some(tid), Some(name));
    tx.commit()?;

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

    if let Some(ref n) = patch.name {
        if n.trim() != meta.name {
            changed.push("name".into());
        }
    }
    if let Some(ref m) = patch.mode {
        if m != &meta.mode {
            changed.push("mode".into());
            structural = true;
        }
    }
    if let Some(sz) = patch.team_size {
        if sz != meta.team_size {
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
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| meta.name.clone());
    if new_name.is_empty() {
        return Err(DbError::Validation("O nome do torneio não pode estar vazio.".into()));
    }

    let new_mode = patch.mode.unwrap_or_else(|| meta.mode.clone());
    if TournamentMode::from_str(&new_mode).is_none() {
        return Err(DbError::Validation(format!("Modo desconhecido: {}", new_mode)));
    }

    let (min_sz, max_sz) = presets::size_bounds(&new_mode);
    let new_team_size = patch.team_size.unwrap_or(meta.team_size);
    if !(min_sz..=max_sz).contains(&new_team_size) {
        return Err(DbError::Validation(format!(
            "O tamanho da equipa tem de estar entre {} e {}",
            min_sz, max_sz
        )));
    }

    let mut new_scoring = meta.scoring.clone();
    if let Some(ref sp) = patch.scoring {
        new_scoring.apply(sp);
    }
    new_scoring.normalize(&new_mode);
    new_scoring.validate(&new_mode)?;

    let mut new_behavior = meta.behavior.clone();
    if let Some(ref bv) = patch.behavior {
        new_behavior.apply_json(bv);
    }

    let new_tiebreakers = patch.tiebreakers.unwrap_or_else(|| meta.tiebreakers.clone());
    let new_tables_count = patch.tables_count.unwrap_or(meta.tables_count).min(64);
    let new_turns = patch.turns.unwrap_or(meta.turns).clamp(1, 4);

    if plan.will_reset && reset.as_deref() != Some("matches") && reset.as_deref() != Some("full") {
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

    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE tournaments SET name = ?1, mode = ?2, config_json = ?3 WHERE id = ?4",
        params![new_name, new_mode, cfg_json, id],
    )?;

    if new_tables_count != meta.tables_count {
        let existing_count: u32 = tx.query_row(
            "SELECT COUNT(*) FROM tables WHERE tournament_id = ?1",
            params![id],
            |r| r.get(0),
        )?;
        if new_tables_count > existing_count {
            for i in (existing_count + 1)..=new_tables_count {
                tx.execute(
                    "INSERT INTO tables (tournament_id, name, tags_json, is_active, display_order)
                     VALUES (?1, ?2, '[]', 1, ?3)",
                    params![id, format!("Mesa {}", i), i as i32],
                )?;
            }
        }
    }

    if plan.will_reset || reset.is_some() {
        reset_tournament_tx(&tx, id, &meta.mode, false)?;
    } else {
        check_victory_auto_finish(&tx, &load_tournament_meta(&tx, id)?)?;
    }

    audit(&tx, "admin", "update", "tournament", Some(id), Some(&new_name));
    tx.commit()?;

    get_tournament_impl(conn, id)
}

fn reset_tournament_tx(
    tx: &rusqlite::Transaction,
    id: i64,
    mode: &str,
    shuffle_seed: bool,
) -> Result<(), DbError> {
    tx.execute("DELETE FROM matches WHERE tournament_id = ?1", params![id])?;
    tx.execute("DELETE FROM partnerships WHERE tournament_id = ?1", params![id])?;
    tx.execute("DELETE FROM penalties WHERE tournament_id = ?1", params![id])?;
    if presets::is_individual(mode) {
        tx.execute("DELETE FROM teams WHERE tournament_id = ?1", params![id])?;
    } else {
        tx.execute("DELETE FROM teams WHERE tournament_id = ?1 AND round_formed IS NOT NULL", params![id])?;
    }
    tx.execute(
        "UPDATE teams SET wins = 0, losses = 0, draws = 0, points_for = 0, points_against = 0, penalty_points = 0
         WHERE tournament_id = ?1",
        params![id],
    )?;
    tx.execute(
        "UPDATE players SET wins = 0, losses = 0, draws = 0, points_for = 0, points_against = 0, penalty_points = 0
         WHERE tournament_id = ?1",
        params![id],
    )?;
    tx.execute(
        "UPDATE tournament_stages SET status = 'pending' WHERE tournament_id = ?1",
        params![id],
    )?;
    tx.execute(
        "DELETE FROM stage_participants WHERE stage_id IN (SELECT id FROM tournament_stages WHERE tournament_id = ?1)",
        params![id],
    )?;
    if shuffle_seed {
        tx.execute(
            "UPDATE tournaments SET status = 'registration', finished_at = NULL, seed = ?1 WHERE id = ?2",
            params![gen_seed() as i64, id],
        )?;
    } else {
        tx.execute(
            "UPDATE tournaments SET status = 'registration', finished_at = NULL WHERE id = ?1",
            params![id],
        )?;
    }
    Ok(())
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
    let affected = tx.execute("DELETE FROM tournaments WHERE id = ?1", params![id])?;
    if affected == 0 {
        return Err(DbError::NotFound);
    }
    audit(&tx, "admin", "delete", "tournament", Some(id), None);
    tx.commit()?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
// PLAYERS, PREFERENCES & TEAMS
// ═══════════════════════════════════════════════════════════════════════════

pub fn add_player_impl(
    conn: &mut Connection,
    tournament_id: i64,
    name: String,
) -> Result<PlayerView, DbError> {
    let trimmed = name.trim();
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
            "Já existe um jogador chamado '{}'.",
            trimmed
        )));
    }

    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO players (tournament_id, name) VALUES (?1, ?2)",
        params![tournament_id, trimmed],
    )?;
    let pid = tx.last_insert_rowid();
    audit(&tx, "admin", "add_player", "player", Some(pid), Some(trimmed));
    tx.commit()?;

    Ok(PlayerView {
        id: pid,
        tournament_id,
        name: trimmed.to_string(),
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
            withdrawn: r.get::<_, i64>(10)? != 0,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn remove_player_impl(conn: &mut Connection, player_id: i64) -> Result<(), DbError> {
    let tid: i64 = conn
        .query_row(
            "SELECT tournament_id FROM players WHERE id = ?1",
            params![player_id],
            |r| r.get(0),
        )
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

pub fn withdraw_player_impl(conn: &mut Connection, player_id: i64) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    let affected = tx.execute(
        "UPDATE players SET withdrawn = 1 WHERE id = ?1",
        params![player_id],
    )?;
    if affected == 0 {
        return Err(DbError::NotFound);
    }
    let team_ids: Vec<i64> = {
        let mut s = tx.prepare("SELECT team_id FROM team_members WHERE player_id = ?1")?;
        s.query_map(params![player_id], |r| r.get(0))?
            .collect::<Result<Vec<_>, _>>()?
    };
    for team_id in team_ids {
        let active_left: i64 = tx.query_row(
            "SELECT COUNT(*) FROM team_members tm
             JOIN players p ON p.id = tm.player_id
             WHERE tm.team_id = ?1 AND p.withdrawn = 0",
            params![team_id],
            |r| r.get(0),
        )?;
        if active_left == 0 {
            tx.execute("UPDATE teams SET withdrawn = 1 WHERE id = ?1", params![team_id])?;
        }
    }
    audit(&tx, "admin", "withdraw_player", "player", Some(player_id), None);
    tx.commit()?;
    Ok(())
}

pub fn set_player_pot_impl(conn: &Connection, player_id: i64, pot: u32) -> Result<(), DbError> {
    let affected = conn.execute(
        "UPDATE players SET pot = ?1 WHERE id = ?2",
        params![pot, player_id],
    )?;
    if affected == 0 {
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
    conn: &Connection,
    player_id: i64,
    pref_type: &str,
    target_id: i64,
) -> Result<(), DbError> {
    if player_id == target_id {
        return Err(DbError::Validation("Um jogador não pode ter preferência consigo próprio.".into()));
    }
    if !matches!(pref_type, "must_play_with" | "must_not_play_with") {
        return Err(DbError::Validation(format!("Tipo de preferência inválido: {}", pref_type)));
    }
    let opposite = if pref_type == "must_play_with" {
        "must_not_play_with"
    } else {
        "must_play_with"
    };
    conn.execute(
        "DELETE FROM player_draw_prefs WHERE (player_id = ?1 AND target_id = ?2 AND pref_type = ?3)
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
    conn: &Connection,
    player_id: i64,
    pref_type: &str,
    target_id: i64,
) -> Result<(), DbError> {
    conn.execute(
        "DELETE FROM player_draw_prefs WHERE (player_id = ?1 AND pref_type = ?2 AND target_id = ?3)
         OR (player_id = ?3 AND pref_type = ?2 AND target_id = ?1)",
        params![player_id, pref_type, target_id],
    )?;
    Ok(())
}

fn build_team_view(conn: &Connection, meta: &TournamentMeta, team_id: i64) -> Result<TeamView, DbError> {
    let row: Option<(Option<String>, i64, Option<i64>, Option<u32>, u32, u32, u32, u32, u32, i32, i64)> = conn
        .query_row(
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
    let (name, player_a_id, player_b_id, round_formed, wins, losses, draws, pf, pa, pen, withdrawn) =
        row.ok_or(DbError::NotFound)?;

    let mut s = conn.prepare(
        "SELECT tm.player_id, p.name, tm.slot, p.withdrawn
         FROM team_members tm
         JOIN players p ON p.id = tm.player_id
         WHERE tm.team_id = ?1 ORDER BY tm.slot ASC, p.id ASC",
    )?;
    let members: Vec<TeamMemberView> = s
        .query_map(params![team_id], |r| {
            Ok(TeamMemberView {
                player_id: r.get(0)?,
                name: r.get(1)?,
                slot: r.get(2)?,
                withdrawn: r.get::<_, i64>(3)? != 0,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let display_name = team_display_name(conn, team_id)?;
    Ok(TeamView {
        id: team_id,
        tournament_id: meta.id,
        name,
        display_name,
        player_a_id,
        player_b_id,
        members,
        round_formed,
        wins,
        losses,
        draws,
        points_for: pf,
        points_against: pa,
        points: meta.scoring.points(wins, draws, losses),
        penalty_points: pen,
        withdrawn: withdrawn != 0,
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
            "Cada equipa precisa de exatamente {} jogador(es).",
            meta.team_size
        )));
    }

    let mut unique_check = HashSet::new();
    for n in &clean_names {
        if !unique_check.insert(n.to_lowercase()) {
            return Err(DbError::Validation(format!(
                "O jogador '{}' aparece duplicado na mesma equipa.",
                n
            )));
        }
    }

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
        let pid = match existing {
            Some(id) => {
                let already_in_team: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM team_members tm JOIN teams t ON t.id = tm.team_id
                     WHERE t.tournament_id = ?1 AND t.withdrawn = 0 AND t.round_formed IS NULL AND tm.player_id = ?2)",
                    params![tournament_id, id],
                    |r| r.get(0),
                )?;
                if already_in_team {
                    return Err(DbError::Validation(format!(
                        "O jogador '{}' já está inscrito noutra equipa.",
                        pname
                    )));
                }
                id
            }
            None => {
                tx.execute(
                    "INSERT INTO players (tournament_id, name) VALUES (?1, ?2)",
                    params![tournament_id, pname],
                )?;
                tx.last_insert_rowid()
            }
        };
        member_ids.push(pid);
    }

    let clean_label = team_name
        .as_deref()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let team_id = insert_team_with_members(&tx, tournament_id, clean_label, &member_ids, None)?;
    audit(
        &tx,
        "admin",
        "add_team",
        "team",
        Some(team_id),
        Some(&clean_names.join(" & ")),
    );
    tx.commit()?;

    build_team_view(conn, &meta, team_id)
}

pub fn update_team_impl(
    conn: &mut Connection,
    team_id: i64,
    name: Option<String>,
    player_names: Option<Vec<String>>,
) -> Result<TeamView, DbError> {
    let tid: i64 = conn
        .query_row(
            "SELECT tournament_id FROM teams WHERE id = ?1",
            params![team_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(DbError::NotFound)?;
    let meta = load_tournament_meta(conn, tid)?;

    let tx = conn.transaction()?;
    if let Some(ref raw_name) = name {
        let trimmed = raw_name.trim();
        let val: Option<&str> = if trimmed.is_empty() { None } else { Some(trimmed) };
        tx.execute("UPDATE teams SET name = ?1 WHERE id = ?2", params![val, team_id])?;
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
        for (pid, new_pname) in members.iter().zip(clean.iter()) {
            tx.execute(
                "UPDATE players SET name = ?1 WHERE id = ?2",
                params![new_pname, pid],
            )?;
        }
    }
    audit(&tx, "admin", "update_team", "team", Some(team_id), None);
    tx.commit()?;

    build_team_view(conn, &meta, team_id)
}

pub fn list_teams_impl(conn: &Connection, tournament_id: i64) -> Result<Vec<TeamView>, DbError> {
    let meta = load_tournament_meta(conn, tournament_id)?;
    let ids: Vec<i64> = {
        let mut s = conn.prepare(
            "SELECT id FROM teams WHERE tournament_id = ?1 ORDER BY round_formed ASC NULLS FIRST, withdrawn ASC, id ASC",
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
        .query_row(
            "SELECT tournament_id FROM teams WHERE id = ?1",
            params![team_id],
            |r| r.get(0),
        )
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
        let used_elsewhere: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM team_members WHERE player_id = ?1)",
            params![pid],
            |r| r.get(0),
        )?;
        if !used_elsewhere {
            tx.execute("DELETE FROM players WHERE id = ?1", params![pid])?;
        }
    }
    audit(&tx, "admin", "remove_team", "team", Some(team_id), None);
    tx.commit()?;
    Ok(())
}

pub fn withdraw_team_impl(conn: &mut Connection, team_id: i64) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    let affected = tx.execute(
        "UPDATE teams SET withdrawn = 1 WHERE id = ?1",
        params![team_id],
    )?;
    if affected == 0 {
        return Err(DbError::NotFound);
    }
    tx.execute(
        "UPDATE players SET withdrawn = 1 WHERE id IN (SELECT player_id FROM team_members WHERE team_id = ?1)",
        params![team_id],
    )?;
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
    let trimmed = new_player_name.trim();
    if trimmed.is_empty() {
        return Err(DbError::Validation("O nome do substituto não pode estar vazio.".into()));
    }
    let tid: i64 = conn
        .query_row(
            "SELECT tournament_id FROM teams WHERE id = ?1",
            params![team_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(DbError::NotFound)?;
    let meta = load_tournament_meta(conn, tid)?;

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
        tx.execute(
            "UPDATE teams SET player_a_id = ?1 WHERE id = ?2",
            params![new_pid, team_id],
        )?;
    } else if slot == 2 {
        tx.execute(
            "UPDATE teams SET player_b_id = ?1 WHERE id = ?2",
            params![new_pid, team_id],
        )?;
    }
    tx.execute(
        "UPDATE players SET withdrawn = 1 WHERE id = ?1",
        params![old_player_id],
    )?;
    audit(
        &tx,
        "admin",
        "substitute_player",
        "team",
        Some(team_id),
        Some(&format!("{} -> {}", old_player_id, trimmed)),
    );
    tx.commit()?;

    build_team_view(conn, &meta, team_id)
}

pub fn apply_penalty_impl(
    conn: &mut Connection,
    input: ApplyPenaltyInput,
) -> Result<(), DbError> {
    let ts = now_secs()?;
    let tx = conn.transaction()?;
    match input.target_type.as_str() {
        "team" => {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM teams WHERE id = ?1 AND tournament_id = ?2)",
                params![input.target_id, input.tournament_id],
                |r| r.get(0),
            )?;
            if !exists {
                return Err(DbError::NotFound);
            }
            tx.execute(
                "INSERT INTO penalties (tournament_id, target_type, target_id, points, reason, created_at)
                 VALUES (?1, 'team', ?2, ?3, ?4, ?5)",
                params![input.tournament_id, input.target_id, input.points, input.reason, ts],
            )?;
            tx.execute(
                "UPDATE teams SET penalty_points = COALESCE(
                    (SELECT SUM(points) FROM penalties WHERE tournament_id = ?1 AND target_type = 'team' AND target_id = ?2),
                    0
                 ) WHERE id = ?2 AND tournament_id = ?1",
                params![input.tournament_id, input.target_id],
            )?;
        }
        "player" => {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM players WHERE id = ?1 AND tournament_id = ?2)",
                params![input.target_id, input.tournament_id],
                |r| r.get(0),
            )?;
            if !exists {
                return Err(DbError::NotFound);
            }
            tx.execute(
                "INSERT INTO penalties (tournament_id, target_type, target_id, points, reason, created_at)
                 VALUES (?1, 'player', ?2, ?3, ?4, ?5)",
                params![input.tournament_id, input.target_id, input.points, input.reason, ts],
            )?;
            tx.execute(
                "UPDATE players SET penalty_points = COALESCE(
                    (SELECT SUM(points) FROM penalties WHERE tournament_id = ?1 AND target_type = 'player' AND target_id = ?2),
                    0
                 ) WHERE id = ?2 AND tournament_id = ?1",
                params![input.tournament_id, input.target_id],
            )?;
        }
        other => {
            return Err(DbError::Validation(format!(
                "Alvo de penalização inválido: {}",
                other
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
// TOURNAMENT START, ROUNDS & MULTI-STAGE ADVANCEMENT
// ═══════════════════════════════════════════════════════════════════════════

fn order_team_ids_for_draw(
    teams: &[Team],
    order: DrawOrder,
    seed: u64,
) -> Vec<i64> {
    let mut list = teams.to_vec();
    match order {
        DrawOrder::Shuffle => {
            let mut ids: Vec<i64> = list.iter().map(|t| t.id).collect();
            shuffle(&mut ids, seed);
            ids
        }
        DrawOrder::Seeded => {
            list.sort_by(|a, b| {
                (b.wins as i64 - b.penalty_points as i64)
                    .cmp(&(a.wins as i64 - a.penalty_points as i64))
                    .then_with(|| a.id.cmp(&b.id))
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
    let round_seed = meta.seed.wrapping_add(round as u64 * 1013);
    match meta.behavior.draw_order {
        DrawOrder::Pots if round == 1 => {
            let groups = group_people_pots(players, size, round_seed);
            let used: HashSet<i64> = groups.iter().flatten().copied().collect();
            let loose: Vec<i64> = players
                .iter()
                .map(|p| p.id)
                .filter(|id| !used.contains(id))
                .collect();
            Ok((groups, loose))
        }
        DrawOrder::Arrival if round == 1 => {
            let mut ids: Vec<i64> = players.iter().map(|p| p.id).collect();
            let mut groups = Vec::new();
            while ids.len() >= size {
                groups.push(ids.drain(..size).collect());
            }
            Ok((groups, ids))
        }
        DrawOrder::Seeded if round == 1 => {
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
            Ok((groups, ids))
        }
        _ => {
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
    }
}

pub fn start_tournament_impl(conn: &mut Connection, id: i64) -> Result<TournamentView, DbError> {
    let meta = load_tournament_meta(conn, id)?;
    if meta.status != "registration" {
        return Err(DbError::Validation("O torneio já foi iniciado.".into()));
    }

    let tx = conn.transaction()?;
    let cooldown = meta.behavior.effective_cooldown();

    match meta.mode.as_str() {
        "fixed_pairs" => {
            let teams = load_active_teams(&tx, id)?;
            if teams.len() < 2 {
                return Err(DbError::Validation(
                    "Precisas de pelo menos 2 equipas inscritas para iniciar.".into(),
                ));
            }
            let (pairs, bye) = match meta.behavior.pairing {
                Pairing::Random => pair_random(&teams, meta.seed.wrapping_add(1)),
                _ => pair_by_level_opts(&teams, &HashMap::new(), 1, cooldown),
            };
            for (ta, tb) in pairs {
                tx.execute(
                    "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage)
                     VALUES (?1, 1, 0, ?2, ?3, 'pending', 'main')",
                    params![id, ta, tb],
                )?;
            }
            if let Some(bye_team) = bye {
                insert_bye_match(&tx, id, 1, bye_team, meta.behavior.bye_grants_win, "main", None)?;
            }
        }
        "random_once" => {
            let players = load_players(&tx, id)?;
            let min_needed = (meta.team_size as usize) * 2;
            if players.len() < min_needed {
                return Err(DbError::Validation(format!(
                    "Precisas de pelo menos {} jogadores inscritos para iniciar.",
                    min_needed
                )));
            }
            let (groups, _loose) =
                form_individual_groups(&tx, &meta, &players, 1, &HashSet::new())?;
            let mut formed_teams = Vec::new();
            for g in &groups {
                let tid = insert_team_with_members(&tx, id, None, g, None)?;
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
            let (pairs, bye) = match meta.behavior.pairing {
                Pairing::Random => pair_random(&formed_teams, meta.seed.wrapping_add(1)),
                _ => pair_by_level_opts(&formed_teams, &HashMap::new(), 1, cooldown),
            };
            for (ta, tb) in pairs {
                tx.execute(
                    "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage)
                     VALUES (?1, 1, 0, ?2, ?3, 'pending', 'main')",
                    params![id, ta, tb],
                )?;
            }
            if let Some(bye_team) = bye {
                insert_bye_match(&tx, id, 1, bye_team, meta.behavior.bye_grants_win, "main", None)?;
            }
        }
        "rotating" => {
            let players = load_players(&tx, id)?;
            let min_needed = (meta.team_size as usize) * 2;
            if players.len() < min_needed {
                return Err(DbError::Validation(format!(
                    "Precisas de pelo menos {} jogadores inscritos para iniciar.",
                    min_needed
                )));
            }
            schedule_rotating_round(&tx, &meta, &players, 1)?;
        }
        "knockout" => {
            let teams = load_active_teams(&tx, id)?;
            if teams.len() < 2 {
                return Err(DbError::Validation(
                    "Precisas de pelo menos 2 equipas inscritas para iniciar.".into(),
                ));
            }
            let ordered_ids =
                order_team_ids_for_draw(&teams, meta.behavior.draw_order, meta.seed);
            let bracket = generate_bracket(&ordered_ids);
            let ts = now_secs()?;
            for bm in &bracket {
                tx.execute(
                    "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status, score_a, score_b, result_type, finished_at, stage)
                     VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'main')",
                    params![
                        id,
                        bm.round,
                        bm.position,
                        bm.team_a_id.unwrap_or(0),
                        bm.team_b_id,
                        if bm.winner_id.is_some() { "finished" } else { "pending" },
                        if bm.winner_id.is_some() && bm.winner_id == bm.team_a_id { Some(1) } else { None },
                        if bm.winner_id.is_some() && bm.winner_id == bm.team_b_id { Some(1) } else { None },
                        if bm.winner_id.is_some() { Some("bye") } else { None },
                        if bm.winner_id.is_some() { Some(ts) } else { None },
                    ],
                )?;
            }

            let bsize = ordered_ids.len().next_power_of_two();
            let max_r = bracket_rounds(ordered_ids.len());
            for r in 2..=max_r {
                for pos in 0..bracket_slots(bsize, r) {
                    tx.execute(
                        "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status, stage)
                         VALUES (?1, ?2, ?3, 0, 0, NULL, 'draft', 'main')",
                        params![id, r, pos as u32],
                    )?;
                }
            }

            let bye_matches: Vec<(i64, i64)> = {
                let mut s = tx.prepare(
                    "SELECT id, COALESCE(NULLIF(team_a_id, 0), team_b_id)
                     FROM matches WHERE tournament_id = ?1 AND round = 1 AND result_type = 'bye'",
                )?;
                s.query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<Vec<_>, _>>()?
            };
            for (mid, winner_tid) in bye_matches {
                propagate_bracket_winner(&tx, id, mid, winner_tid)?;
            }
            promote_ready_bracket_round(&tx, id, 2)?;
        }
        "league" => {
            let teams = load_active_teams(&tx, id)?;
            if teams.len() < 2 {
                return Err(DbError::Validation(
                    "Precisas de pelo menos 2 equipas inscritas para iniciar.".into(),
                ));
            }
            let ordered_ids =
                order_team_ids_for_draw(&teams, meta.behavior.draw_order, meta.seed);
            let schedule = generate_round_robin(&ordered_ids, meta.turns);
            for (round, ta, tb_opt) in schedule {
                match tb_opt {
                    Some(tb) => {
                        let st = if round == 1 { "pending" } else { "draft" };
                        tx.execute(
                            "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage)
                             VALUES (?1, ?2, 0, ?3, ?4, ?5, 'main')",
                            params![id, round, ta, tb, st],
                        )?;
                    }
                    None => {
                        if round == 1 {
                            insert_bye_match(
                                &tx,
                                id,
                                round,
                                ta,
                                meta.behavior.bye_grants_win,
                                "main",
                                None,
                            )?;
                        } else {
                            tx.execute(
                                "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, result_type, status, stage)
                                 VALUES (?1, ?2, 0, ?3, NULL, 'bye', 'draft', 'main')",
                                params![id, round, ta],
                            )?;
                        }
                    }
                }
            }
        }
        other => {
            return Err(DbError::Validation(format!("Modo não suportado: {}", other)));
        }
    }

    tx.execute(
        "UPDATE tournaments SET status = 'running' WHERE id = ?1",
        params![id],
    )?;
    audit(&tx, "admin", "start", "tournament", Some(id), None);
    tx.commit()?;

    get_tournament_impl(conn, id)
}

fn schedule_rotating_round(
    tx: &rusqlite::Transaction,
    meta: &TournamentMeta,
    players: &[Player],
    round: u32,
) -> Result<(), DbError> {
    let cooldown = meta.behavior.effective_cooldown();
    if meta.team_size == 2 && matches!(meta.behavior.pairing, Pairing::Mexicano | Pairing::Americano) {
        let (matchups, bye_players) = if meta.behavior.pairing == Pairing::Mexicano {
            generate_mexicano_round(players)
        } else {
            generate_americano_round(players, meta.seed.wrapping_add(round as u64 * 7919))
        };
        for ((a1, a2), (b1, b2)) in matchups {
            let ta = insert_team_with_members(tx, meta.id, None, &[a1, a2], Some(round))?;
            let tb = insert_team_with_members(tx, meta.id, None, &[b1, b2], Some(round))?;
            tx.execute(
                "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage)
                 VALUES (?1, ?2, 0, ?3, ?4, 'pending', 'main')",
                params![meta.id, round, ta, tb],
            )?;
        }
        if !bye_players.is_empty() {
            let bye_tid = insert_team_with_members(tx, meta.id, None, &bye_players, Some(round))?;
            insert_bye_match(
                tx,
                meta.id,
                round,
                bye_tid,
                meta.behavior.bye_grants_win,
                "main",
                None,
            )?;
        }
        return Ok(());
    }

    let avoid_partners = if meta.behavior.repeat_partners {
        HashSet::new()
    } else {
        load_partner_history(tx, meta.id)?
    };
    let (groups, loose_players) =
        form_individual_groups(tx, meta, players, round, &avoid_partners)?;

    let wins_map: HashMap<i64, u32> = players
        .iter()
        .map(|p| (p.id, (p.wins as i64 - p.penalty_points as i64).max(0) as u32))
        .collect();
    let opp_history = load_player_opponent_history(tx, meta.id)?;
    let by_level = meta.behavior.pairing != Pairing::Random;

    let (group_pairs, bye_group) = pair_groups_opts(
        &groups,
        &wins_map,
        &opp_history,
        round,
        cooldown,
        by_level,
        meta.seed.wrapping_add(round as u64 * 3571),
    );

    for (ga, gb) in group_pairs {
        let ta = insert_team_with_members(tx, meta.id, None, &ga, Some(round))?;
        let tb = insert_team_with_members(tx, meta.id, None, &gb, Some(round))?;
        tx.execute(
            "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage)
             VALUES (?1, ?2, 0, ?3, ?4, 'pending', 'main')",
            params![meta.id, round, ta, tb],
        )?;
    }

    let mut all_bye_players = bye_group.unwrap_or_default();
    all_bye_players.extend(loose_players);
    if !all_bye_players.is_empty() {
        let bye_tid = insert_team_with_members(tx, meta.id, None, &all_bye_players, Some(round))?;
        insert_bye_match(
            tx,
            meta.id,
            round,
            bye_tid,
            meta.behavior.bye_grants_win,
            "main",
            None,
        )?;
    }
    Ok(())
}

fn promote_ready_bracket_round(
    tx: &rusqlite::Transaction,
    tournament_id: i64,
    round: u32,
) -> Result<(), DbError> {
    let ts = now_secs()?;
    let rows: Vec<(i64, i64, Option<i64>)> = {
        let mut s = tx.prepare(
            "SELECT id, team_a_id, team_b_id FROM matches
             WHERE tournament_id = ?1 AND round = ?2 AND status = 'draft'",
        )?;
        s.query_map(params![tournament_id, round], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?
        .collect::<Result<Vec<_>, _>>()?
    };
    for (mid, ta, tb_opt) in rows {
        match (ta > 0, tb_opt.unwrap_or(0) > 0) {
            (true, true) => {
                tx.execute(
                    "UPDATE matches SET status = 'pending' WHERE id = ?1",
                    params![mid],
                )?;
            }
            (true, false) => {
                tx.execute(
                    "UPDATE matches SET status = 'finished', score_a = 1, score_b = 0, result_type = 'bye', finished_at = ?1 WHERE id = ?2",
                    params![ts, mid],
                )?;
                propagate_bracket_winner(tx, tournament_id, mid, ta)?;
            }
            (false, true) => {
                let tb = tb_opt.unwrap();
                tx.execute(
                    "UPDATE matches SET status = 'finished', score_a = 0, score_b = 1, result_type = 'bye', finished_at = ?1 WHERE id = ?2",
                    params![ts, mid],
                )?;
                propagate_bracket_winner(tx, tournament_id, mid, tb)?;
            }
            (false, false) => {}
        }
    }
    Ok(())
}

pub fn next_round_impl(conn: &mut Connection, id: i64) -> Result<TournamentView, DbError> {
    let meta = load_tournament_meta(conn, id)?;
    if meta.status != "running" {
        return Err(DbError::Validation("O torneio não está em execução.".into()));
    }

    let current_round: u32 = conn.query_row(
        "SELECT COALESCE(MAX(CASE WHEN status != 'draft' THEN round ELSE 0 END), 0)
         FROM matches WHERE tournament_id = ?1",
        params![id],
        |r| r.get(0),
    )?;
    let open_in_round: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND round = ?2 AND status != 'finished')",
        params![id, current_round],
        |r| r.get(0),
    )?;
    if open_in_round {
        return Err(DbError::Validation(format!(
            "Ainda há jogos por terminar na ronda {}.",
            current_round
        )));
    }

    let tx = conn.transaction()?;
    let next_r = current_round + 1;
    let cooldown = meta.behavior.effective_cooldown();

    match meta.mode.as_str() {
        "knockout" => {
            let has_next: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND round = ?2)",
                params![id, next_r],
                |r| r.get(0),
            )?;
            if !has_next {
                let ts = now_secs()?;
                tx.execute(
                    "UPDATE tournaments SET status = 'finished', finished_at = ?1 WHERE id = ?2",
                    params![ts, id],
                )?;
            } else {
                promote_ready_bracket_round(&tx, id, next_r)?;
            }
        }
        "league" => {
            let has_next: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND round = ?2)",
                params![id, next_r],
                |r| r.get(0),
            )?;
            if !has_next {
                let ts = now_secs()?;
                tx.execute(
                    "UPDATE tournaments SET status = 'finished', finished_at = ?1 WHERE id = ?2",
                    params![ts, id],
                )?;
            } else {
                tx.execute(
                    "UPDATE matches SET status = 'pending'
                     WHERE tournament_id = ?1 AND round = ?2 AND status = 'draft' AND result_type IS NULL",
                    params![id, next_r],
                )?;
                let bye_teams: Vec<(i64, i64)> = {
                    let mut s = tx.prepare(
                        "SELECT id, team_a_id FROM matches
                         WHERE tournament_id = ?1 AND round = ?2 AND status = 'draft' AND result_type = 'bye'",
                    )?;
                    s.query_map(params![id, next_r], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<Result<Vec<_>, _>>()?
                };
                let ts = now_secs()?;
                for (mid, tid) in bye_teams {
                    tx.execute(
                        "UPDATE matches SET status = 'finished', score_a = ?1, score_b = 0, finished_at = ?2 WHERE id = ?3",
                        params![
                            if meta.behavior.bye_grants_win { 1 } else { 0 },
                            ts,
                            mid
                        ],
                    )?;
                    if meta.behavior.bye_grants_win {
                        apply_team_stat_delta(&tx, tid, 1, 0, 0, 0, 0)?;
                    }
                }
            }
        }
        "fixed_pairs" | "random_once" => {
            let teams = load_active_teams(&tx, id)?;
            if teams.len() < 2 {
                return Err(DbError::Validation(
                    "Não há equipas ativas suficientes para nova ronda.".into(),
                ));
            }
            let history = load_opponent_history(&tx, id)?;
            let (pairs, bye) = match meta.behavior.pairing {
                Pairing::Random => pair_random(&teams, meta.seed.wrapping_add(next_r as u64 * 4099)),
                _ => pair_by_level_opts(&teams, &history, next_r, cooldown),
            };
            for (ta, tb) in pairs {
                tx.execute(
                    "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage)
                     VALUES (?1, ?2, 0, ?3, ?4, 'pending', 'main')",
                    params![id, next_r, ta, tb],
                )?;
            }
            if let Some(bye_team) = bye {
                insert_bye_match(
                    &tx,
                    id,
                    next_r,
                    bye_team,
                    meta.behavior.bye_grants_win,
                    "main",
                    None,
                )?;
            }
        }
        "rotating" => {
            let players = load_players(&tx, id)?;
            let min_needed = (meta.team_size as usize) * 2;
            if players.len() < min_needed {
                return Err(DbError::Validation(format!(
                    "Precisas de pelo menos {} jogadores ativos para nova ronda.",
                    min_needed
                )));
            }
            schedule_rotating_round(&tx, &meta, &players, next_r)?;
        }
        other => {
            return Err(DbError::Validation(format!("Modo inválido: {}", other)));
        }
    }

    audit(
        &tx,
        "admin",
        "next_round",
        "tournament",
        Some(id),
        Some(&format!("round={}", next_r)),
    );
    tx.commit()?;

    get_tournament_impl(conn, id)
}

pub fn promote_to_knockout_impl(
    conn: &mut Connection,
    input: PromoteToKnockoutInput,
) -> Result<Vec<i64>, DbError> {
    promote_to_knockout(
        conn,
        input.tournament_id,
        input.top_per_group,
        &input.tiebreakers,
    )
}

// ═══════════════════════════════════════════════════════════════════════════
// PHASE 6: MULTI-STAGE PIPELINE
// ═══════════════════════════════════════════════════════════════════════════

pub fn set_tournament_pipeline_impl(
    conn: &mut Connection,
    tournament_id: i64,
    stages: Vec<StageConfig>,
    priority_rules: Vec<PriorityCriterion>,
) -> Result<(), DbError> {
    let meta = load_tournament_meta(conn, tournament_id)?;
    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM tournament_stages WHERE tournament_id = ?1",
        params![tournament_id],
    )?;

    for (idx, st) in stages.iter().enumerate() {
        let tf_json = serde_json::to_string(&st.team_formation)
            .map_err(|e| DbError::Internal(e.to_string()))?;
        let adv_json = serde_json::to_string(&st.advancement)
            .map_err(|e| DbError::Internal(e.to_string()))?;
        let sc_json = st
            .scoring_override
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| DbError::Internal(e.to_string()))?;
        let pol_json = serde_json::to_string(&st.scheduling)
            .map_err(|e| DbError::Internal(e.to_string()))?;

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
                tf_json,
                adv_json,
                sc_json,
                pol_json,
                st.match_priority,
            ],
        )?;
    }

    let mut cfg_obj = meta
        .raw_config
        .as_object()
        .cloned()
        .unwrap_or_default();
    cfg_obj.insert("priority_rules".into(), serde_json::json!(priority_rules));
    tx.execute(
        "UPDATE tournaments SET config_json = ?1 WHERE id = ?2",
        params![serde_json::Value::Object(cfg_obj).to_string(), tournament_id],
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
    let priority_rules: Vec<PriorityCriterion> = meta
        .raw_config
        .get("priority_rules")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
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
            format: TournamentMode::from_str(&fmt_str).unwrap_or(TournamentMode::FixedPairs),
            team_size: r.get(5)?,
            team_formation: serde_json::from_str(&tf_str).unwrap_or(TeamFormationRule::Manual),
            advancement: serde_json::from_str(&adv_str).unwrap_or(AdvancementRule::None),
            scoring_override: sc_str.and_then(|x| serde_json::from_str(&x).ok()),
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
    fallback_count: usize,
    fallback_tb: &[Tiebreaker],
) -> Result<Vec<i64>, DbError> {
    let ctx = build_team_tiebreak_ctx(conn, tournament_id)?;
    let mut teams: Vec<(i64, u32, u32, u32, u32, u32, i32)> = {
        let mut s = conn.prepare(
            "SELECT id, wins, draws, losses, points_for, points_against, penalty_points
             FROM teams WHERE tournament_id = ?1 AND withdrawn = 0 AND round_formed IS NULL ORDER BY id ASC",
        )?;
        s.query_map(params![tournament_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?
    };

    match advancement {
        AdvancementRule::TopN { count, tiebreakers } => {
            let tb = if tiebreakers.is_empty() { fallback_tb } else { tiebreakers.as_slice() };
            sort_by_tiebreakers_with_ctx(&mut teams, tb, &ctx, |t| (t.0, t.1, t.2, t.3, t.4, t.5, t.6));
            Ok(teams.into_iter().take(*count as usize).map(|t| t.0).collect())
        }
        AdvancementRule::TopNPerGroup {
            groups,
            per_group,
            tiebreakers,
        } => {
            let g_count = (*groups as usize).max(1);
            let tb = if tiebreakers.is_empty() { fallback_tb } else { tiebreakers.as_slice() };
            let mut buckets: Vec<Vec<(i64, u32, u32, u32, u32, u32, i32)>> = vec![Vec::new(); g_count];
            for (idx, team) in teams.into_iter().enumerate() {
                buckets[idx % g_count].push(team);
            }
            let mut selected = Vec::new();
            for bucket in &mut buckets {
                sort_by_tiebreakers_with_ctx(bucket, tb, &ctx, |t| {
                    (t.0, t.1, t.2, t.3, t.4, t.5, t.6)
                });
                selected.extend(
                    bucket
                        .iter()
                        .take(*per_group as usize)
                        .map(|t| t.0),
                );
            }
            Ok(selected)
        }
        AdvancementRule::WinningTeam => {
            sort_by_tiebreakers_with_ctx(&mut teams, fallback_tb, &ctx, |t| {
                (t.0, t.1, t.2, t.3, t.4, t.5, t.6)
            });
            Ok(teams.into_iter().take(1).map(|t| t.0).collect())
        }
        AdvancementRule::None => {
            sort_by_tiebreakers_with_ctx(&mut teams, fallback_tb, &ctx, |t| {
                (t.0, t.1, t.2, t.3, t.4, t.5, t.6)
            });
            Ok(teams.into_iter().take(fallback_count).map(|t| t.0).collect())
        }
    }
}

pub fn advance_stage_impl(
    conn: &mut Connection,
    tournament_id: i64,
    stage_index: usize,
) -> Result<Vec<i64>, DbError> {
    let pipeline = get_tournament_pipeline_impl(conn, tournament_id)?;
    let stage = pipeline
        .stages
        .iter()
        .find(|s| s.stage_index == stage_index)
        .ok_or(DbError::NotFound)?
        .clone();

    let prev_advancement = if stage_index > 0 {
        pipeline
            .stages
            .iter()
            .find(|s| s.stage_index == stage_index - 1)
            .map(|s| s.advancement.clone())
            .unwrap_or(AdvancementRule::None)
    } else {
        AdvancementRule::None
    };

    let selected_teams: Vec<i64> = match &stage.team_formation {
        TeamFormationRule::RegisterAll { .. } => {
            load_active_teams(conn, tournament_id)?
                .into_iter()
                .map(|t| t.id)
                .collect()
        }
        TeamFormationRule::PromoteTopN {
            count, tiebreakers, ..
        } => {
            let eff_adv = match &prev_advancement {
                AdvancementRule::TopNPerGroup { .. } => prev_advancement.clone(),
                _ => AdvancementRule::TopN {
                    count: *count,
                    tiebreakers: tiebreakers.clone(),
                },
            };
            select_advancing_teams(conn, tournament_id, &eff_adv, *count as usize, tiebreakers)?
        }
        TeamFormationRule::WinnersPlusFill {
            target_team_size,
            fill_from,
            ..
        } => {
            let mut base = select_advancing_teams(
                conn,
                tournament_id,
                &prev_advancement,
                2,
                &default_tiebreakers(),
            )?;
            let pool_players: Vec<i64> = match fill_from {
                FillPool::FreshRegistrations => {
                    let mut s = conn.prepare(
                        "SELECT id FROM players WHERE tournament_id = ?1 AND withdrawn = 0
                         AND id NOT IN (SELECT player_id FROM team_members)",
                    )?;
                    s.query_map(params![tournament_id], |r| r.get(0))?
                        .collect::<Result<Vec<_>, _>>()?
                }
                FillPool::AllEliminatedFrom { .. } | FillPool::TopEliminatedFrom { .. } => {
                    let base_set: HashSet<i64> = base.iter().copied().collect();
                    load_active_teams(conn, tournament_id)?
                        .into_iter()
                        .filter(|t| !base_set.contains(&t.id))
                        .map(|t| t.player_a_id)
                        .collect()
                }
            };
            if *target_team_size > 1 && !pool_players.is_empty() {
                let mut pool_iter = pool_players.into_iter();
                let tx = conn.transaction()?;
                for tid in &mut base {
                    let mut members = load_team_member_ids(&tx, *tid)?;
                    while members.len() < *target_team_size as usize {
                        if let Some(pid) = pool_iter.next() {
                            members.push(pid);
                        } else {
                            break;
                        }
                    }
                    let new_tid = insert_team_with_members(&tx, tournament_id, None, &members, None)?;
                    *tid = new_tid;
                }
                tx.commit()?;
            }
            base
        }
        TeamFormationRule::ConsolationFromLosers { count, .. } => {
            let winners: HashSet<i64> = select_advancing_teams(
                conn,
                tournament_id,
                &prev_advancement,
                2,
                &default_tiebreakers(),
            )?
            .into_iter()
            .collect();
            let losers: Vec<i64> = load_active_teams(conn, tournament_id)?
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
            let mut s = conn.prepare(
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

    let tx = conn.transaction()?;
    let ts = now_secs()?;
    for &tid in &selected_teams {
        let members = load_team_member_ids(&tx, tid)?;
        for pid in members {
            tx.execute(
                "INSERT INTO stage_participants (stage_id, player_id, team_id, advanced_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![stage.id, pid, tid, ts],
            )?;
        }
    }

    match stage.format {
        TournamentMode::Knockout => {
            let bracket = generate_bracket(&selected_teams);
            for bm in &bracket {
                tx.execute(
                    "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status, score_a, score_b, result_type, finished_at, stage, stage_id)
                     VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        tournament_id,
                        bm.round,
                        bm.position,
                        bm.team_a_id.unwrap_or(0),
                        bm.team_b_id,
                        if bm.winner_id.is_some() { "finished" } else { "pending" },
                        if bm.winner_id.is_some() && bm.winner_id == bm.team_a_id { Some(1) } else { None },
                        if bm.winner_id.is_some() && bm.winner_id == bm.team_b_id { Some(1) } else { None },
                        if bm.winner_id.is_some() { Some("bye") } else { None },
                        if bm.winner_id.is_some() { Some(ts) } else { None },
                        stage.name,
                        stage.id,
                    ],
                )?;
            }
            let bsize = selected_teams.len().next_power_of_two();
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
                    "SELECT id, COALESCE(NULLIF(team_a_id, 0), team_b_id) FROM matches
                     WHERE tournament_id = ?1 AND stage_id = ?2 AND round = 1 AND result_type = 'bye'",
                )?;
                s.query_map(params![tournament_id, stage.id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<Vec<_>, _>>()?
            };
            for (mid, w) in byes {
                propagate_bracket_winner(&tx, tournament_id, mid, w)?;
            }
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
                            stage.id,
                        ],
                    )?;
                }
            }
        }
        _ => {
            let teams: Vec<Team> = selected_teams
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
            let (pairs, bye) = pair_by_level_opts(&teams, &HashMap::new(), 1, None);
            for (ta, tb) in pairs {
                tx.execute(
                    "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, stage, stage_id)
                     VALUES (?1, 1, 0, ?2, ?3, 'pending', ?4, ?5)",
                    params![tournament_id, ta, tb, stage.name, stage.id],
                )?;
            }
            if let Some(bt) = bye {
                insert_bye_match(&tx, tournament_id, 1, bt, true, &stage.name, Some(stage.id))?;
            }
        }
    }

    tx.execute(
        "UPDATE tournament_stages SET status = 'running' WHERE id = ?1",
        params![stage.id],
    )?;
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
    evaluate_readiness(conn, team_id, stage_id, &policy, now_secs()?)
}

// ═══════════════════════════════════════════════════════════════════════════
// MATCHES, RESULTS & REVERTS
// ═══════════════════════════════════════════════════════════════════════════

pub fn list_matches_impl(conn: &Connection, tournament_id: i64) -> Result<Vec<MatchView>, DbError> {
    let mut s = conn.prepare(
        "SELECT m.id, m.tournament_id, m.round, m.table_no, m.table_id, t.name,
                m.bracket_position, m.team_a_id, m.team_b_id,
                m.score_a, m.score_b, m.result_type, m.status,
                m.started_at, m.finished_at, m.assigned_at, m.sets_json,
                m.stage, m.stage_id
         FROM matches m
         LEFT JOIN tables t ON t.id = m.table_id
         WHERE m.tournament_id = ?1
         ORDER BY m.round ASC, COALESCE(m.bracket_position, m.table_no, m.id) ASC, m.id ASC",
    )?;
    let raw_rows: Vec<_> = s
        .query_map(params![tournament_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, u32>(2)?,
                r.get::<_, u32>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<u32>>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<i64>>(8)?,
                r.get::<_, Option<u32>>(9)?,
                r.get::<_, Option<u32>>(10)?,
                r.get::<_, Option<String>>(11)?,
                r.get::<_, String>(12)?,
                r.get::<_, Option<i64>>(13)?,
                r.get::<_, Option<i64>>(14)?,
                r.get::<_, Option<i64>>(15)?,
                r.get::<_, Option<String>>(16)?,
                r.get::<_, String>(17)?,
                r.get::<_, Option<i64>>(18)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut out = Vec::with_capacity(raw_rows.len());
    for (
        id,
        tid,
        round,
        table_no,
        table_id,
        table_name,
        bracket_position,
        team_a_id,
        team_b_id,
        score_a,
        score_b,
        result_type,
        status,
        started_at,
        finished_at,
        assigned_at,
        sets_json,
        stage,
        stage_id,
    ) in raw_rows
    {
        let team_a_name = team_display_name(conn, team_a_id)?;
        let team_b_name = match team_b_id {
            Some(bid) if bid > 0 => team_display_name(conn, bid)?,
            None if result_type.as_deref() == Some("bye") => "BYE".into(),
            _ => "A definir".into(),
        };
        let sets: Vec<SetScore> = sets_json
            .as_deref()
            .and_then(|j| serde_json::from_str(j).ok())
            .unwrap_or_default();

        out.push(MatchView {
            id,
            tournament_id: tid,
            round,
            table_no,
            table_id,
            table_name,
            bracket_position,
            team_a_id,
            team_b_id,
            team_a_name,
            team_b_name,
            score_a,
            score_b,
            result_type,
            status,
            started_at,
            finished_at,
            assigned_at,
            sets,
            stage,
            stage_id,
        });
    }
    Ok(out)
}

pub fn register_result_impl(
    conn: &mut Connection,
    input: RegisterResultInput,
) -> Result<(), DbError> {
    let row: Option<(i64, i64, Option<i64>, String, String, Option<i64>)> = conn
        .query_row(
            "SELECT tournament_id, team_a_id, team_b_id, status, stage, stage_id
             FROM matches WHERE id = ?1",
            params![input.match_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            },
        )
        .optional()?;
    let (tid, team_a_id, team_b_opt, status, stage, stage_id) = row.ok_or(DbError::NotFound)?;
    if status == "finished" {
        return Err(DbError::Validation(
            "Este jogo já tem resultado registado. Reverte primeiro se quiseres alterar.".into(),
        ));
    }
    if status == "draft" {
        return Err(DbError::Validation(
            "Este jogo ainda não está ativo.".into(),
        ));
    }

    let meta = load_tournament_meta(conn, tid)?;
    let mut scoring = meta.scoring.clone();
    if let Some(sid) = stage_id {
        if let Some(Some(sc_str)) = conn
            .query_row(
                "SELECT scoring_override_json FROM tournament_stages WHERE id = ?1",
                params![sid],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
        {
            if let Ok(ov) = serde_json::from_str::<Scoring>(&sc_str) {
                scoring = ov;
            }
        }
    }

    let team_b_id = team_b_opt.unwrap_or(0);
    let size_a = load_team_member_ids(conn, team_a_id)?.len();
    let size_b = if team_b_id > 0 {
        load_team_member_ids(conn, team_b_id)?.len()
    } else {
        0
    };

    enum MatchOutcome {
        TeamA,
        TeamB,
        Draw,
    }

    let (score_a, score_b, sets_json, outcome): (u32, u32, Option<String>, MatchOutcome) =
        match input.result_type.as_str() {
            "wo_a" | "forfeit_b" => {
                if team_b_id <= 0 {
                    return Err(DbError::Validation(
                        "Falta o adversário para registar falta de comparência.".into(),
                    ));
                }
                let win_sc = if scoring.mode == crate::scoring::ScoreMode::Free {
                    input.score_a.unwrap_or(1)
                } else {
                    scoring.target
                };
                (win_sc, 0, None, MatchOutcome::TeamA)
            }
            "wo_b" | "forfeit_a" => {
                if team_b_id <= 0 {
                    return Err(DbError::Validation(
                        "Falta o adversário para registar falta de comparência.".into(),
                    ));
                }
                let win_sc = if scoring.mode == crate::scoring::ScoreMode::Free {
                    input.score_b.unwrap_or(1)
                } else {
                    scoring.target
                };
                (0, win_sc, None, MatchOutcome::TeamB)
            }
            "forfeit" => {
                if team_b_id <= 0 {
                    return Err(DbError::Validation(
                        "Falta o adversário para registar falta de comparência.".into(),
                    ));
                }
                let win_sc = if scoring.mode == crate::scoring::ScoreMode::Free {
                    input.score_a.or(input.score_b).unwrap_or(1)
                } else {
                    scoring.target
                };
                match input.winner.as_deref() {
                    Some("a") => (win_sc, 0, None, MatchOutcome::TeamA),
                    Some("b") => (0, win_sc, None, MatchOutcome::TeamB),
                    _ => {
                        return Err(DbError::Validation(
                            "Indica o vencedor da falta de comparência.".into(),
                        ));
                    }
                }
            }
            "soft_draw" => {
                if team_b_id <= 0 {
                    return Err(DbError::Validation("Jogo sem adversário definido.".into()));
                }
                if meta.mode == "knockout" || stage == "knockout" {
                    return Err(DbError::Validation(
                        "Soft Draw não é permitido em jogos a eliminar.".into(),
                    ));
                }
                if let Some(ref sets) = input.sets {
                    if !sets.is_empty() {
                        let mut sets_a = 0u32;
                        let mut sets_b = 0u32;
                        for s in sets {
                            if s.a > s.b {
                                sets_a += 1;
                            } else if s.b > s.a {
                                sets_b += 1;
                            }
                        }
                        if sets_a != sets_b {
                            return Err(DbError::Validation(
                                "Para fechar como Soft Draw, o total de sets tem de estar empatado."
                                    .into(),
                            ));
                        }
                        let j = serde_json::to_string(sets).ok();
                        (sets_a, sets_b, j, MatchOutcome::Draw)
                    } else {
                        let ra = input.score_a.unwrap_or(0);
                        let rb = input.score_b.unwrap_or(ra);
                        if ra != rb {
                            return Err(DbError::Validation(
                                "Para fechar como Soft Draw, as pontuações têm de estar empatadas."
                                    .into(),
                            ));
                        }
                        let sa = scoring.total(ra, size_a);
                        let sb = scoring.total(rb, size_b);
                        (sa, sb, None, MatchOutcome::Draw)
                    }
                } else {
                    let ra = input.score_a.unwrap_or(0);
                    let rb = input.score_b.unwrap_or(ra);
                    if ra != rb {
                        return Err(DbError::Validation(
                            "Para fechar como Soft Draw, as pontuações têm de estar empatadas."
                                .into(),
                        ));
                    }
                    let sa = scoring.total(ra, size_a);
                    let sb = scoring.total(rb, size_b);
                    (sa, sb, None, MatchOutcome::Draw)
                }
            }
            _ => {
                if team_b_id <= 0 {
                    return Err(DbError::Validation("Jogo sem adversário definido.".into()));
                }
                if let Some(ref sets) = input.sets {
                    if !sets.is_empty() {
                        let mut sets_a = 0u32;
                        let mut sets_b = 0u32;
                        for s in sets {
                            if s.a > s.b {
                                sets_a += 1;
                            } else if s.b > s.a {
                                sets_b += 1;
                            } else {
                                return Err(DbError::Validation(
                                    "Um set não pode terminar empatado.".into(),
                                ));
                            }
                        }
                        if sets_a == sets_b && !scoring.allow_draws {
                            return Err(DbError::Validation(
                                "O total de sets ganhos não pode ficar empatado.".into(),
                            ));
                        }
                        let j = serde_json::to_string(sets).ok();
                        let out = if sets_a > sets_b {
                            MatchOutcome::TeamA
                        } else if sets_b > sets_a {
                            MatchOutcome::TeamB
                        } else {
                            MatchOutcome::Draw
                        };
                        (sets_a, sets_b, j, out)
                    } else {
                        let ra = input.score_a.ok_or_else(|| {
                            DbError::Validation("Indica a pontuação da equipa A.".into())
                        })?;
                        let rb = input.score_b.ok_or_else(|| {
                            DbError::Validation("Indica a pontuação da equipa B.".into())
                        })?;
                        let (sa, sb) = scoring.resolve(ra, rb, size_a, size_b, &meta.mode)?;
                        let out = if sa > sb {
                            MatchOutcome::TeamA
                        } else if sb > sa {
                            MatchOutcome::TeamB
                        } else {
                            MatchOutcome::Draw
                        };
                        (sa, sb, None, out)
                    }
                } else {
                    let ra = input.score_a.ok_or_else(|| {
                        DbError::Validation("Indica a pontuação da equipa A.".into())
                    })?;
                    let rb = input.score_b.ok_or_else(|| {
                        DbError::Validation("Indica a pontuação da equipa B.".into())
                    })?;
                    let (sa, sb) = scoring.resolve(ra, rb, size_a, size_b, &meta.mode)?;
                    let out = if sa > sb {
                        MatchOutcome::TeamA
                    } else if sb > sa {
                        MatchOutcome::TeamB
                    } else {
                        MatchOutcome::Draw
                    };
                    (sa, sb, None, out)
                }
            }
        };

    let tx = conn.transaction()?;
    let ts = now_secs()?;
    tx.execute(
        "UPDATE matches SET
            score_a = ?1, score_b = ?2, result_type = ?3,
            status = 'finished', finished_at = ?4, sets_json = ?5
         WHERE id = ?6",
        params![
            score_a,
            score_b,
            input.result_type,
            ts,
            sets_json,
            input.match_id
        ],
    )?;

    match outcome {
        MatchOutcome::TeamA => {
            apply_team_stat_delta(&tx, team_a_id, 1, 0, 0, score_a as i64, score_b as i64)?;
            apply_team_stat_delta(&tx, team_b_id, 0, 1, 0, score_b as i64, score_a as i64)?;
        }
        MatchOutcome::TeamB => {
            apply_team_stat_delta(&tx, team_a_id, 0, 1, 0, score_a as i64, score_b as i64)?;
            apply_team_stat_delta(&tx, team_b_id, 1, 0, 0, score_b as i64, score_a as i64)?;
        }
        MatchOutcome::Draw => {
            apply_team_stat_delta(&tx, team_a_id, 0, 0, 1, score_a as i64, score_b as i64)?;
            apply_team_stat_delta(&tx, team_b_id, 0, 0, 1, score_b as i64, score_a as i64)?;
        }
    }

    if meta.mode == "knockout" || stage == "knockout" {
        let winner_tid = match outcome {
            MatchOutcome::TeamA => team_a_id,
            MatchOutcome::TeamB => team_b_id,
            MatchOutcome::Draw => {
                return Err(DbError::Validation(
                    "Jogos a eliminar não podem terminar empatados.".into(),
                ));
            }
        };
        propagate_bracket_winner(&tx, tid, input.match_id, winner_tid)?;
    }

    audit(
        &tx,
        "admin",
        "register_result",
        "match",
        Some(input.match_id),
        Some(&format!("{}-{}", score_a, score_b)),
    );
    check_victory_auto_finish(&tx, &meta)?;
    tx.commit()?;
    Ok(())
}

pub fn revert_result_impl(conn: &mut Connection, match_id: i64) -> Result<(), DbError> {
    let row: Option<(i64, u32, Option<u32>, i64, Option<i64>, Option<u32>, Option<u32>, Option<String>, String, String, Option<i64>)> = conn
        .query_row(
            "SELECT tournament_id, round, bracket_position, team_a_id, team_b_id,
                    score_a, score_b, result_type, status, stage, stage_id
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
    let (tid, round, bpos, team_a_id, team_b_opt, score_a_opt, score_b_opt, result_type, status, stage, stage_id) =
        row.ok_or(DbError::NotFound)?;

    if status != "finished" {
        return Err(DbError::Validation("Este jogo ainda não está terminado.".into()));
    }
    if result_type.as_deref() == Some("bye") {
        return Err(DbError::Validation("Não é possível reverter um bye automático.".into()));
    }

    let meta = load_tournament_meta(conn, tid)?;
    let max_round: u32 = conn.query_row(
        "SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1",
        params![tid],
        |r| r.get(0),
    )?;
    if round < max_round && !meta.behavior.revert_any_round && meta.mode != "league" {
        return Err(DbError::Validation(
            "Só podes reverter jogos da ronda atual (ativa 'Reverter qualquer ronda' nas regras para alterar anteriores).".into(),
        ));
    }

    let sa = score_a_opt.unwrap_or(0);
    let sb = score_b_opt.unwrap_or(0);
    let team_b_id = team_b_opt.unwrap_or(0);

    let tx = conn.transaction()?;

    if meta.mode == "knockout" || stage == "knockout" {
        if let Some(pos) = bpos {
            let next_m: Option<(i64, String)> = tx
                .query_row(
                    "SELECT id, status FROM matches
                     WHERE tournament_id = ?1 AND stage_id IS ?2 AND round = ?3 AND COALESCE(bracket_position, table_no) = ?4",
                    params![tid, stage_id, round + 1, pos / 2],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((next_id, next_status)) = next_m {
                if next_status == "finished" {
                    return Err(DbError::Validation(
                        "Reverte primeiro o jogo da eliminatória seguinte.".into(),
                    ));
                }
                let col = if pos % 2 == 0 { "team_a_id" } else { "team_b_id" };
                let val_sql = if pos % 2 == 0 { "0" } else { "NULL" };
                tx.execute(
                    &format!("UPDATE matches SET {} = {}, status = 'draft' WHERE id = ?1", col, val_sql),
                    params![next_id],
                )?;
            }
        }
    }

    match result_type.as_deref() {
        Some("wo_a") | Some("forfeit_b") => {
            apply_team_stat_delta(&tx, team_a_id, -1, 0, 0, -(sa as i64), -(sb as i64))?;
            apply_team_stat_delta(&tx, team_b_id, 0, -1, 0, -(sb as i64), -(sa as i64))?;
        }
        Some("wo_b") | Some("forfeit_a") => {
            apply_team_stat_delta(&tx, team_a_id, 0, -1, 0, -(sa as i64), -(sb as i64))?;
            apply_team_stat_delta(&tx, team_b_id, -1, 0, 0, -(sb as i64), -(sa as i64))?;
        }
        Some("soft_draw") => {
            apply_team_stat_delta(&tx, team_a_id, 0, 0, -1, -(sa as i64), -(sb as i64))?;
            apply_team_stat_delta(&tx, team_b_id, 0, 0, -1, -(sb as i64), -(sa as i64))?;
        }
        _ if sa > sb => {
            apply_team_stat_delta(&tx, team_a_id, -1, 0, 0, -(sa as i64), -(sb as i64))?;
            apply_team_stat_delta(&tx, team_b_id, 0, -1, 0, -(sb as i64), -(sa as i64))?;
        }
        _ if sb > sa => {
            apply_team_stat_delta(&tx, team_a_id, 0, -1, 0, -(sa as i64), -(sb as i64))?;
            apply_team_stat_delta(&tx, team_b_id, -1, 0, 0, -(sb as i64), -(sa as i64))?;
        }
        _ => {
            apply_team_stat_delta(&tx, team_a_id, 0, 0, -1, -(sa as i64), -(sb as i64))?;
            apply_team_stat_delta(&tx, team_b_id, 0, 0, -1, -(sb as i64), -(sa as i64))?;
        }
    }

    tx.execute(
        "UPDATE matches SET score_a = NULL, score_b = NULL, result_type = NULL,
            status = 'pending', finished_at = NULL, sets_json = NULL
         WHERE id = ?1",
        params![match_id],
    )?;

    if meta.status == "finished" {
        tx.execute(
            "UPDATE tournaments SET status = 'running', finished_at = NULL WHERE id = ?1",
            params![tid],
        )?;
    }

    audit(&tx, "admin", "revert_result", "match", Some(match_id), None);
    tx.commit()?;
    Ok(())
}

// ═══════════════════════════════════════════════════════════════════════════
// TABLES, AUTO-ASSIGN, REFEREE PINS & TV DASHBOARD
// ═══════════════════════════════════════════════════════════════════════════

pub fn create_table_impl(
    conn: &mut Connection,
    input: CreateTableInput,
) -> Result<Table, DbError> {
    let trimmed = input.name.trim();
    if trimmed.is_empty() {
        return Err(DbError::Validation("O nome da mesa não pode estar vazio.".into()));
    }
    let tags = input.tags.unwrap_or_default();
    let tags_json = serde_json::to_string(&tags).unwrap_or_else(|_| "[]".into());
    let order = input.display_order.unwrap_or_else(|| {
        conn.query_row(
            "SELECT COALESCE(MAX(display_order), 0) + 1 FROM tables WHERE tournament_id = ?1",
            params![input.tournament_id],
            |r| r.get(0),
        )
        .unwrap_or(1)
    });

    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO tables (tournament_id, name, tags_json, is_active, display_order)
         VALUES (?1, ?2, ?3, 1, ?4)",
        params![input.tournament_id, trimmed, tags_json, order],
    )?;
    let id = tx.last_insert_rowid();
    audit(&tx, "admin", "create_table", "table", Some(id), Some(trimmed));
    tx.commit()?;

    Ok(Table {
        id,
        tournament_id: input.tournament_id,
        name: trimmed.to_string(),
        tags,
        is_active: true,
        display_order: order,
    })
}

pub fn list_tables_impl(conn: &Connection, tournament_id: i64) -> Result<Vec<Table>, DbError> {
    let mut s = conn.prepare(
        "SELECT id, tournament_id, name, tags_json, is_active, display_order
         FROM tables WHERE tournament_id = ?1 ORDER BY display_order ASC, id ASC",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        let tags_str: String = r.get(3)?;
        Ok(Table {
            id: r.get(0)?,
            tournament_id: r.get(1)?,
            name: r.get(2)?,
            tags: serde_json::from_str(&tags_str).unwrap_or_default(),
            is_active: r.get::<_, i64>(4)? != 0,
            display_order: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn update_table_impl(
    conn: &mut Connection,
    table_id: i64,
    input: UpdateTableInput,
) -> Result<Table, DbError> {
    let existing: Option<(i64, String, String, i64, i32)> = conn
        .query_row(
            "SELECT tournament_id, name, tags_json, is_active, display_order FROM tables WHERE id = ?1",
            params![table_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let (tid, cur_name, cur_tags_str, cur_active, cur_order) = existing.ok_or(DbError::NotFound)?;

    let new_name = input
        .name
        .as_deref()
        .map(|s| s.trim().to_string())
        .unwrap_or(cur_name);
    if new_name.is_empty() {
        return Err(DbError::Validation("O nome da mesa não pode estar vazio.".into()));
    }
    let new_tags: Vec<String> = input
        .tags
        .unwrap_or_else(|| serde_json::from_str(&cur_tags_str).unwrap_or_default());
    let new_tags_json = serde_json::to_string(&new_tags).unwrap_or_else(|_| "[]".into());
    let new_active = input.is_active.unwrap_or(cur_active != 0);
    let new_order = input.display_order.unwrap_or(cur_order);

    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE tables SET name = ?1, tags_json = ?2, is_active = ?3, display_order = ?4 WHERE id = ?5",
        params![
            new_name,
            new_tags_json,
            if new_active { 1 } else { 0 },
            new_order,
            table_id
        ],
    )?;
    audit(&tx, "admin", "update_table", "table", Some(table_id), Some(&new_name));
    tx.commit()?;

    Ok(Table {
        id: table_id,
        tournament_id: tid,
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
    let affected = tx.execute("DELETE FROM tables WHERE id = ?1", params![table_id])?;
    if affected == 0 {
        return Err(DbError::NotFound);
    }
    audit(&tx, "admin", "delete_table", "table", Some(table_id), None);
    tx.commit()?;
    Ok(())
}

pub fn assign_table_impl(
    conn: &mut Connection,
    match_id: i64,
    table_ref: i64,
) -> Result<(), DbError> {
    let tid: i64 = conn
        .query_row(
            "SELECT tournament_id FROM matches WHERE id = ?1",
            params![match_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(DbError::NotFound)?;

    let table_row: Option<(i64, i32)> = conn
        .query_row(
            "SELECT id, display_order FROM tables WHERE tournament_id = ?1 AND (id = ?2 OR display_order = ?2)",
            params![tid, table_ref],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;

    let (table_id, table_no) = match table_row {
        Some((id, ord)) => (Some(id), ord.max(1) as u32),
        None => (None, table_ref.max(0) as u32),
    };

    let ts = now_secs()?;
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE matches SET table_id = ?1, table_no = ?2, assigned_at = ?3 WHERE id = ?4",
        params![table_id, table_no, ts, match_id],
    )?;
    audit(
        &tx,
        "admin",
        "assign_table",
        "match",
        Some(match_id),
        Some(&format!("table={}", table_ref)),
    );
    tx.commit()?;
    Ok(())
}

pub fn unassign_table_impl(conn: &mut Connection, match_id: i64) -> Result<(), DbError> {
    let tx = conn.transaction()?;
    let affected = tx.execute(
        "UPDATE matches SET table_id = NULL, table_no = 0, assigned_at = NULL WHERE id = ?1",
        params![match_id],
    )?;
    if affected == 0 {
        return Err(DbError::NotFound);
    }
    audit(&tx, "admin", "unassign_table", "match", Some(match_id), None);
    tx.commit()?;
    Ok(())
}

pub fn start_match_impl(conn: &mut Connection, match_id: i64) -> Result<(), DbError> {
    let ts = now_secs()?;
    let tx = conn.transaction()?;
    let affected = tx.execute(
        "UPDATE matches SET status = 'playing', started_at = COALESCE(started_at, ?1)
         WHERE id = ?2 AND status = 'pending'",
        params![ts, match_id],
    )?;
    if affected == 0 {
        return Err(DbError::Validation(
            "Este jogo não está pronto para arrancar.".into(),
        ));
    }
    audit(&tx, "admin", "start_match", "match", Some(match_id), None);
    tx.commit()?;
    Ok(())
}

pub fn auto_assign_next_impl(
    conn: &mut Connection,
    tournament_id: i64,
) -> Result<AutoAssignReport, DbError> {
    let meta = load_tournament_meta(conn, tournament_id)?;
    let all_tables = list_tables_impl(conn, tournament_id)?;
    let busy_table_ids: HashSet<i64> = {
        let mut s = conn.prepare(
            "SELECT DISTINCT table_id FROM matches
             WHERE tournament_id = ?1 AND status IN ('playing', 'pending') AND table_id IS NOT NULL",
        )?;
        s.query_map(params![tournament_id], |r| r.get(0))?
            .collect::<Result<HashSet<_>, _>>()?
    };

    let mut free_tables: Vec<Table> = all_tables
        .into_iter()
        .filter(|t| t.is_active && !busy_table_ids.contains(&t.id))
        .collect();

    let max_round: u32 = conn.query_row(
        "SELECT COALESCE(MAX(round), 1) FROM matches WHERE tournament_id = ?1",
        params![tournament_id],
        |r| r.get(0),
    )?;

    let candidates: Vec<(i64, u32, i64, Option<i64>, Option<i64>)> = {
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

    let now_ts = now_secs()?;
    let tx = conn.transaction()?;
    let mut assigned = Vec::new();
    let mut skipped = Vec::new();

    for (mid, round, ta, tb_opt, stage_id) in candidates {
        if free_tables.is_empty() {
            break;
        }
        let mut excluded_tables: HashSet<i64> = HashSet::new();
        if let Some(sid) = stage_id {
            if let Some(pol_str) = tx
                .query_row(
                    "SELECT scheduling_policy_json FROM tournament_stages WHERE id = ?1",
                    params![sid],
                    |r| r.get::<_, String>(0),
                )
                .optional()?
            {
                if let Ok(pol) = serde_json::from_str::<SchedulingPolicy>(&pol_str) {
                    let rep_a = evaluate_readiness(&tx, ta, sid, &pol, now_ts)?;
                    if !rep_a.ready {
                        skipped.push(AutoAssignSkipped {
                            match_id: mid,
                            reason: rep_a.waiting_for.unwrap_or_else(|| "Equipa A não pronta".into()),
                        });
                        continue;
                    }
                    if let Some(tb) = tb_opt {
                        let rep_b = evaluate_readiness(&tx, tb, sid, &pol, now_ts)?;
                        if !rep_b.ready {
                            skipped.push(AutoAssignSkipped {
                                match_id: mid,
                                reason: rep_b.waiting_for.unwrap_or_else(|| "Equipa B não pronta".into()),
                            });
                            continue;
                        }
                    }
                    for c in &pol.conditions {
                        if let crate::engine::ReadinessCondition::ExcludeTables { table_ids } = c {
                            excluded_tables.extend(table_ids.iter().copied());
                        }
                    }
                }
            }
        }

        let pos = free_tables.iter().position(|t| {
            !excluded_tables.contains(&t.id)
                && table_matches_requirements(&t.tags, round, max_round, meta.team_size)
        });
        if let Some(idx) = pos {
            let tbl = free_tables.remove(idx);
            tx.execute(
                "UPDATE matches SET table_id = ?1, table_no = ?2, assigned_at = ?3 WHERE id = ?4",
                params![tbl.id, tbl.display_order.max(1) as u32, now_ts, mid],
            )?;
            assigned.push(AutoAssignItem {
                match_id: mid,
                table_id: tbl.id,
                table_name: tbl.name,
            });
        } else {
            skipped.push(AutoAssignSkipped {
                match_id: mid,
                reason: "Nenhuma mesa livre compatível".into(),
            });
        }
    }

    if !assigned.is_empty() {
        audit(
            &tx,
            "admin",
            "auto_assign",
            "tournament",
            Some(tournament_id),
            Some(&format!("assigned={}", assigned.len())),
        );
    }
    tx.commit()?;

    Ok(AutoAssignReport { assigned, skipped })
}

pub fn generate_referee_pin_impl(
    conn: &mut Connection,
    table_id: i64,
    duration_secs: u64,
) -> Result<String, DbError> {
    let tid: i64 = conn
        .query_row(
            "SELECT tournament_id FROM tables WHERE id = ?1",
            params![table_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(DbError::NotFound)?;

    let ts = now_secs()?;
    let expires_at = ts + duration_secs.clamp(60, 86_400) as i64;
    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM table_referee_pins WHERE expires_at < ?1 OR table_id = ?2",
        params![ts, table_id],
    )?;

    let mut seed = gen_seed();
    let mut pin = String::new();
    for _ in 0..20 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let code = (seed % 900_000) + 100_000;
        let cand = format!("{:06}", code);
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM table_referee_pins WHERE pin = ?1)",
            params![cand],
            |r| r.get(0),
        )?;
        if !exists {
            pin = cand;
            break;
        }
    }
    if pin.is_empty() {
        return Err(DbError::Internal("Não foi possível gerar PIN único.".into()));
    }

    tx.execute(
        "INSERT INTO table_referee_pins (pin, table_id, tournament_id, created_at, expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![pin, table_id, tid, ts, expires_at],
    )?;
    audit(&tx, "admin", "generate_pin", "table", Some(table_id), None);
    tx.commit()?;
    Ok(pin)
}

pub fn submit_referee_result_impl(
    conn: &mut Connection,
    input: RefereeSubmitInput,
) -> Result<(), DbError> {
    let ts = now_secs()?;
    let row: Option<(i64, i64, i64)> = conn
        .query_row(
            "SELECT table_id, tournament_id, expires_at FROM table_referee_pins WHERE pin = ?1",
            params![input.pin.trim()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (table_id, tid, expires_at) = row.ok_or(DbError::InvalidPin)?;
    if expires_at < ts {
        return Err(DbError::InvalidPin);
    }

    let match_id: i64 = conn
        .query_row(
            "SELECT id FROM matches
             WHERE tournament_id = ?1 AND table_id = ?2 AND status IN ('playing', 'pending')
             ORDER BY CASE status WHEN 'playing' THEN 0 ELSE 1 END, round ASC, id ASC LIMIT 1",
            params![tid, table_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| DbError::Validation("Não há nenhum jogo ativo atribuído a esta mesa.".into()))?;

    register_result_impl(
        conn,
        RegisterResultInput {
            match_id,
            result_type: "manual".into(),
            winner: None,
            score_a: Some(input.score_a),
            score_b: Some(input.score_b),
            sets: input.sets,
        },
    )
}

fn load_penalty_sums(
    conn: &Connection,
    tournament_id: i64,
) -> Result<HashMap<(String, i64), i32>, DbError> {
    let mut map = HashMap::new();
    let mut s = conn.prepare(
        "SELECT target_type, target_id, COALESCE(SUM(points), 0)
         FROM penalties WHERE tournament_id = ?1
         GROUP BY target_type, target_id",
    )?;
    let rows = s.query_map(params![tournament_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i32>(2)?))
    })?;
    for row in rows {
        let (target_type, target_id, total) = row?;
        map.insert((target_type, target_id), total);
    }
    Ok(map)
}

pub fn get_standings_impl(
    conn: &Connection,
    tournament_id: i64,
) -> Result<Vec<StandingRow>, DbError> {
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
                let match_points = meta.scoring.points(p.wins, p.draws, p.losses);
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
                    match_points,
                    penalty_points: pen,
                    points: match_points as i64 + pen as i64,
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
                let match_points = meta.scoring.points(t.wins, t.draws, t.losses);
                let label = t.name.unwrap_or_else(|| t.display_name.clone());
                StandingRow {
                    rank: 0,
                    id: t.id,
                    name: label,
                    display_name: t.display_name,
                    played: t.wins + t.draws + t.losses,
                    wins: t.wins,
                    draws: t.draws,
                    losses: t.losses,
                    points_for: t.points_for,
                    points_against: t.points_against,
                    point_diff: t.points_for as i64 - t.points_against as i64,
                    match_points,
                    penalty_points: pen,
                    points: match_points as i64 + pen as i64,
                    withdrawn: t.withdrawn,
                }
            })
            .collect()
    };

    let (mut active, mut withdrawn): (Vec<_>, Vec<_>) =
        rows.drain(..).partition(|r| !r.withdrawn);
    sort_by_tiebreakers_with_ctx(&mut active, &meta.tiebreakers, &ctx, |r| {
        (
            r.id,
            r.wins,
            r.draws,
            r.losses,
            r.points_for,
            r.points_against,
            r.penalty_points,
        )
    });
    active.extend(withdrawn.drain(..));

    for (idx, row) in active.iter_mut().enumerate() {
        row.rank = (idx + 1) as u32;
    }
    Ok(active)
}

pub fn tv_dashboard_impl(conn: &Connection, tournament_id: i64) -> Result<TvDashboard, DbError> {
    let meta = load_tournament_meta(conn, tournament_id)?;
    let now_ts = now_secs()?;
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
        let view = TvMatchView {
            match_id: m.id,
            round: m.round,
            table_name: m
                .table_name
                .clone()
                .unwrap_or_else(|| if m.table_no > 0 { format!("Mesa {}", m.table_no) } else { "Por atribuir".into() }),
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

    let mut standings: Vec<TvStandingRow> = get_standings_impl(conn, tournament_id)?
        .into_iter()
        .filter(|r| !r.withdrawn)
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
    standings.truncate(16);

    let tables = list_tables_impl(conn, tournament_id)?;
    let active_tables: Vec<_> = tables.into_iter().filter(|t| t.is_active).collect();
    let busy_ids: HashSet<i64> = active_matches
        .iter()
        .filter(|m| m.table_id > 0)
        .map(|m| m.table_id)
        .collect();
    let total_tables = active_tables.len() as u32;
    let free_tables = active_tables
        .iter()
        .filter(|t| !busy_ids.contains(&t.id))
        .count() as u32;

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
    let mut csv = String::from("ronda,mesa,equipa_a,pontos_a,pontos_b,equipa_b,estado,tipo\n");
    for m in matches {
        let tbl = m
            .table_name
            .unwrap_or_else(|| if m.table_no > 0 { m.table_no.to_string() } else { String::new() });
        let sa = m.score_a.map(|x| x.to_string()).unwrap_or_default();
        let sb = m.score_b.map(|x| x.to_string()).unwrap_or_default();
        let rt = m.result_type.unwrap_or_default();
        csv.push_str(&format!(
            "{},\"{}\",\"{}\",{},{},\"{}\",{},{}\n",
            m.round,
            tbl.replace('"', "\"\""),
            m.team_a_name.replace('"', "\"\""),
            sa,
            sb,
            m.team_b_name.replace('"', "\"\""),
            m.status,
            rt
        ));
    }
    Ok(csv)
}

pub fn export_tournament_json_impl(conn: &Connection, tournament_id: i64) -> Result<String, DbError> {
    let tournament = get_tournament_impl(conn, tournament_id)?;
    let teams = list_teams_impl(conn, tournament_id)?;
    let players = list_players_impl(conn, tournament_id)?;
    let matches = list_matches_impl(conn, tournament_id)?;
    let payload = serde_json::json!({
        "tournament": tournament,
        "teams": teams,
        "players": players,
        "matches": matches,
    });
    serde_json::to_string_pretty(&payload).map_err(|e| DbError::Internal(e.to_string()))
}

pub fn manual_backup_impl(data_dir: &Path) -> Result<String, DbError> {
    let db_path = data_dir.join("data.sqlite3");
    let backup_dir = data_dir.join("backups");
    std::fs::create_dir_all(&backup_dir).map_err(|e| DbError::Internal(e.to_string()))?;
    let ts = now_secs()?;
    let dest = backup_dir.join(format!("manual-{}.sqlite3", ts));
    let src = Connection::open(&db_path)?;
    let mut dst = Connection::open(&dest)?;
    let b = rusqlite::backup::Backup::new(&src, &mut dst)?;
    b.run_to_completion(100, std::time::Duration::from_millis(0), None)?;
    Ok(dest.to_string_lossy().to_string())
}

pub fn list_audit_log_impl(conn: &Connection, limit: Option<i64>) -> Result<Vec<AuditEntry>, DbError> {
    let lim = limit.unwrap_or(100).clamp(1, 500);
    let mut s = conn.prepare(
        "SELECT id, ts, actor, action, entity, entity_id, detail
         FROM audit_log ORDER BY id DESC LIMIT ?1",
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
// TAURI COMMAND WRAPPERS
// ═══════════════════════════════════════════════════════════════════════════

#[tauri::command]
pub fn list_presets() -> Vec<Preset> {
    presets::all()
}

#[tauri::command]
pub fn create_tournament(
    db: State<AppDb>,
    input: CreateTournamentInput,
) -> Result<TournamentView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    create_tournament_impl(&mut conn, input)
}

#[tauri::command]
pub fn get_tournament(db: State<AppDb>, id: i64) -> Result<TournamentView, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    get_tournament_impl(&conn, id)
}

#[tauri::command]
pub fn list_tournaments(db: State<AppDb>) -> Result<Vec<TournamentView>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_tournaments_impl(&conn)
}

#[tauri::command]
pub fn delete_tournament(db: State<AppDb>, id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    delete_tournament_impl(&mut conn, id)
}

#[tauri::command]
pub fn plan_tournament_update(
    db: State<AppDb>,
    id: i64,
    patch: TournamentPatch,
) -> Result<UpdatePlan, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    plan_tournament_update_impl(&conn, id, &patch)
}

#[tauri::command]
pub fn update_tournament(
    db: State<AppDb>,
    id: i64,
    patch: TournamentPatch,
    reset: Option<String>,
) -> Result<TournamentView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    update_tournament_impl(&mut conn, id, patch, reset)
}

#[tauri::command]
pub fn set_tournament_pipeline(
    db: State<AppDb>,
    tournament_id: i64,
    stages: Vec<StageConfig>,
    priority_rules: Option<Vec<PriorityCriterion>>,
) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    set_tournament_pipeline_impl(
        &mut conn,
        tournament_id,
        stages,
        priority_rules.unwrap_or_default(),
    )
}

#[tauri::command]
pub fn get_tournament_pipeline(
    db: State<AppDb>,
    tournament_id: i64,
) -> Result<PipelineView, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    get_tournament_pipeline_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn add_player(
    db: State<AppDb>,
    tournament_id: i64,
    name: String,
) -> Result<PlayerView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    add_player_impl(&mut conn, tournament_id, name)
}

#[tauri::command]
pub fn list_players(db: State<AppDb>, tournament_id: i64) -> Result<Vec<PlayerView>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_players_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn remove_player(db: State<AppDb>, player_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    remove_player_impl(&mut conn, player_id)
}

#[tauri::command]
pub fn withdraw_player(db: State<AppDb>, player_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    withdraw_player_impl(&mut conn, player_id)
}

#[tauri::command]
pub fn set_player_pot(db: State<AppDb>, player_id: i64, pot: u32) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    set_player_pot_impl(&conn, player_id, pot)
}

#[tauri::command]
pub fn list_player_preferences(
    db: State<AppDb>,
    tournament_id: i64,
) -> Result<Vec<PlayerPrefView>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_player_preferences_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn set_player_preference(
    db: State<AppDb>,
    player_id: i64,
    pref_type: String,
    target_id: i64,
) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    set_player_preference_impl(&conn, player_id, &pref_type, target_id)
}

#[tauri::command]
pub fn remove_player_preference(
    db: State<AppDb>,
    player_id: i64,
    pref_type: String,
    target_id: i64,
) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    remove_player_preference_impl(&conn, player_id, &pref_type, target_id)
}

#[tauri::command]
pub fn add_team(
    db: State<AppDb>,
    tournament_id: i64,
    player_names: Vec<String>,
    team_name: Option<String>,
) -> Result<TeamView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    add_team_impl(&mut conn, tournament_id, player_names, team_name)
}

#[tauri::command]
pub fn add_team_pair(
    db: State<AppDb>,
    tournament_id: i64,
    player_a_name: String,
    player_b_name: String,
    team_name: Option<String>,
) -> Result<TeamView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    add_team_impl(
        &mut conn,
        tournament_id,
        vec![player_a_name, player_b_name],
        team_name,
    )
}

#[tauri::command]
pub fn update_team(
    db: State<AppDb>,
    team_id: i64,
    name: Option<String>,
    player_names: Option<Vec<String>>,
) -> Result<TeamView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    update_team_impl(&mut conn, team_id, name, player_names)
}

#[tauri::command]
pub fn list_teams(db: State<AppDb>, tournament_id: i64) -> Result<Vec<TeamView>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_teams_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn remove_team(db: State<AppDb>, team_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    remove_team_impl(&mut conn, team_id)
}

#[tauri::command]
pub fn withdraw_team(db: State<AppDb>, team_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    withdraw_team_impl(&mut conn, team_id)
}

#[tauri::command]
pub fn substitute_player(
    db: State<AppDb>,
    team_id: i64,
    old_player_id: i64,
    new_player_name: String,
) -> Result<TeamView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    substitute_player_impl(&mut conn, team_id, old_player_id, new_player_name)
}

#[tauri::command]
pub fn start_tournament(db: State<AppDb>, id: i64) -> Result<TournamentView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    start_tournament_impl(&mut conn, id)
}

#[tauri::command]
pub fn next_round(db: State<AppDb>, id: i64) -> Result<TournamentView, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    next_round_impl(&mut conn, id)
}

#[tauri::command]
pub fn advance_stage(
    db: State<AppDb>,
    tournament_id: i64,
    stage_index: usize,
) -> Result<Vec<i64>, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    advance_stage_impl(&mut conn, tournament_id, stage_index)
}

#[tauri::command]
pub fn check_team_readiness(
    db: State<AppDb>,
    team_id: i64,
    stage_id: i64,
) -> Result<ReadinessReport, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    check_team_readiness_impl(&conn, team_id, stage_id)
}

#[tauri::command]
pub fn list_matches(db: State<AppDb>, tournament_id: i64) -> Result<Vec<MatchView>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_matches_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn register_result(db: State<AppDb>, input: RegisterResultInput) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    register_result_impl(&mut conn, input)
}

#[tauri::command]
pub fn revert_result(db: State<AppDb>, match_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    revert_result_impl(&mut conn, match_id)
}

#[tauri::command]
pub fn assign_table(db: State<AppDb>, match_id: i64, table_no: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    assign_table_impl(&mut conn, match_id, table_no)
}

#[tauri::command]
pub fn unassign_table(db: State<AppDb>, match_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    unassign_table_impl(&mut conn, match_id)
}

#[tauri::command]
pub fn start_match(db: State<AppDb>, match_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    start_match_impl(&mut conn, match_id)
}

#[tauri::command]
pub fn restart_tournament(
    db: State<AppDb>,
    id: i64,
    shuffle_seed: Option<bool>,
) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    restart_tournament_impl(&mut conn, id, shuffle_seed.unwrap_or(false))
}

#[tauri::command]
pub fn export_tournament_csv(db: State<AppDb>, tournament_id: i64) -> Result<String, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    export_tournament_csv_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn export_tournament_json(db: State<AppDb>, tournament_id: i64) -> Result<String, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    export_tournament_json_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn manual_backup(dir: State<DataDir>) -> Result<String, DbError> {
    manual_backup_impl(&dir.0)
}

#[tauri::command]
pub fn list_audit_log(db: State<AppDb>, limit: Option<i64>) -> Result<Vec<AuditEntry>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_audit_log_impl(&conn, limit)
}

#[tauri::command]
pub fn create_table(db: State<AppDb>, input: CreateTableInput) -> Result<Table, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    create_table_impl(&mut conn, input)
}

#[tauri::command]
pub fn list_tables(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Table>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_tables_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn update_table(
    db: State<AppDb>,
    table_id: i64,
    input: UpdateTableInput,
) -> Result<Table, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    update_table_impl(&mut conn, table_id, input)
}

#[tauri::command]
pub fn delete_table(db: State<AppDb>, table_id: i64) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    delete_table_impl(&mut conn, table_id)
}

#[tauri::command]
pub fn auto_assign_next(
    db: State<AppDb>,
    tournament_id: i64,
) -> Result<AutoAssignReport, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    auto_assign_next_impl(&mut conn, tournament_id)
}

#[tauri::command]
pub fn generate_referee_pin(
    db: State<AppDb>,
    table_id: i64,
    duration_secs: Option<u64>,
) -> Result<String, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    generate_referee_pin_impl(&mut conn, table_id, duration_secs.unwrap_or(3600))
}

#[tauri::command]
pub fn submit_referee_result(
    db: State<AppDb>,
    input: RefereeSubmitInput,
) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    submit_referee_result_impl(&mut conn, input)
}

#[tauri::command]
pub fn tv_dashboard(db: State<AppDb>, tournament_id: i64) -> Result<TvDashboard, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    tv_dashboard_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn get_standings(db: State<AppDb>, tournament_id: i64) -> Result<Vec<StandingRow>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    get_standings_impl(&conn, tournament_id)
}

#[tauri::command]
pub fn apply_penalty(db: State<AppDb>, input: ApplyPenaltyInput) -> Result<(), DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    apply_penalty_impl(&mut conn, input)
}

#[tauri::command]
pub fn promote_to_knockout_cmd(
    db: State<AppDb>,
    input: PromoteToKnockoutInput,
) -> Result<Vec<i64>, DbError> {
    let mut conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    promote_to_knockout_impl(&mut conn, input)
}

// ═══════════════════════════════════════════════════════════════════════════
// REMOTE SERVER & AUTH COMMANDS
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize)]
pub struct RemoteInfo {
    pub running: bool,
    pub port: Option<u16>,
    pub ip: String,
    pub url: Option<String>,
    pub has_password: bool,
}

fn local_ip_str() -> String {
    local_ip_address::local_ip()
        .map(|i| i.to_string())
        .unwrap_or_else(|_| "127.0.0.1".into())
}

#[tauri::command]
pub async fn start_remote_server(
    runtime: State<'_, Arc<AppRuntime>>,
    port: Option<u16>,
) -> Result<RemoteInfo, String> {
    let mut guard = runtime.remote.lock().await;
    if let Some(ref running) = *guard {
        let ip = local_ip_str();
        return Ok(RemoteInfo {
            running: true,
            port: Some(running.port),
            url: Some(format!("http://{}:{}", ip, running.port)),
            ip,
            has_password: auth::has_password(&runtime.data_dir),
        });
    }
    let srv = server::start(
        runtime.db.conn.clone(),
        runtime.data_dir.clone(),
        port.unwrap_or(8787),
    )
    .await?;
    let actual_port = srv.port;
    *guard = Some(srv);
    let ip = local_ip_str();
    Ok(RemoteInfo {
        running: true,
        port: Some(actual_port),
        url: Some(format!("http://{}:{}", ip, actual_port)),
        ip,
        has_password: auth::has_password(&runtime.data_dir),
    })
}

#[tauri::command]
pub async fn stop_remote_server(runtime: State<'_, Arc<AppRuntime>>) -> Result<(), String> {
    let mut guard = runtime.remote.lock().await;
    if let Some(srv) = guard.take() {
        srv.state.clear_sessions().await;
        srv.state.signal_shutdown();
    }
    Ok(())
}

#[tauri::command]
pub async fn get_remote_info(runtime: State<'_, Arc<AppRuntime>>) -> Result<RemoteInfo, String> {
    let guard = runtime.remote.lock().await;
    let ip = local_ip_str();
    let has_password = auth::has_password(&runtime.data_dir);
    match &*guard {
        Some(srv) => Ok(RemoteInfo {
            running: true,
            port: Some(srv.port),
            url: Some(format!("http://{}:{}", ip, srv.port)),
            ip,
            has_password,
        }),
        None => Ok(RemoteInfo {
            running: false,
            port: None,
            url: None,
            ip,
            has_password,
        }),
    }
}

#[tauri::command]
pub async fn set_admin_password(
    runtime: State<'_, Arc<AppRuntime>>,
    password: String,
) -> Result<(), String> {
    auth::set_password(&runtime.data_dir, &password)?;
    let guard = runtime.remote.lock().await;
    if let Some(ref srv) = *guard {
        srv.state.clear_sessions().await;
    }
    Ok(())
}

#[tauri::command]
pub fn has_admin_password(dir: State<DataDir>) -> bool {
    auth::has_password(&dir.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::AppDb;

    fn test_conn() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        AppDb::run_migrations_on(&mut c).unwrap();
        c
    }

    #[test]
    fn full_tournament_lifecycle_and_cooldown() {
        let mut c = test_conn();
        let tv = create_tournament_impl(
            &mut c,
            CreateTournamentInput {
                preset_id: "fixed_teams".into(),
                name: "Torneio Teste".into(),
                mode: None,
                team_size: Some(2),
                tables_count: Some(2),
                turns: None,
                scoring: None,
                behavior: Some(serde_json::json!({ "rematch_cooldown": 1 })),
                tiebreakers: None,
                seed: Some(12345),
            },
        )
        .unwrap();

        for i in 1..=4 {
            add_team_impl(
                &mut c,
                tv.id,
                vec![format!("A{}", i), format!("B{}", i)],
                Some(format!("Equipa {}", i)),
            )
            .unwrap();
        }

        let started = start_tournament_impl(&mut c, tv.id).unwrap();
        assert_eq!(started.status, "running");
        assert_eq!(started.current_round, 1);

        let r1_matches = list_matches_impl(&c, tv.id).unwrap();
        assert_eq!(r1_matches.len(), 2);

        for m in &r1_matches {
            register_result_impl(
                &mut c,
                RegisterResultInput {
                    match_id: m.id,
                    result_type: "manual".into(),
                    winner: None,
                    score_a: Some(70),
                    score_b: Some(50),
                    sets: None,
                },
            )
            .unwrap();
        }

        let r2 = next_round_impl(&mut c, tv.id).unwrap();
        assert_eq!(r2.current_round, 2);
    }

    #[test]
    fn stage_advancement_top_n_per_group_works() {
        let mut c = test_conn();
        let tv = create_tournament_impl(
            &mut c,
            CreateTournamentInput {
                preset_id: "league".into(),
                name: "Grupos + KO".into(),
                mode: Some("league".into()),
                team_size: Some(1),
                tables_count: Some(2),
                turns: Some(1),
                scoring: None,
                behavior: None,
                tiebreakers: None,
                seed: Some(7),
            },
        )
        .unwrap();

        for i in 1..=6 {
            add_team_impl(&mut c, tv.id, vec![format!("J{}", i)], Some(format!("T{}", i))).unwrap();
        }

        set_tournament_pipeline_impl(
            &mut c,
            tv.id,
            vec![
                StageConfig {
                    name: "Grupos".into(),
                    format: TournamentMode::League,
                    team_size: 1,
                    team_formation: TeamFormationRule::RegisterAll {
                        draw_order: DrawOrder::Arrival,
                    },
                    advancement: AdvancementRule::TopNPerGroup {
                        groups: 2,
                        per_group: 2,
                        tiebreakers: vec![Tiebreaker::Wins, Tiebreaker::PointDiff],
                    },
                    scoring_override: None,
                    scheduling: SchedulingPolicy::default(),
                    match_priority: 100,
                },
                StageConfig {
                    name: "Final Four".into(),
                    format: TournamentMode::Knockout,
                    team_size: 1,
                    team_formation: TeamFormationRule::PromoteTopN {
                        from_stage_index: 0,
                        count: 4,
                        tiebreakers: vec![Tiebreaker::Wins],
                        draw_order: DrawOrder::Seeded,
                    },
                    advancement: AdvancementRule::WinningTeam,
                    scoring_override: None,
                    scheduling: SchedulingPolicy::default(),
                    match_priority: 50,
                },
            ],
            vec![],
        )
        .unwrap();

        let advanced = advance_stage_impl(&mut c, tv.id, 1).unwrap();
        assert_eq!(advanced.len(), 4);
    }
}