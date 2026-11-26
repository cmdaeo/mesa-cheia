use crate::db::DbError;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const TARGET_WINS_DEFAULT: u32 = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Player {
    pub id: i64,
    pub tournament_id: i64,
    pub name: String,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub points_for: u32,
    pub points_against: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Team {
    pub id: i64,
    pub tournament_id: i64,
    pub name: Option<String>,
    pub player_a_id: i64,
    pub player_b_id: Option<i64>,
    pub round_formed: Option<u32>,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub points_for: u32,
    pub points_against: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Match {
    pub id: i64,
    pub tournament_id: i64,
    pub round: u32,
    pub table_no: u32,
    pub bracket_position: Option<u32>,
    pub team_a_id: i64,
    pub team_b_id: Option<i64>,
    pub score_a: Option<u32>,
    pub score_b: Option<u32>,
    pub result_type: Option<String>,
    pub status: String,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub assigned_at: Option<i64>,
}

pub fn league_points(wins: u32, draws: u32) -> u32 {
    wins.saturating_mul(3).saturating_add(draws)
}

pub fn shuffle<T>(slice: &mut [T], seed: u64) {
    let mut state = seed;
    for i in (1..slice.len()).rev() {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let j = (state as usize) % (i + 1);
        slice.swap(i, j);
    }
}

pub fn canonical(a: i64, b: i64) -> (i64, i64) {
    if a < b { (a, b) } else { (b, a) }
}

/// Agrupa jogadores em equipas de `team_size`, evitando parcerias repetidas.
/// Devolve (equipas, jogadores que não fecharam equipa).
pub fn form_teams(
    players: &[Player],
    team_size: usize,
    seed: u64,
    avoid: &HashSet<(i64, i64)>,
) -> (Vec<Vec<i64>>, Vec<i64>) {
    if team_size == 0 { return (Vec::new(), players.iter().map(|p| p.id).collect()); }
    let mut ids: Vec<i64> = players.iter().map(|p| p.id).collect();
    shuffle(&mut ids, seed);
    let mut groups: Vec<Vec<i64>> = Vec::new();
    while ids.len() >= team_size {
        let mut group = Vec::with_capacity(team_size);
        group.push(ids.remove(0));
        while group.len() < team_size {
            let pick = ids
                .iter()
                .position(|c| group.iter().all(|m| !avoid.contains(&canonical(*m, *c))))
                .unwrap_or(0);
            group.push(ids.remove(pick));
        }
        groups.push(group);
    }
    (groups, ids)
}

fn groups_conflict(a: &[i64], b: &[i64], played: &HashSet<(i64, i64)>) -> bool {
    a.iter().any(|x| b.iter().any(|y| played.contains(&canonical(*x, *y))))
}

/// Emparelha equipas por força, evitando confrontos repetidos ao nível de jogador.
pub fn pair_groups(
    groups: &[Vec<i64>],
    wins: &HashMap<i64, u32>,
    played: &HashSet<(i64, i64)>,
) -> (Vec<(Vec<i64>, Vec<i64>)>, Option<Vec<i64>>) {
    let strength = |g: &Vec<i64>| -> u32 {
        g.iter().map(|id| wins.get(id).copied().unwrap_or(0)).sum()
    };
    let mut sorted: Vec<Vec<i64>> = groups.to_vec();
    sorted.sort_by(|a, b| strength(b).cmp(&strength(a)));
    let bye = if sorted.len() % 2 == 1 { sorted.pop() } else { None };
    let mut out = Vec::new();
    while sorted.len() >= 2 {
        let a = sorted.remove(0);
        let idx = sorted.iter().position(|b| !groups_conflict(&a, b, played)).unwrap_or(0);
        let b = sorted.remove(idx);
        out.push((a, b));
    }
    (out, bye)
}

/// Emparelhamento por nível (suíço) para equipas persistentes.
pub fn pair_by_level(teams: &[Team], played: &HashSet<(i64, i64)>) -> (Vec<(i64, i64)>, Option<i64>) {
    let mut sorted = teams.to_vec();
    sorted.sort_by(|a, b| {
        b.wins.cmp(&a.wins)
            .then_with(|| {
                let ad = a.points_for.saturating_add(1000).saturating_sub(a.points_against);
                let bd = b.points_for.saturating_add(1000).saturating_sub(b.points_against);
                bd.cmp(&ad)
            })
            .then_with(|| b.id.cmp(&a.id))
    });
    let mut avail: Vec<i64> = sorted.iter().map(|t| t.id).collect();
    let bye = if avail.len() % 2 == 1 { avail.pop() } else { None };
    (match_without_rematch(&avail, played), bye)
}

fn match_without_rematch(teams: &[i64], played: &HashSet<(i64, i64)>) -> Vec<(i64, i64)> {
    fn backtrack(avail: &mut Vec<i64>, played: &HashSet<(i64, i64)>, out: &mut Vec<(i64, i64)>) -> bool {
        if avail.is_empty() { return true; }
        let a = avail.remove(0);
        for i in 0..avail.len() {
            let b = avail[i];
            if !played.contains(&canonical(a, b)) {
                avail.remove(i);
                out.push((a, b));
                if backtrack(avail, played, out) { return true; }
                out.pop();
                avail.insert(i, b);
            }
        }
        avail.insert(0, a);
        false
    }
    let mut avail = teams.to_vec();
    let mut out = Vec::new();
    if backtrack(&mut avail, played, &mut out) { return out; }
    let mut avail = teams.to_vec();
    while avail.len() >= 2 {
        let a = avail.remove(0);
        let idx = avail.iter().position(|&b| !played.contains(&canonical(a, b))).unwrap_or(0);
        let b = avail.remove(idx);
        out.push((a, b));
    }
    out
}

// ==================== BRACKET ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BracketMatch {
    pub round: u32,
    pub position: u32,
    pub team_a_id: Option<i64>,
    pub team_b_id: Option<i64>,
    pub winner_id: Option<i64>,
}

pub fn bracket_rounds(n: usize) -> u32 {
    if n < 2 { return 0; }
    (n.next_power_of_two() as f64).log2().round() as u32
}

pub fn bracket_slots(bracket_size: usize, round: u32) -> usize {
    if round == 0 { return 0; }
    bracket_size >> round
}

pub fn generate_bracket(participants: &[i64]) -> Vec<BracketMatch> {
    let n = participants.len();
    if n < 2 { return Vec::new(); }
    let size = n.next_power_of_two();
    let mut seeded: Vec<Option<i64>> = participants.iter().map(|&p| Some(p)).collect();
    for _ in 0..(size - n) { seeded.push(None); }
    let mut out = Vec::new();
    for i in 0..(size / 2) {
        let a = seeded[i];
        let b = seeded[size - 1 - i];
        out.push(BracketMatch {
            round: 1,
            position: i as u32,
            team_a_id: a,
            team_b_id: b,
            winner_id: match (a, b) {
                (Some(_), None) => a,
                (None, Some(_)) => b,
                _ => None,
            },
        });
    }
    out
}

pub fn propagate_bracket_winner(
    conn: &rusqlite::Connection,
    tournament_id: i64,
    match_id: i64,
    winner_team_id: i64,
) -> Result<(), DbError> {
    use rusqlite::params;
    let (round, position): (u32, i64) = conn.query_row(
        "SELECT round, COALESCE(bracket_position, table_no) FROM matches WHERE id = ?1",
        params![match_id], |r| Ok((r.get(0)?, r.get(1)?)),
    ).optional()?.ok_or(DbError::NotFound)?;

    let max_round: u32 = conn.query_row(
        "SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1",
        params![tournament_id], |r| r.get(0),
    )?;
    if round >= max_round { return Ok(()); }

    let next_match: i64 = conn.query_row(
        "SELECT id FROM matches WHERE tournament_id = ?1 AND round = ?2
           AND COALESCE(bracket_position, table_no) = ?3",
        params![tournament_id, round + 1, position / 2], |r| r.get(0),
    ).optional()?.ok_or_else(|| DbError::Validation(format!(
        "Quadro inconsistente: falta o jogo da ronda {} posição {}", round + 1, position / 2
    )))?;

    let slot = if position % 2 == 0 { "team_a_id" } else { "team_b_id" };
    conn.execute(&format!("UPDATE matches SET {} = ?1 WHERE id = ?2", slot),
        params![winner_team_id, next_match])?;
    Ok(())
}

// ==================== ROUND ROBIN ====================

pub fn generate_round_robin(participants: &[i64]) -> Vec<(u32, i64, Option<i64>)> {
    let n = participants.len();
    if n < 2 { return Vec::new(); }
    let mut ids: Vec<Option<i64>> = participants.iter().map(|&p| Some(p)).collect();
    if n % 2 == 1 { ids.push(None); }
    let total = ids.len();
    let mut schedule = Vec::new();
    for round in 0..(total - 1) {
        for m in 0..(total / 2) {
            let (a, b) = if m == 0 { (ids[0], ids[total - 1]) } else { (ids[m], ids[total - 1 - m]) };
            match (a, b) {
                (Some(x), Some(y)) => schedule.push((round as u32 + 1, x, Some(y))),
                (Some(x), None) => schedule.push((round as u32 + 1, x, None)),
                (None, Some(y)) => schedule.push((round as u32 + 1, y, None)),
                _ => {}
            }
        }
        let last = ids.pop().unwrap();
        ids.insert(1, last);
    }
    schedule
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team(id: i64, wins: u32) -> Team {
        Team { id, tournament_id: 1, name: None, player_a_id: id, player_b_id: Some(id + 100),
            round_formed: Some(1), wins, losses: 0, draws: 0, points_for: 0, points_against: 0 }
    }
    fn player(id: i64, wins: u32) -> Player {
        Player { id, tournament_id: 1, name: format!("p{}", id), wins, losses: 0, draws: 0, points_for: 0, points_against: 0 }
    }

    #[test]
    fn shuffle_deterministic() {
        let mut a: Vec<i32> = (0..20).collect();
        let mut b = a.clone();
        shuffle(&mut a, 42); shuffle(&mut b, 42);
        assert_eq!(a, b);
        shuffle(&mut b, 43);
        assert_ne!(a, b);
    }

    #[test]
    fn league_points_math() { assert_eq!(league_points(3, 2), 11); }

    #[test]
    fn form_teams_of_five_with_22_players() {
        let players: Vec<Player> = (1..=22).map(|i| player(i, 0)).collect();
        let (groups, loose) = form_teams(&players, 5, 7, &HashSet::new());
        assert_eq!(groups.len(), 4);
        assert_eq!(loose.len(), 2);
        let mut seen = HashSet::new();
        for g in &groups { assert_eq!(g.len(), 5); for id in g { assert!(seen.insert(*id)); } }
    }

    #[test]
    fn form_teams_of_eleven_with_22_players() {
        let players: Vec<Player> = (1..=22).map(|i| player(i, 0)).collect();
        let (groups, loose) = form_teams(&players, 11, 3, &HashSet::new());
        assert_eq!(groups.len(), 2);
        assert!(loose.is_empty());
    }

    #[test]
    fn form_teams_avoids_repeated_partners() {
        let players: Vec<Player> = (1..=8).map(|i| player(i, 0)).collect();
        let mut avoid = HashSet::new();
        for a in 1..=8 { for b in (a + 1)..=8 { avoid.insert(canonical(a, b)); } }
        avoid.remove(&canonical(1, 2));
        let (groups, _) = form_teams(&players, 2, 9, &avoid);
        let mut found = false;
        for g in &groups { if g.contains(&1) && g.contains(&2) { found = true; } }
        assert!(found);
    }

    #[test]
    fn pair_groups_covers_all_and_byes_odd() {
        let groups: Vec<Vec<i64>> = vec![vec![1, 2], vec![3, 4], vec![5, 6]];
        let wins = HashMap::new();
        let (pairs, bye) = pair_groups(&groups, &wins, &HashSet::new());
        assert_eq!(pairs.len(), 1);
        assert!(bye.is_some());
    }

    #[test]
    fn pair_by_level_even_covers_all() {
        let teams: Vec<Team> = (1..=8).map(|i| team(i, 0)).collect();
        let (pairs, bye) = pair_by_level(&teams, &HashSet::new());
        assert_eq!(pairs.len(), 4);
        assert!(bye.is_none());
    }

    #[test]
    fn pair_by_level_avoids_rematch() {
        let teams = vec![team(1, 1), team(2, 1), team(3, 1), team(4, 1)];
        let mut played = HashSet::new();
        played.insert(canonical(1, 2));
        let (pairs, _) = pair_by_level(&teams, &played);
        for (a, b) in pairs { assert!(!played.contains(&canonical(a, b))); }
    }

    #[test]
    fn bracket_shape_and_byes() {
        assert_eq!(bracket_rounds(4), 2);
        assert_eq!(bracket_slots(4, 1), 2);
        assert_eq!(bracket_slots(4, 2), 1);
        let b = generate_bracket(&[1, 2, 3]);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].winner_id, Some(1));
        assert_eq!(bracket_rounds(5), 3);
    }

    #[test]
    fn round_robin_even_and_odd() {
        let s = generate_round_robin(&[1, 2, 3, 4]);
        assert_eq!(s.len(), 6);
        let mut pairs = HashSet::new();
        for (_, a, b) in s { pairs.insert(canonical(a, b.unwrap())); }
        assert_eq!(pairs.len(), 6);
        let odd = generate_round_robin(&[1, 2, 3]);
        assert_eq!(odd.iter().filter(|(_, _, b)| b.is_none()).count(), 3);
    }
}