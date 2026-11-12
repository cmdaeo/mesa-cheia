use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const TARGET_WINS_DEFAULT: u32 = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Player {
    pub id: i64,
    pub tournament_id: i64,
    pub name: String,
    pub wins: u32,
    pub losses: u32,
    pub points_for: u32,
    pub points_against: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Team {
    pub id: i64,
    pub tournament_id: i64,
    pub player_a_id: i64,
    pub player_b_id: Option<i64>,
    pub round_formed: Option<u32>,
    pub wins: u32,
    pub losses: u32,
    pub points_for: u32,
    pub points_against: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Match {
    pub id: i64,
    pub tournament_id: i64,
    pub round: u32,
    pub table_no: u32,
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

pub fn shuffle<T>(slice: &mut [T], seed: u64) {
    let mut state = seed;
    for i in (1..slice.len()).rev() {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let j = (state as usize) % (i + 1);
        slice.swap(i, j);
    }
}

/// Emparelhamento por nível (suíço) - usado nos Modos 1 e 2.
pub fn pair_by_level(
    teams: &[Team],
    played: &HashSet<(i64, i64)>,
) -> (Vec<(i64, i64)>, Option<i64>) {
    let mut sorted = teams.to_vec();
    sorted.sort_by(|a, b| {
        b.wins
            .cmp(&a.wins)
            .then_with(|| (b.points_for + 100).saturating_sub(b.points_against)
                .cmp(&(a.points_for + 100).saturating_sub(a.points_against)))
            .then_with(|| b.id.cmp(&a.id))
    });

    let mut avail: Vec<i64> = sorted.iter().map(|t| t.id).collect();
    let mut pairs = Vec::new();
    let mut bye = None;

    if avail.len() % 2 == 1 {
        bye = avail.pop();
    }

    while avail.len() >= 2 {
        let a = avail.remove(0);
        let idx = avail
            .iter()
            .position(|&b| !played.contains(&canonical(a, b)))
            .unwrap_or(0);
        let b = avail.remove(idx);
        pairs.push((a, b));
    }

    (pairs, bye)
}

/// Emparelhamento rotativo - usado no Modo 3.
pub fn pair_rotating(
    players: &[Player],
    partnerships: &HashSet<(i64, i64)>,
    played_against: &HashSet<(i64, i64)>,
    seed: u64,
) -> (Vec<((i64, i64), (i64, i64))>, Option<(i64, i64)>) {
    let mut sorted = players.to_vec();
    sorted.sort_by(|a, b| {
        b.wins
            .cmp(&a.wins)
            .then_with(|| b.id.cmp(&a.id))
    });

    let mut avail: Vec<i64> = sorted.iter().map(|p| p.id).collect();
    let mut teams: Vec<(i64, i64)> = Vec::new();
    let mut bye_team = None;

    let mut state = seed;
    while avail.len() >= 2 {
        let a = avail.remove(0);
        let mut idx = avail
            .iter()
            .position(|&b| !partnerships.contains(&canonical(a, b)))
            .unwrap_or(0);
        
        // Se houver empate na escolha, usa a seed para desempatar
        if idx == 0 && avail.len() > 1 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            idx = (state as usize) % avail.len();
        }
        
        let b = avail.remove(idx);
        teams.push((a, b));
    }
    if !avail.is_empty() {
        let _ = avail.pop();
    }

    let strength = |pair: &(i64, i64)| -> u32 {
        let wa = players.iter().find(|p| p.id == pair.0).map(|p| p.wins).unwrap_or(0);
        let wb = players.iter().find(|p| p.id == pair.1).map(|p| p.wins).unwrap_or(0);
        wa + wb
    };
    teams.sort_by(|a, b| strength(b).cmp(&strength(a)));

    let mut avail_teams: Vec<(i64, i64)> = teams;
    let mut pairs = Vec::new();
    if avail_teams.len() % 2 == 1 {
        bye_team = avail_teams.pop();
    }
    while avail_teams.len() >= 2 {
        let a = avail_teams.remove(0);
        let idx = avail_teams
            .iter()
            .position(|b| !teams_played_before(&a, b, played_against))
            .unwrap_or(0);
        let b = avail_teams.remove(idx);
        pairs.push((a, b));
    }

    (pairs, bye_team)
}

fn teams_played_before(a: &(i64, i64), b: &(i64, i64), played: &HashSet<(i64, i64)>) -> bool {
    played.contains(&canonical(a.0, b.0))
        || played.contains(&canonical(a.0, b.1))
        || played.contains(&canonical(a.1, b.0))
        || played.contains(&canonical(a.1, b.1))
}

pub fn canonical(a: i64, b: i64) -> (i64, i64) {
    if a < b { (a, b) } else { (b, a) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team(id: i64, wins: u32) -> Team {
        Team {
            id,
            tournament_id: 1,
            player_a_id: id,
            player_b_id: Some(id + 100),
            round_formed: Some(1),
            wins,
            losses: 0,
            points_for: 0,
            points_against: 0,
        }
    }

    fn player(id: i64, wins: u32) -> Player {
        Player {
            id,
            tournament_id: 1,
            name: format!("p{}", id),
            wins,
            losses: 0,
            points_for: 0,
            points_against: 0,
        }
    }

    #[test]
    fn shuffle_is_deterministic_for_same_seed() {
        let mut a: Vec<i32> = (0..20).collect();
        let mut b: Vec<i32> = (0..20).collect();
        shuffle(&mut a, 42);
        shuffle(&mut b, 42);
        assert_eq!(a, b);
    }

    #[test]
    fn shuffle_differs_for_diff_seed() {
        let mut a: Vec<i32> = (0..20).collect();
        let mut b: Vec<i32> = (0..20).collect();
        shuffle(&mut a, 1);
        shuffle(&mut b, 2);
        assert_ne!(a, b);
    }

    #[test]
    fn canonical_is_symmetric() {
        assert_eq!(canonical(3, 7), canonical(7, 3));
        assert_eq!(canonical(3, 7), (3, 7));
    }

    #[test]
    fn pair_by_level_covers_everyone_once_even() {
        let teams: Vec<Team> = (1..=8).map(|i| team(i, 0)).collect();
        let played = HashSet::new();
        let (pairs, bye) = pair_by_level(&teams, &played);
        assert_eq!(pairs.len(), 4);
        assert!(bye.is_none());

        let mut seen = std::collections::HashSet::new();
        for (a, b) in &pairs {
            assert_ne!(a, b);
            assert!(seen.insert(*a));
            assert!(seen.insert(*b));
        }
        assert_eq!(seen.len(), 8);
    }

    #[test]
    fn pair_by_level_handles_odd_with_bye() {
        let teams: Vec<Team> = (1..=7).map(|i| team(i, 0)).collect();
        let played = HashSet::new();
        let (pairs, bye) = pair_by_level(&teams, &played);
        assert_eq!(pairs.len(), 3);
        assert!(bye.is_some());
        // bye não pode aparecer nos pares
        let bye_id = bye.unwrap();
        for (a, b) in &pairs {
            assert_ne!(*a, bye_id);
            assert_ne!(*b, bye_id);
        }
    }

    #[test]
    fn pair_by_level_avoids_rematch_when_possible() {
        let teams = vec![team(1, 1), team(2, 1), team(3, 1), team(4, 1)];
        let mut played = HashSet::new();
        played.insert(canonical(1, 2));
        let (pairs, _) = pair_by_level(&teams, &played);
        for (a, b) in &pairs {
            assert!(
                !played.contains(&canonical(*a, *b)),
                "rematch {} vs {} não evitado",
                a,
                b
            );
        }
    }

    #[test]
    fn pair_rotating_covers_everyone_once_even() {
        let players: Vec<Player> = (1..=8).map(|i| player(i, 0)).collect();
        let partnerships = HashSet::new();
        let played = HashSet::new();
        let (pairs, bye) = pair_rotating(&players, &partnerships, &played, 123);

        assert_eq!(pairs.len(), 2);
        assert!(bye.is_none());

        let mut seen = std::collections::HashSet::new();
        for ((a1, a2), (b1, b2)) in &pairs {
            for id in [*a1, *a2, *b1, *b2] {
                assert!(seen.insert(id), "jogador {} apareceu 2×", id);
            }
        }
        assert_eq!(seen.len(), 8);
    }

    #[test]
    fn pair_rotating_is_deterministic_for_same_seed() {
        let players: Vec<Player> = (1..=8).map(|i| player(i, 0)).collect();
        let partnerships = HashSet::new();
        let played = HashSet::new();
        let (p1, _) = pair_rotating(&players, &partnerships, &played, 7);
        let (p2, _) = pair_rotating(&players, &partnerships, &played, 7);
        assert_eq!(p1, p2);
    }

    #[test]
    fn pair_rotating_avoids_repeated_partnership_when_possible() {
        let players: Vec<Player> = (1..=4).map(|i| player(i, 0)).collect();
        let mut partnerships = HashSet::new();
        partnerships.insert(canonical(1, 2)); // já foram parceiros
        let played = HashSet::new();
        let (pairs, _) = pair_rotating(&players, &partnerships, &played, 0);
        for ((a1, a2), (b1, b2)) in &pairs {
            assert!(!partnerships.contains(&canonical(*a1, *a2)));
            assert!(!partnerships.contains(&canonical(*b1, *b2)));
        }
    }
}