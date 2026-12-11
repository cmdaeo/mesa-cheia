use crate::db::DbError;
use crate::behavior::DrawOrder;
use crate::scoring::Scoring;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

pub const TARGET_WINS_DEFAULT: u32 = 10;

fn now() -> Result<i64, DbError> {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).map_err(|_| DbError::TimeError)
}

// ═══════════════════════════════════════════════════════════════════════════
// CORE ENUMS (Moved here to avoid circular dependency with commands/mod.rs)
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

// ═══════════════════════════════════════════════════════════════════════════
// CORE STRUCTS
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Player {
    pub id: i64, pub tournament_id: i64, pub name: String,
    pub wins: u32, pub losses: u32, pub draws: u32,
    pub points_for: u32, pub points_against: u32, pub pot: u32, pub penalty_points: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Team {
    pub id: i64, pub tournament_id: i64, pub name: Option<String>,
    pub player_a_id: i64, pub player_b_id: Option<i64>, pub round_formed: Option<u32>,
    pub wins: u32, pub losses: u32, pub draws: u32,
    pub points_for: u32, pub points_against: u32, pub penalty_points: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Match {
    pub id: i64, pub tournament_id: i64, pub round: u32, pub table_no: u32,
    pub bracket_position: Option<u32>, pub team_a_id: i64, pub team_b_id: Option<i64>,
    pub score_a: Option<u32>, pub score_b: Option<u32>, pub result_type: Option<String>,
    pub status: String, pub started_at: Option<i64>, pub finished_at: Option<i64>,
    pub assigned_at: Option<i64>, pub sets_json: Option<String>,
    pub stage_id: Option<i64>, // Phase 6: Links match to a specific stage
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tiebreaker {
    PointDiff, PointsFor, PointsAgainst, Wins, HeadToHead, Buchholz,
}

// ═══════════════════════════════════════════════════════════════════════════
// UTILITY & PAIRING FUNCTIONS
// ═══════════════════════════════════════════════════════════════════════════

pub fn league_points(wins: u32, draws: u32) -> u32 { wins.saturating_mul(3).saturating_add(draws) }

pub fn shuffle<T>(slice: &mut [T], seed: u64) {
    let mut state = seed;
    for i in (1..slice.len()).rev() {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let j = (state as usize) % (i + 1);
        slice.swap(i, j);
    }
}

pub fn canonical(a: i64, b: i64) -> (i64, i64) { if a < b { (a, b) } else { (b, a) } }

pub fn form_teams(
    players: &[Player], team_size: usize, seed: u64, avoid: &HashSet<(i64, i64)>,
) -> (Vec<Vec<i64>>, Vec<i64>) {
    form_teams_with_constraints(players, team_size, seed, avoid, &HashMap::new(), &HashMap::new())
}

pub fn form_teams_with_constraints(
    players: &[Player], team_size: usize, seed: u64,
    avoid_partners: &HashSet<(i64, i64)>,
    must_play_with: &HashMap<i64, HashSet<i64>>,
    must_not_play_with: &HashMap<i64, HashSet<i64>>,
) -> (Vec<Vec<i64>>, Vec<i64>) {
    if team_size == 0 { return (Vec::new(), players.iter().map(|p| p.id).collect()); }
    let mut ids: Vec<i64> = players.iter().map(|p| p.id).collect();
    shuffle(&mut ids, seed);
    let mut groups: Vec<Vec<i64>> = Vec::new();

    fn solve(avail: &mut Vec<i64>, groups: &mut Vec<Vec<i64>>, size: usize,
             avoid: &HashSet<(i64, i64)>, must: &HashMap<i64, HashSet<i64>>,
             forbid: &HashMap<i64, HashSet<i64>>) -> bool {
        if avail.is_empty() { return true; }
        let mut group = vec![avail.remove(0)];
        while group.len() < size {
            let mut found = false;
            for i in 0..avail.len() {
                let candidate = avail[i];
                let valid = group.iter().all(|m| {
                    !avoid.contains(&canonical(*m, candidate)) &&
                    !must.get(m).map_or(false, |s| !s.contains(&candidate)) &&
                    !forbid.get(m).map_or(false, |s| s.contains(&candidate)) &&
                    !must.get(&candidate).map_or(false, |s| !s.contains(m)) &&
                    !forbid.get(&candidate).map_or(false, |s| s.contains(m))
                });
                if valid { group.push(avail.remove(i)); found = true; break; }
            }
            if !found { group.push(avail.remove(0)); }
        }
        groups.push(group);
        if !solve(avail, groups, size, avoid, must, forbid) {
            let g = groups.pop().unwrap();
            avail.extend(g);
            return false;
        }
        true
    }

    let loose = if !solve(&mut ids, &mut groups, team_size, avoid_partners, must_play_with, must_not_play_with) {
        groups.clear();
        let mut fallback_ids: Vec<i64> = players.iter().map(|p| p.id).collect();
        shuffle(&mut fallback_ids, seed);
        while fallback_ids.len() >= team_size { groups.push(fallback_ids.drain(..team_size).collect()); }
        fallback_ids
    } else {
        ids
    };
    (groups, loose)
}

pub fn group_people_pots(players: &[Player], size: usize, seed: u64) -> Vec<Vec<i64>> {
    let mut pots: HashMap<u32, Vec<i64>> = HashMap::new();
    for p in players { pots.entry(p.pot).or_default().push(p.id); }
    let mut pot_keys: Vec<u32> = pots.keys().copied().collect();
    pot_keys.sort();
    for k in &pot_keys { if let Some(v) = pots.get_mut(k) { shuffle(v, seed); } }
    
    let mut groups: Vec<Vec<i64>> = Vec::new();
    while pots.values().any(|v| !v.is_empty()) {
        let mut group = Vec::new();
        for _ in 0..size {
            let mut added = false;
            for k in &pot_keys {
                if let Some(v) = pots.get_mut(k) {
                    if let Some(id) = v.pop() { group.push(id); added = true; break; }
                }
            }
            if !added { break; }
        }
        if group.len() == size { groups.push(group); } else { break; }
    }
    groups
}

fn groups_conflict(a: &[i64], b: &[i64], played: &HashSet<(i64, i64)>) -> bool {
    a.iter().any(|x| b.iter().any(|y| played.contains(&canonical(*x, *y))))
}

fn adjacent_pairs(mut ids: Vec<i64>) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    while ids.len() >= 2 { out.push((ids.remove(0), ids.remove(0))); }
    out
}

pub fn pair_groups_opts(
    groups: &[Vec<i64>], wins: &HashMap<i64, u32>,
    played_history: &HashMap<(i64, i64), u32>, current_round: u32, cooldown: u32,
    by_level: bool, seed: u64,
) -> (Vec<(Vec<i64>, Vec<i64>)>, Option<Vec<i64>>) {
    let strength = |g: &Vec<i64>| -> u32 { g.iter().map(|id| wins.get(id).copied().unwrap_or(0)).sum() };
    let mut sorted: Vec<Vec<i64>> = groups.to_vec();
    if by_level { sorted.sort_by(|a, b| strength(b).cmp(&strength(a))); }
    else { shuffle(&mut sorted, seed); }
    
    let bye = if sorted.len() % 2 == 1 { sorted.pop() } else { None };
    let mut out = Vec::new();
    
    while sorted.len() >= 2 {
        let a = sorted.remove(0);
        let mut best_idx = 0;
        let mut best_score = -1;
        for (i, b) in sorted.iter().enumerate() {
            let mut conflicts = 0;
            let mut recent_rematch = false;
            for x in &a {
                for y in b {
                    let pair = canonical(*x, *y);
                    if let Some(&last_round) = played_history.get(&pair) {
                        conflicts += 1;
                        if cooldown == 0 || (current_round - last_round) <= cooldown { recent_rematch = true; }
                    }
                }
            }
            let score = if recent_rematch { 0 } else { 1000 - conflicts };
            if score > best_score { best_score = score; best_idx = i; }
        }
        out.push((a, sorted.remove(best_idx)));
    }
    (out, bye)
}

pub fn pair_by_level_opts(
    teams: &[Team], played_history: &HashMap<(i64, i64), u32>,
    current_round: u32, cooldown: u32,
) -> (Vec<(i64, i64)>, Option<i64>) {
    let mut sorted = teams.to_vec();
    sorted.sort_by(|a, b| b.wins.cmp(&a.wins).then_with(|| b.id.cmp(&a.id)));
    let mut avail: Vec<i64> = sorted.iter().map(|t| t.id).collect();
    let bye = if avail.len() % 2 == 1 { avail.pop() } else { None };
    let mut out = Vec::new();
    while avail.len() >= 2 {
        let a = avail.remove(0);
        let mut best_idx = 0;
        let mut best_score = -1;
        for (i, &b) in avail.iter().enumerate() {
            let pair = canonical(a, b);
            let mut score = 1000;
            if let Some(&last_round) = played_history.get(&pair) {
                if cooldown == 0 || (current_round - last_round) <= cooldown { score = 0; }
            }
            if score > best_score { best_score = score; best_idx = i; }
        }
        out.push((a, avail.remove(best_idx)));
    }
    (out, bye)
}

pub fn pair_random(
    teams: &[Team],
    _played_history: &HashMap<(i64, i64), u32>,
    _current_round: u32,
    _cooldown: u32,
    seed: u64,
) -> (Vec<(i64, i64)>, Option<i64>) {
    let mut ids: Vec<i64> = teams.iter().map(|t| t.id).collect();
    shuffle(&mut ids, seed);
    let bye = if ids.len() % 2 == 1 { ids.pop() } else { None };
    (adjacent_pairs(ids), bye)
}

pub fn generate_mexicano_round(
    players: &[Player], _played_history: &HashMap<(i64, i64), u32>, _current_round: u32, _cooldown: u32,
) -> (Vec<((i64, i64), (i64, i64))>, Option<i64>) {
    let mut sorted = players.to_vec();
    sorted.sort_by(|a, b| b.wins.cmp(&a.wins).then_with(|| b.points_for.cmp(&a.points_for)));
    let mut ids: Vec<i64> = sorted.iter().map(|p| p.id).collect();
    let bye = if ids.len() % 4 != 0 { ids.pop() } else { None };
    let mut out = Vec::new();
    while ids.len() >= 4 {
        let p1 = ids.remove(0); let p2 = ids.remove(0);
        let p3 = ids.remove(0); let p4 = ids.remove(0);
        out.push(((p1, p4), (p2, p3)));
    }
    (out, bye)
}

pub fn generate_americano_round(players: &[Player], seed: u64) -> (Vec<((i64, i64), (i64, i64))>, Option<i64>) {
    let mut ids: Vec<i64> = players.iter().map(|p| p.id).collect();
    shuffle(&mut ids, seed);
    let bye = if ids.len() % 4 != 0 { ids.pop() } else { None };
    let mut out = Vec::new();
    while ids.len() >= 4 {
        let p1 = ids.remove(0); let p2 = ids.remove(0);
        let p3 = ids.remove(0); let p4 = ids.remove(0);
        out.push(((p1, p2), (p3, p4)));
    }
    (out, bye)
}

// ═══════════════════════════════════════════════════════════════════════════
// BRACKET & ROUND ROBIN
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BracketMatch {
    pub round: u32, pub position: u32,
    pub team_a_id: Option<i64>, pub team_b_id: Option<i64>, pub winner_id: Option<i64>,
}

pub fn bracket_rounds(n: usize) -> u32 { if n < 2 { 0 } else { (n.next_power_of_two() as f64).log2().round() as u32 } }
pub fn bracket_slots(bracket_size: usize, round: u32) -> usize { if round == 0 { 0 } else { bracket_size >> round } }

pub fn generate_bracket(participants: &[i64]) -> Vec<BracketMatch> {
    let n = participants.len(); if n < 2 { return Vec::new(); }
    let size = n.next_power_of_two();
    let mut seeded: Vec<Option<i64>> = participants.iter().map(|&p| Some(p)).collect();
    for _ in 0..(size - n) { seeded.push(None); }
    let mut out = Vec::new();
    for i in 0..(size / 2) {
        let (a, b) = (seeded[i], seeded[size - 1 - i]);
        out.push(BracketMatch { round: 1, position: i as u32, team_a_id: a, team_b_id: b,
            winner_id: match (a, b) { (Some(_), None) => a, (None, Some(_)) => b, _ => None } });
    }
    out
}

pub fn propagate_bracket_winner(conn: &rusqlite::Connection, tournament_id: i64, match_id: i64, winner_team_id: i64) -> Result<(), DbError> {
    use rusqlite::params;
    let (round, position): (u32, i64) = conn.query_row("SELECT round, COALESCE(bracket_position, table_no) FROM matches WHERE id = ?1", params![match_id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or(DbError::NotFound)?;
    let max_round: u32 = conn.query_row("SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1", params![tournament_id], |r| r.get(0))?;
    if round >= max_round { return Ok(()); }
    let next_match: i64 = conn.query_row("SELECT id FROM matches WHERE tournament_id = ?1 AND round = ?2 AND COALESCE(bracket_position, table_no) = ?3", params![tournament_id, round + 1, position / 2], |r| r.get(0)).optional()?.ok_or_else(|| DbError::Validation(format!("Quadro inconsistente: falta o jogo da ronda {} posição {}", round + 1, position / 2)))?;
    let slot = if position % 2 == 0 { "team_a_id" } else { "team_b_id" };
    conn.execute(&format!("UPDATE matches SET {} = ?1 WHERE id = ?2", slot), params![winner_team_id, next_match])?;
    Ok(())
}

pub fn generate_round_robin(participants: &[i64], turns: u32) -> Vec<(u32, i64, Option<i64>)> {
    let n = participants.len(); if n < 2 { return Vec::new(); }
    let mut ids: Vec<Option<i64>> = participants.iter().map(|&p| Some(p)).collect();
    if n % 2 == 1 { ids.push(None); }
    let total = ids.len(); let mut schedule = Vec::new(); let mut round = 1;
    for _turn in 0..turns {
        for _r in 0..(total - 1) {
            for m in 0..(total / 2) {
                let (mut a, mut b) = if m == 0 { (ids[0], ids[total - 1]) } else { (ids[m], ids[total - 1 - m]) };
                if _turn == 1 { std::mem::swap(&mut a, &mut b); }
                match (a, b) {
                    (Some(x), Some(y)) => schedule.push((round, x, Some(y))),
                    (Some(x), None) => schedule.push((round, x, None)),
                    (None, Some(y)) => schedule.push((round, y, None)), _ => {}
                }
            }
            let last = ids.pop().unwrap(); ids.insert(1, last); round += 1;
        }
    }
    schedule
}

// ═══════════════════════════════════════════════════════════════════════════
// PHASE 5: TIEBREAKERS & MULTI-STAGE PROMOTION
// ═══════════════════════════════════════════════════════════════════════════

pub fn sort_by_tiebreakers<T, F>(items: &mut [T], tiebreakers: &[Tiebreaker], get_points: F)
where F: Fn(&T) -> (u32, u32, u32, u32, u32, i32),
{
    items.sort_by(|a, b| {
        let (aw, _ad, _al, apf, apa, apen) = get_points(a);
        let (bw, _bd, _bl, bpf, bpa, bpen) = get_points(b);
        for tb in tiebreakers {
            let cmp = match tb {
                Tiebreaker::PointDiff => {
                    let a_diff = (apf as i64 - apa as i64) - apen as i64;
                    let b_diff = (bpf as i64 - bpa as i64) - bpen as i64;
                    b_diff.cmp(&a_diff)
                }
                Tiebreaker::PointsFor => bpf.cmp(&apf),
                Tiebreaker::PointsAgainst => apa.cmp(&bpa),
                Tiebreaker::Wins => bw.cmp(&aw),
                Tiebreaker::HeadToHead | Tiebreaker::Buchholz => std::cmp::Ordering::Equal,
            };
            if cmp != std::cmp::Ordering::Equal { return cmp; }
        }
        std::cmp::Ordering::Equal
    });
}

pub fn promote_to_knockout(
    conn: &rusqlite::Connection, tournament_id: i64, top_per_group: u32, tiebreakers: &[Tiebreaker],
) -> Result<Vec<i64>, DbError> {
    use rusqlite::params;
    let mut s = conn.prepare(
        "SELECT id, wins, draws, losses, points_for, points_against, penalty_points FROM teams WHERE tournament_id = ?1 AND withdrawn = 0"
    )?;
    let mut teams: Vec<(i64, u32, u32, u32, u32, u32, i32)> = s.query_map(params![tournament_id], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
    })?.collect::<Result<Vec<_>, _>>()?;

    sort_by_tiebreakers(&mut teams, tiebreakers, |t| (t.1, t.2, t.3, t.4, t.5, t.6));
    let promote_count = (top_per_group as usize).min(teams.len());
    let promoted_ids: Vec<i64> = teams.into_iter().take(promote_count).map(|t| t.0).collect();

    if promoted_ids.len() >= 2 {
        let bsize = promoted_ids.len().next_power_of_two();
        let mut seeded: Vec<Option<i64>> = promoted_ids.iter().map(|&id| Some(id)).collect();
        for _ in 0..(bsize - promoted_ids.len()) { seeded.push(None); }
        
        let round = 1;
        for i in 0..(bsize / 2) {
            let a = seeded[i];
            let b = seeded[bsize - 1 - i];
            let w = match (a, b) { (Some(_), None) => a, (None, Some(_)) => b, _ => None };
            conn.execute(
                "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status, score_a, score_b, result_type, finished_at, stage)
                VALUES (?1, ?2, ?3, 0, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'knockout')",
                params![tournament_id, round, i as u32, a.unwrap_or(0), b,
                    if w.is_some() { "finished" } else { "draft" },
                    if w.is_some() && w == a { Some(1) } else { None },
                    if w.is_some() && w == b { Some(1) } else { None },
                    if w.is_some() { Some("bye") } else { None },
                    if w.is_some() { Some(now()?) } else { None }],
            )?;
        }
        let max_r = (bsize as f64).log2().round() as u32;
        for r in 2..=max_r {
            for pos in 0..(bsize >> r) {
                conn.execute(
                    "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status, stage)
                    VALUES (?1, ?2, ?3, 0, 0, NULL, 'draft', 'knockout')",
                    params![tournament_id, r, pos as u32],
                )?;
            }
        }
    }
    Ok(promoted_ids)
}

// ═══════════════════════════════════════════════════════════════════════════
// PHASE 4: TABLES & LIVE EVENT
// ═══════════════════════════════════════════════════════════════════════════

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Table {
    pub id: i64, pub tournament_id: i64, pub name: String,
    pub tags: Vec<String>, pub is_active: bool, pub display_order: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TvMatchView {
    pub match_id: i64, pub round: u32, pub table_name: String, pub table_id: i64,
    pub team_a_name: String, pub team_b_name: String,
    pub score_a: Option<u32>, pub score_b: Option<u32>, pub status: String,
    pub started_at: Option<i64>, pub elapsed_secs: Option<i64>, pub is_final: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TvStandingRow {
    pub rank: u32, pub name: String, pub points: u32,
    pub wins: u32, pub draws: u32, pub losses: u32, pub rank_delta: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TvDashboard {
    pub tournament_id: i64, pub tournament_name: String, pub mode: String, pub status: String,
    pub generated_at: i64, pub active_matches: Vec<TvMatchView>, pub up_next: Vec<TvMatchView>,
    pub standings: Vec<TvStandingRow>, pub total_tables: u32, pub free_tables: u32,
}

pub fn table_matches_requirements(table_tags: &[String], round: u32, max_round: u32, team_size: u32) -> bool {
    let is_final = round == max_round && max_round > 1;
    let is_semi = round + 1 == max_round && max_round > 2;
    if table_tags.contains(&"finals_only".to_string()) && !is_final { return false; }
    if table_tags.contains(&"small_only".to_string()) && team_size > 4 { return false; }
    if is_final && table_tags.contains(&"not_for_finals".to_string()) { return false; }
    if is_final && table_tags.contains(&"final_capable".to_string()) { return true; }
    if is_semi && table_tags.contains(&"semi_capable".to_string()) { return true; }
    true
}

pub fn team_needs_rest(conn: &rusqlite::Connection, team_id: i64, min_rest_secs: u64, now_ts: i64) -> Result<bool, DbError> {
    use rusqlite::params;
    if min_rest_secs == 0 { return Ok(false); }
    let last_finish: Option<i64> = conn.query_row(
        "SELECT MAX(finished_at) FROM matches WHERE (team_a_id = ?1 OR team_b_id = ?1) AND finished_at IS NOT NULL",
        params![team_id], |r| r.get(0)).optional()?;
    Ok(last_finish.map(|f| (now_ts - f) < min_rest_secs as i64).unwrap_or(false))
}

// ═══════════════════════════════════════════════════════════════════════════
// PHASE 6: DECLARATIVE PIPELINE & SCHEDULING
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
    PromoteTopN { from_stage_index: usize, count: u32, tiebreakers: Vec<Tiebreaker>, draw_order: DrawOrder },
    WinnersPlusFill { from_stage_index: usize, target_team_size: u32, fill_from: FillPool },
    ConsolationFromLosers { from_stage_index: usize, count: Option<u32> },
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

pub fn evaluate_readiness(
    conn: &rusqlite::Connection, team_id: i64, stage_id: i64, policy: &SchedulingPolicy, now_ts: i64,
) -> Result<ReadinessReport, DbError> {
    use rusqlite::params;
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
                let games_since: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM matches WHERE finished_at > ?1 AND tournament_id = (SELECT tournament_id FROM tournament_stages WHERE id = ?2)",
                    params![last_ts, stage_id], |r| r.get(0))?;
                if games_since < *count as i64 { blocking.push(format!("falta(m) {} jogo(s) globais (atual: {})", count, games_since)); false } else { true }
            }
            ReadinessCondition::MinMinutesElapsed { minutes } => {
                let last_finish: Option<i64> = conn.query_row(
                    "SELECT MAX(finished_at) FROM matches WHERE (team_a_id = ?1 OR team_b_id = ?1) AND finished_at IS NOT NULL",
                    params![team_id], |r| r.get(0)).optional()?;
                let elapsed_mins = last_finish.map(|f| (now_ts - f) / 60).unwrap_or(i64::MAX);
                if elapsed_mins < *minutes as i64 { blocking.push(format!("falta(m) {} min (passaram {})", minutes, elapsed_mins)); false } else { true }
            }
            ReadinessCondition::MinDistinctOpponentsPlayed { count } => {
                let last_finish: Option<i64> = conn.query_row(
                    "SELECT MAX(finished_at) FROM matches WHERE (team_a_id = ?1 OR team_b_id = ?1) AND finished_at IS NOT NULL",
                    params![team_id], |r| r.get(0)).optional()?;
                let last_ts = last_finish.unwrap_or(0);
                let opponents: i64 = conn.query_row(
                    "SELECT COUNT(DISTINCT CASE WHEN team_a_id = ?1 THEN team_b_id ELSE team_a_id END) FROM matches WHERE finished_at > ?2 AND (team_a_id = ?1 OR team_b_id = ?1)",
                    params![team_id, last_ts], |r| r.get(0))?;
                if opponents < *count as i64 { blocking.push(format!("falta(m) {} adversários diferentes (atual: {})", count, opponents)); false } else { true }
            }
            ReadinessCondition::ManualApprovalRequired => {
                let approved: bool = conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM stage_participants WHERE stage_id = ?1 AND team_id = ?2 AND advanced_at IS NOT NULL)",
                    params![stage_id, team_id], |r| r.get(0))?;
                if !approved { blocking.push("aprovação manual pendente".into()); }
                approved
            }
            ReadinessCondition::AllOtherTablesBusyFirst | ReadinessCondition::ExcludeTables { .. } => {
                // Evaluated at the table assignment level (auto_assign_next)
                true
            }
        };
        if policy.logic == ConditionLogic::Any && satisfied {
            return Ok(ReadinessReport { ready: true, blocking: vec![], waiting_for: None });
        }
    }
    let ready = blocking.is_empty();
    let waiting_for = blocking.first().cloned();
    Ok(ReadinessReport { ready, blocking, waiting_for })
}