use crate::db::{AppDb, DbError};
use crate::engine::*;
use crate::presets::{self, Preset};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::State;

fn now() -> Result<i64, DbError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .map_err(|_| DbError::TimeError)
}

// ============ PRESETS ============

#[tauri::command]
pub fn list_presets() -> Vec<Preset> {
    presets::all()
}

// ============ TOURNAMENTS ============

#[derive(Debug, Serialize)]
pub struct Tournament {
    pub id: i64,
    pub preset_id: String,
    pub name: String,
    pub mode: String,
    pub status: String,
    pub config_json: String,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    pub seed: u64,
}

#[derive(Debug, Deserialize)]
pub struct CreateTournamentInput {
    pub preset_id: String,
    pub name: String,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub target_wins: Option<u32>,
}

const VALID_MODES: [&str; 5] = ["fixed_pairs", "random_once", "rotating", "knockout", "league"];

#[tauri::command]
pub fn create_tournament(
    db: State<AppDb>,
    input: CreateTournamentInput,
) -> Result<Tournament, DbError> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(DbError::Validation("Nome não pode estar vazio".into()));
    }

    let preset = presets::all()
        .into_iter()
        .find(|p| p.id == input.preset_id)
        .ok_or_else(|| {
            DbError::Validation(format!("Preset desconhecido: {}", input.preset_id))
        })?;

    let mode = input.mode.unwrap_or_else(|| preset.mode.clone());
    if !VALID_MODES.contains(&mode.as_str()) {
        return Err(DbError::Validation(format!("Modo inválido: {}", mode)));
    }

    let target_wins = input.target_wins.unwrap_or(TARGET_WINS_DEFAULT);
    if !(1..=100).contains(&target_wins) {
        return Err(DbError::Validation(
            "Vitórias para ganhar deve estar entre 1 e 100".into(),
        ));
    }

    let created_at = now()?;
    let config = serde_json::json!({ "target_wins": target_wins }).to_string();
    let seed: u64 = (uuid::Uuid::new_v4().as_u128() as u64) & 0x7FFF_FFFF_FFFF_FFFF;

    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO tournaments (preset_id, name, mode, status, config_json, created_at, seed)
         VALUES (?1, ?2, ?3, 'registration', ?4, ?5, ?6)",
        params![preset.id, name, mode, config, created_at, seed],
    )?;
    let id = tx.last_insert_rowid();
    tx.commit()?;

    Ok(Tournament {
        id,
        preset_id: preset.id,
        name: name.into(),
        mode,
        status: "registration".into(),
        config_json: config,
        created_at,
        finished_at: None,
        seed,
    })
}

#[tauri::command]
pub fn get_tournament(db: State<AppDb>, id: i64) -> Result<Tournament, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    conn.query_row(
        "SELECT id, preset_id, name, mode, status, config_json, created_at, finished_at, seed
         FROM tournaments WHERE id = ?1",
        params![id],
        |r| {
            Ok(Tournament {
                id: r.get(0)?,
                preset_id: r.get(1)?,
                name: r.get(2)?,
                mode: r.get(3)?,
                status: r.get(4)?,
                config_json: r.get(5)?,
                created_at: r.get(6)?,
                finished_at: r.get(7)?,
                seed: r.get(8)?,
            })
        },
    )
    .optional()?
    .ok_or(DbError::NotFound)
}

#[tauri::command]
pub fn list_tournaments(db: State<AppDb>) -> Result<Vec<Tournament>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let mut stmt = conn.prepare(
        "SELECT id, preset_id, name, mode, status, config_json, created_at, finished_at, seed
         FROM tournaments ORDER BY created_at DESC LIMIT 200",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Tournament {
            id: r.get(0)?,
            preset_id: r.get(1)?,
            name: r.get(2)?,
            mode: r.get(3)?,
            status: r.get(4)?,
            config_json: r.get(5)?,
            created_at: r.get(6)?,
            finished_at: r.get(7)?,
            seed: r.get(8)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

#[tauri::command]
pub fn delete_tournament(db: State<AppDb>, id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let tx = conn.unchecked_transaction()?;
    let n = tx.execute("DELETE FROM tournaments WHERE id = ?1", params![id])?;
    tx.commit()?;
    if n == 0 {
        return Err(DbError::NotFound);
    }
    Ok(())
}

// ============ PLAYERS ============

#[tauri::command]
pub fn add_player(
    db: State<AppDb>,
    tournament_id: i64,
    name: String,
) -> Result<Player, DbError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(DbError::Validation("Nome vazio".into()));
    }
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;

    let (exists, status): (bool, String) = conn
        .query_row(
            "SELECT 1, status FROM tournaments WHERE id = ?1",
            params![tournament_id],
            |r| Ok((true, r.get::<_, String>(1)?)),
        )
        .optional()?
        .unwrap_or((false, String::new()));
    if !exists {
        return Err(DbError::NotFound);
    }
    if status == "finished" || status == "aborted" {
        return Err(DbError::Validation("Torneio já terminou".into()));
    }

    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO players (tournament_id, name) VALUES (?1, ?2)",
        params![tournament_id, name],
    )?;
    let id = tx.last_insert_rowid();
    crate::db::audit(&tx, "admin", "add_player", "player", Some(id), Some(name));
    tx.commit()?;

    Ok(Player {
        id,
        tournament_id,
        name: name.into(),
        wins: 0,
        losses: 0,
        points_for: 0,
        points_against: 0,
    })
}

#[tauri::command]
pub fn list_players(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Player>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let mut stmt = conn.prepare(
        "SELECT id, tournament_id, name, wins, losses, points_for, points_against
         FROM players WHERE tournament_id = ?1 ORDER BY name",
    )?;
    let rows = stmt.query_map(params![tournament_id], |r| {
        Ok(Player {
            id: r.get(0)?,
            tournament_id: r.get(1)?,
            name: r.get(2)?,
            wins: r.get(3)?,
            losses: r.get(4)?,
            points_for: r.get(5)?,
            points_against: r.get(6)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

#[tauri::command]
pub fn add_team_pair(
    db: State<AppDb>,
    tournament_id: i64,
    player_a_name: String,
    player_b_name: String,
) -> Result<TeamWithPlayers, DbError> {
    let a = player_a_name.trim();
    let b = player_b_name.trim();
    if a.is_empty() || b.is_empty() {
        return Err(DbError::Validation("Ambos os nomes são obrigatórios".into()));
    }
    if a.eq_ignore_ascii_case(b) {
        return Err(DbError::Validation("Nomes têm de ser diferentes".into()));
    }

    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;

    let (mode, status): (String, String) = conn
        .query_row(
            "SELECT mode, status FROM tournaments WHERE id = ?1",
            params![tournament_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or(DbError::NotFound)?;

    if mode != "fixed_pairs" {
        return Err(DbError::Validation(
            "Esta operação só existe em torneios de Duplas Fixas".into(),
        ));
    }
    if status != "registration" {
        return Err(DbError::Validation("Torneio já arrancou".into()));
    }

    let tx = conn.unchecked_transaction()?;

    tx.execute(
        "INSERT INTO players (tournament_id, name) VALUES (?1, ?2)",
        params![tournament_id, a],
    )?;
    let pa = tx.last_insert_rowid();

    tx.execute(
        "INSERT INTO players (tournament_id, name) VALUES (?1, ?2)",
        params![tournament_id, b],
    )?;
    let pb = tx.last_insert_rowid();

    tx.execute(
        "INSERT INTO teams (tournament_id, player_a_id, player_b_id, round_formed)
         VALUES (?1, ?2, ?3, 1)",
        params![tournament_id, pa, pb],
    )?;
    let team_id = tx.last_insert_rowid();

    tx.commit()?;

    Ok(TeamWithPlayers {
        team: Team {
            id: team_id,
            tournament_id,
            player_a_id: pa,
            player_b_id: Some(pb),
            round_formed: Some(1),
            wins: 0,
            losses: 0,
            points_for: 0,
            points_against: 0,
        },
        player_a_name: a.into(),
        player_b_name: Some(b.into()),
    })
}

// ============ START TOURNAMENT / ROUNDS ============

#[tauri::command]
pub fn start_tournament(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Match>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    start_tournament_impl(&conn, tournament_id)
}

pub fn start_tournament_impl(
    conn: &rusqlite::Connection,
    tournament_id: i64,
) -> Result<Vec<Match>, DbError> {
    let (mode, status, seed): (String, String, u64) = conn
        .query_row(
            "SELECT mode, status, seed FROM tournaments WHERE id = ?1",
            params![tournament_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or(DbError::NotFound)?;

    if status != "registration" {
        return Err(DbError::Validation("Torneio já arrancou".into()));
    }

    let players = load_players(conn, tournament_id)?;
    if players.len() < 4 {
        return Err(DbError::Validation("São precisos pelo menos 4 jogadores".into()));
    }

    let tx = conn.unchecked_transaction()?;

    match mode.as_str() {
        "fixed_pairs" => {
            let existing = load_teams(&tx, tournament_id)?;
            if existing.len() < 2 {
                return Err(DbError::Validation(
                    "Precisas de pelo menos 2 duplas inscritas".into(),
                ));
            }
        }
        "random_once" => {
            if players.len() % 2 != 0 {
                return Err(DbError::Validation("Número par de jogadores necessário".into()));
            }
            let mut shuffled = players.clone();
            shuffle(&mut shuffled, seed);
            for chunk in shuffled.chunks(2) {
                tx.execute(
                    "INSERT INTO teams (tournament_id, player_a_id, player_b_id, round_formed)
                     VALUES (?1, ?2, ?3, 1)",
                    params![tournament_id, chunk[0].id, chunk[1].id],
                )?;
            }
        }
        "rotating" => {
            if players.len() % 2 != 0 {
                return Err(DbError::Validation("Número par de jogadores necessário".into()));
            }
            let mut sorted = players.clone();
            sorted.sort_by_key(|p| std::cmp::Reverse(p.id));
            let mut avail: Vec<i64> = sorted.iter().map(|p| p.id).collect();
            while avail.len() >= 2 {
                let a = avail.remove(0);
                let b = avail.remove(0);
                tx.execute(
                    "INSERT INTO teams (tournament_id, player_a_id, player_b_id, round_formed)
                     VALUES (?1, ?2, ?3, 1)",
                    params![tournament_id, a, b],
                )?;
                let team_id = tx.last_insert_rowid();
                tx.execute(
                    "INSERT INTO partnerships (tournament_id, player_a_id, player_b_id, round, team_id)
                     VALUES (?1, ?2, ?3, 1, ?4)",
                    params![tournament_id, a, b, team_id],
                )?;
            }
        }
        _ => {
            return Err(DbError::Validation(format!(
                "Modo {} ainda não implementado",
                mode
            )))
        }
    }

    let teams = load_teams(&tx, tournament_id)?;
    let played: HashSet<(i64, i64)> = HashSet::new();
    let (pairs, bye) = pair_by_level(&teams, &played);

    let mut out = Vec::new();
    for (a, b) in pairs {
        tx.execute(
            "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status)
             VALUES (?1, 1, 0, ?2, ?3, 'draft')",
            params![tournament_id, a, b],
        )?;
        out.push(Match {
            id: tx.last_insert_rowid(),
            tournament_id,
            round: 1,
            table_no: 0,
            team_a_id: a,
            team_b_id: Some(b),
            score_a: None,
            score_b: None,
            result_type: None,
            status: "draft".into(),
            started_at: None,
            finished_at: None,
            assigned_at: None,
        });
    }
    if let Some(b) = bye {
        tx.execute(
            "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, score_a, status, result_type)
             VALUES (?1, 1, 0, ?2, NULL, 1, 'finished', 'bye')",
            params![tournament_id, b],
        )?;
        tx.execute("UPDATE teams SET wins = wins + 1 WHERE id = ?1", params![b])?;
    }

    tx.execute(
        "UPDATE tournaments SET status = 'running' WHERE id = ?1",
        params![tournament_id],
    )?;
    tx.commit()?;

    Ok(out)
}

#[tauri::command]
pub fn revert_result(db: State<AppDb>, match_id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    revert_result_impl(&conn, match_id)
}

pub fn revert_result_impl(
    conn: &rusqlite::Connection,
    match_id: i64,
) -> Result<(), DbError> {
    let (tournament_id, round, team_a_id, team_b_id, sa, sb, status, mode) = conn
        .query_row(
            "SELECT m.tournament_id, m.round, m.team_a_id, m.team_b_id,
                    m.score_a, m.score_b, m.status, t.mode
             FROM matches m JOIN tournaments t ON t.id = m.tournament_id
             WHERE m.id = ?1",
            params![match_id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, u32>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, Option<u32>>(4)?,
                    r.get::<_, Option<u32>>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, String>(7)?,
                ))
            },
        )
        .optional()?
        .ok_or(DbError::NotFound)?;

    if status != "finished" {
        return Err(DbError::Validation(
            "Só podes reverter resultados já lançados".into(),
        ));
    }

    let sa = sa.ok_or(DbError::Validation("Sem pontuação".into()))?;
    let sb = sb.ok_or(DbError::Validation("Sem pontuação".into()))?;
    let team_b_id = team_b_id.ok_or(DbError::Validation("Sem adversário".into()))?;

    let max_round: u32 = conn.query_row(
        "SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1",
        params![tournament_id],
        |r| r.get(0),
    )?;
    if round != max_round {
        return Err(DbError::Validation(
            "Só podes reverter resultados da última ronda".into(),
        ));
    }

    let tx = conn.unchecked_transaction()?;

    if sa > sb {
        tx.execute(
            "UPDATE teams SET wins = wins - 1, points_for = points_for - ?1, points_against = points_against - ?2 WHERE id = ?3",
            params![sa, sb, team_a_id],
        )?;
        tx.execute(
            "UPDATE teams SET losses = losses - 1, points_for = points_for - ?1, points_against = points_against - ?2 WHERE id = ?3",
            params![sb, sa, team_b_id],
        )?;
    } else if sb > sa {
        tx.execute(
            "UPDATE teams SET wins = wins - 1, points_for = points_for - ?1, points_against = points_against - ?2 WHERE id = ?3",
            params![sb, sa, team_b_id],
        )?;
        tx.execute(
            "UPDATE teams SET losses = losses - 1, points_for = points_for - ?1, points_against = points_against - ?2 WHERE id = ?3",
            params![sa, sb, team_a_id],
        )?;
    }

    if mode == "rotating" {
        let mut info = Vec::new();
        for team_id in [team_a_id, team_b_id] {
            let (pa, pb): (i64, Option<i64>) = tx.query_row(
                "SELECT player_a_id, player_b_id FROM teams WHERE id = ?1",
                params![team_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            info.push((pa, pb));
        }
        let (pa, pb) = info[0];
        let (pc, pd) = info[1];
        let pb = pb.ok_or(DbError::Validation("Dupla incompleta".into()))?;
        let pd = pd.ok_or(DbError::Validation("Dupla incompleta".into()))?;

        let undo = |id: i64, wins: u32, losses: u32, pf: u32, pa: u32| -> Result<(), DbError> {
            tx.execute(
                "UPDATE players
                 SET wins = wins - ?1, losses = losses - ?2,
                     points_for = points_for - ?3, points_against = points_against - ?4
                 WHERE id = ?5",
                params![wins, losses, pf, pa, id],
            )?;
            Ok(())
        };

        if sa > sb {
            undo(pa, 1, 0, sa, sb)?;
            undo(pb, 1, 0, sa, sb)?;
            undo(pc, 0, 1, sb, sa)?;
            undo(pd, 0, 1, sb, sa)?;
        } else if sb > sa {
            undo(pc, 1, 0, sb, sa)?;
            undo(pd, 1, 0, sb, sa)?;
            undo(pa, 0, 1, sa, sb)?;
            undo(pb, 0, 1, sa, sb)?;
        }
    }

    tx.execute(
        "UPDATE matches
         SET score_a = NULL, score_b = NULL, result_type = NULL,
             status = 'pending', finished_at = NULL
         WHERE id = ?1",
        params![match_id],
    )?;

    tx.commit()?;
    Ok(())
}

// ============ REGISTER RESULT ============
#[derive(Debug, Deserialize)]
pub struct RegisterResultInput {
    pub match_id: i64,
    pub result_type: String,
    pub winner: Option<String>,
    pub score_a: Option<u32>,
    pub score_b: Option<u32>,
}

#[tauri::command]
pub fn register_result(
    db: State<AppDb>,
    input: RegisterResultInput,
) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    register_result_impl(&conn, input)
}

pub fn register_result_impl(
    conn: &rusqlite::Connection,
    input: RegisterResultInput,
) -> Result<(), DbError> {
    let (_tournament_id, team_a_id, team_b_id, status, mode): (
        i64,
        i64,
        Option<i64>,
        String,
        String,
    ) = conn
        .query_row(
            "SELECT m.tournament_id, m.team_a_id, m.team_b_id, m.status, t.mode
             FROM matches m JOIN tournaments t ON t.id = m.tournament_id
             WHERE m.id = ?1",
            params![input.match_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?
        .ok_or(DbError::NotFound)?;

    if status == "finished" {
        return Err(DbError::Validation("Partida já tem resultado".into()));
    }
    if status == "draft" {
        return Err(DbError::Validation(
            "Atribui uma mesa e começa a partida primeiro".into(),
        ));
    }

    let team_b_id = team_b_id.ok_or(DbError::Validation("Sem adversário".into()))?;

    let winner_is_b = matches!(input.winner.as_deref(), Some("b"));
    let (sa, sb) = match input.result_type.as_str() {
        "bandeira" => if winner_is_b { (0, 120) } else { (120, 0) },
        "capote"   => if winner_is_b { (0, 40) } else { (40, 0) },
        "normal"   => if winner_is_b { (40, 60) } else { (60, 40) },
        "custom"   => {
            let a = input.score_a.ok_or(DbError::Validation("score_a obrigatório".into()))?;
            let b = input.score_b.ok_or(DbError::Validation("score_b obrigatório".into()))?;
            if a == b {
                return Err(DbError::Validation("Resultado não pode ser empate".into()));
            }
            if a > 200 || b > 200 {
                return Err(DbError::Validation("Pontuação máxima é 200".into()));
            }
            (a, b)
        }
        _ => return Err(DbError::Validation("Tipo inválido".into())),
    };

    let finished = now()?;
    let tx = conn.unchecked_transaction()?;

    tx.execute(
        "UPDATE matches SET score_a = ?1, score_b = ?2, result_type = ?3, status = 'finished', finished_at = ?4
         WHERE id = ?5",
        params![sa, sb, input.result_type, finished, input.match_id],
    )?;

    let winner = if sa > sb {
        Some(team_a_id)
    } else if sb > sa {
        Some(team_b_id)
    } else {
        None
    };
    let loser = if sa > sb {
        Some(team_b_id)
    } else if sb > sa {
        Some(team_a_id)
    } else {
        None
    };

    if let Some(w) = winner {
        tx.execute(
            "UPDATE teams SET wins = wins + 1, points_for = points_for + ?1, points_against = points_against + ?2 WHERE id = ?3",
            params![sa.max(sb), sa.min(sb), w],
        )?;
    }
    if let Some(l) = loser {
        tx.execute(
            "UPDATE teams SET losses = losses + 1, points_for = points_for + ?1, points_against = points_against + ?2 WHERE id = ?3",
            params![sa.min(sb), sa.max(sb), l],
        )?;
    }

    if mode == "rotating" {
        let mut players = Vec::new();
        for team_id in [team_a_id, team_b_id] {
            let (pa, pb): (i64, Option<i64>) = tx.query_row(
                "SELECT player_a_id, player_b_id FROM teams WHERE id = ?1",
                params![team_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            players.push((pa, pb));
        }
        let (pa, pb) = players[0];
        let (pc, pd) = players[1];
        let pb = pb.ok_or(DbError::Validation("Dupla incompleta".into()))?;
        let pd = pd.ok_or(DbError::Validation("Dupla incompleta".into()))?;

        let sa_u = sa as u32;
        let sb_u = sb as u32;
        let update =
            |id: i64, wins: u32, losses: u32, pf: u32, pa: u32| -> Result<(), DbError> {
                tx.execute(
                    "UPDATE players SET wins = wins + ?1, losses = losses + ?2, points_for = points_for + ?3, points_against = points_against + ?4 WHERE id = ?5",
                    params![wins, losses, pf, pa, id],
                )?;
                Ok(())
            };
        if sa_u > sb_u {
            update(pa, 1, 0, sa_u, sb_u)?;
            update(pb, 1, 0, sa_u, sb_u)?;
            update(pc, 0, 1, sb_u, sa_u)?;
            update(pd, 0, 1, sb_u, sa_u)?;
        } else if sb_u > sa_u {
            update(pc, 1, 0, sb_u, sa_u)?;
            update(pd, 1, 0, sb_u, sa_u)?;
            update(pa, 0, 1, sa_u, sb_u)?;
            update(pb, 0, 1, sa_u, sb_u)?;
        }
    }

        let winner_is_b = matches!(input.winner.as_deref(), Some("b"));
    let (sa, sb) = match input.result_type.as_str() {
        "bandeira" => if winner_is_b { (0, 120) } else { (120, 0) },
        "capote"   => if winner_is_b { (0, 40) } else { (40, 0) },
        "normal"   => if winner_is_b { (40, 60) } else { (60, 40) },
        "custom"   => {
            let a = input.score_a.ok_or(DbError::Validation("score_a obrigatório".into()))?;
            let b = input.score_b.ok_or(DbError::Validation("score_b obrigatório".into()))?;
            if a == b {
                return Err(DbError::Validation("Resultado não pode ser empate".into()));
            }
            if a > 200 || b > 200 {
                return Err(DbError::Validation("Pontuação máxima é 200".into()));
            }
            (a, b)
        }
        _ => return Err(DbError::Validation("Tipo inválido".into())),
    };

    tx.commit()?;
    Ok(())
}

// ============ NEXT ROUND ============

#[tauri::command]
pub fn next_round(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Match>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    next_round_impl(&conn, tournament_id)
}

pub fn next_round_impl(
    conn: &rusqlite::Connection,
    tournament_id: i64,
) -> Result<Vec<Match>, DbError> {
    let (mode, status, seed, config_json): (String, String, u64, String) = conn
        .query_row(
            "SELECT mode, status, seed, config_json FROM tournaments WHERE id = ?1",
            params![tournament_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or(DbError::NotFound)?;

    let target_wins: u32 = serde_json::from_str::<serde_json::Value>(&config_json)
        .ok()
        .and_then(|v| v.get("target_wins").and_then(|v| v.as_u64()))
        .map(|v| v as u32)
        .unwrap_or(TARGET_WINS_DEFAULT);

    if status != "running" {
        return Err(DbError::Validation("Torneio não está a decorrer".into()));
    }

    // Bloqueia se ainda há partidas não terminadas
    let unfinished: i64 = conn.query_row(
        "SELECT COUNT(*) FROM matches WHERE tournament_id = ?1 AND status != 'finished'",
        params![tournament_id],
        |r| r.get(0),
    )?;
    if unfinished > 0 {
        return Err(DbError::Validation(format!(
            "{} partida(s) por terminar",
            unfinished
        )));
    }

    let current_round: u32 = conn.query_row(
        "SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1",
        params![tournament_id],
        |r| r.get(0),
    )?;

    let finished: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM teams WHERE tournament_id = ?1 AND wins >= ?2)",
        params![tournament_id, target_wins],
        |r| r.get(0),
    )?;
    if finished {
        return Err(DbError::Validation(format!(
            "Torneio terminou - alguém chegou a {} vitórias",
            target_wins
        )));
    }

    let next = current_round + 1;
    let tx = conn.unchecked_transaction()?;

    let mut played: HashSet<(i64, i64)> = HashSet::new();
    {
        let mut stmt = tx.prepare(
            "SELECT team_a_id, team_b_id FROM matches WHERE tournament_id = ?1 AND team_b_id IS NOT NULL",
        )?;
        let rows = stmt.query_map(params![tournament_id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (a, b) = row?;
            played.insert(canonical(a, b));
        }
    }

    let mut out = Vec::new();

    if mode == "rotating" {
        let players = load_players(&tx, tournament_id)?;
        let mut partnerships: HashSet<(i64, i64)> = HashSet::new();
        {
            let mut stmt = tx.prepare(
                "SELECT player_a_id, player_b_id FROM partnerships WHERE tournament_id = ?1",
            )?;
            let rows = stmt.query_map(params![tournament_id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })?;
            for row in rows {
                let (a, b) = row?;
                partnerships.insert(canonical(a, b));
            }
        }

        let (pairs, bye) = pair_rotating(&players, &partnerships, &played, seed.wrapping_add(next as u64));

        for ((a1, a2), (b1, b2)) in pairs {
            tx.execute(
                "INSERT INTO teams (tournament_id, player_a_id, player_b_id, round_formed)
                 VALUES (?1, ?2, ?3, ?4)",
                params![tournament_id, a1, a2, next],
            )?;
            let t1 = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO partnerships (tournament_id, player_a_id, player_b_id, round, team_id)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![tournament_id, a1, a2, next, t1],
            )?;

            tx.execute(
                "INSERT INTO teams (tournament_id, player_a_id, player_b_id, round_formed)
                 VALUES (?1, ?2, ?3, ?4)",
                params![tournament_id, b1, b2, next],
            )?;
            let t2 = tx.last_insert_rowid();
            tx.execute(
                "INSERT INTO partnerships (tournament_id, player_a_id, player_b_id, round, team_id)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![tournament_id, b1, b2, next, t2],
            )?;

            tx.execute(
                "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status)
                 VALUES (?1, ?2, 0, ?3, ?4, 'draft')",
                params![tournament_id, next, t1, t2],
            )?;
            out.push(Match {
                id: tx.last_insert_rowid(),
                tournament_id,
                round: next,
                table_no: 0,
                team_a_id: t1,
                team_b_id: Some(t2),
                score_a: None,
                score_b: None,
                result_type: None,
                status: "draft".into(),
                started_at: None,
                finished_at: None,
                assigned_at: None,
            });
        }
        let _ = bye;
    } else {
        let teams = load_teams(&tx, tournament_id)?;
        let (pairs, bye) = pair_by_level(&teams, &played);

        for (a, b) in pairs {
            tx.execute(
                "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status)
                 VALUES (?1, ?2, 0, ?3, ?4, 'draft')",
                params![tournament_id, next, a, b],
            )?;
            out.push(Match {
                id: tx.last_insert_rowid(),
                tournament_id,
                round: next,
                table_no: 0,
                team_a_id: a,
                team_b_id: Some(b),
                score_a: None,
                score_b: None,
                result_type: None,
                status: "draft".into(),
                started_at: None,
                finished_at: None,
                assigned_at: None,
            });
        }
        if let Some(b) = bye {
            tx.execute(
                "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, score_a, status, result_type)
                 VALUES (?1, ?2, 0, ?3, NULL, 1, 'finished', 'bye')",
                params![tournament_id, next, b],
            )?;
            tx.execute(
                "UPDATE teams SET wins = wins + 1 WHERE id = ?1",
                params![b],
            )?;
        }
    }

    tx.commit()?;
    Ok(out)
}

// ============ LIST MATCHES ============

#[tauri::command]
pub fn list_matches(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Match>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let mut stmt = conn.prepare(
        "SELECT id, tournament_id, round, table_no, team_a_id, team_b_id,
                score_a, score_b, result_type, status, started_at, finished_at, assigned_at
         FROM matches WHERE tournament_id = ?1 ORDER BY round, table_no",
    )?;
    let rows = stmt.query_map(params![tournament_id], |r| {
        Ok(Match {
            id: r.get(0)?,
            tournament_id: r.get(1)?,
            round: r.get(2)?,
            table_no: r.get(3)?,
            team_a_id: r.get(4)?,
            team_b_id: r.get(5)?,
            score_a: r.get(6)?,
            score_b: r.get(7)?,
            result_type: r.get(8)?,
            status: r.get(9)?,
            started_at: r.get(10)?,
            finished_at: r.get(11)?,
            assigned_at: r.get(12)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

// ============ LIST TEAMS + STANDINGS ============

#[derive(Debug, Serialize)]
pub struct TeamWithPlayers {
    pub team: Team,
    pub player_a_name: String,
    pub player_b_name: Option<String>,
}

#[tauri::command]
pub fn list_teams(db: State<AppDb>, tournament_id: i64) -> Result<Vec<TeamWithPlayers>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    let mut stmt = conn.prepare(
        "SELECT t.id, t.tournament_id, t.player_a_id, t.player_b_id, t.round_formed,
                t.wins, t.losses, t.points_for, t.points_against,
                pa.name, pb.name
         FROM teams t
         JOIN players pa ON pa.id = t.player_a_id
         LEFT JOIN players pb ON pb.id = t.player_b_id
         WHERE t.tournament_id = ?1
         ORDER BY t.wins DESC, (t.points_for - t.points_against) DESC",
    )?;
    let rows = stmt.query_map(params![tournament_id], |r| {
        Ok(TeamWithPlayers {
            team: Team {
                id: r.get(0)?,
                tournament_id: r.get(1)?,
                player_a_id: r.get(2)?,
                player_b_id: r.get(3)?,
                round_formed: r.get(4)?,
                wins: r.get(5)?,
                losses: r.get(6)?,
                points_for: r.get(7)?,
                points_against: r.get(8)?,
            },
            player_a_name: r.get(9)?,
            player_b_name: r.get(10)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

// ============ HELPERS ============

fn load_players(conn: &rusqlite::Connection, tid: i64) -> Result<Vec<Player>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT id, tournament_id, name, wins, losses, points_for, points_against
         FROM players WHERE tournament_id = ?1",
    )?;
    let rows = stmt.query_map(params![tid], |r| {
        Ok(Player {
            id: r.get(0)?,
            tournament_id: r.get(1)?,
            name: r.get(2)?,
            wins: r.get(3)?,
            losses: r.get(4)?,
            points_for: r.get(5)?,
            points_against: r.get(6)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn load_teams(conn: &rusqlite::Connection, tid: i64) -> Result<Vec<Team>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT id, tournament_id, player_a_id, player_b_id, round_formed,
                wins, losses, points_for, points_against
         FROM teams WHERE tournament_id = ?1",
    )?;
    let rows = stmt.query_map(params![tid], |r| {
        Ok(Team {
            id: r.get(0)?,
            tournament_id: r.get(1)?,
            player_a_id: r.get(2)?,
            player_b_id: r.get(3)?,
            round_formed: r.get(4)?,
            wins: r.get(5)?,
            losses: r.get(6)?,
            points_for: r.get(7)?,
            points_against: r.get(8)?,
        })
    })?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

// ============ ADMIN OPS ============

#[tauri::command]
pub fn restart_tournament(
    db: State<AppDb>,
    tournament_id: i64,
    shuffle_seed: bool,
) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    restart_tournament_impl(&conn, tournament_id, shuffle_seed)
}

pub fn restart_tournament_impl(
    conn: &rusqlite::Connection,
    tournament_id: i64,
    shuffle_seed: bool,
) -> Result<(), DbError> {
    let (mode, _status): (String, String) = conn
        .query_row(
            "SELECT mode, status FROM tournaments WHERE id = ?1",
            params![tournament_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or(DbError::NotFound)?;

    let tx = conn.unchecked_transaction()?;

    // Limpar partidas e parcerias
    tx.execute("DELETE FROM matches WHERE tournament_id = ?1", params![tournament_id])?;
    tx.execute("DELETE FROM partnerships WHERE tournament_id = ?1", params![tournament_id])?;

    // Modos não-fixos: limpar teams (serão recriados ao arrancar)
    // Fixed pairs: preservar teams, resetar stats
    if mode == "fixed_pairs" {
        tx.execute(
            "UPDATE teams SET wins = 0, losses = 0, points_for = 0, points_against = 0
             WHERE tournament_id = ?1",
            params![tournament_id],
        )?;
    } else {
        tx.execute("DELETE FROM teams WHERE tournament_id = ?1", params![tournament_id])?;
    }

    // Reset stats dos jogadores
    tx.execute(
        "UPDATE players SET wins = 0, losses = 0, points_for = 0, points_against = 0
         WHERE tournament_id = ?1",
        params![tournament_id],
    )?;

    // Nova seed (opcional)
    if shuffle_seed {
        let new_seed: u64 =
            (uuid::Uuid::new_v4().as_u128() as u64) & 0x7FFF_FFFF_FFFF_FFFF;
        tx.execute(
            "UPDATE tournaments SET seed = ?1 WHERE id = ?2",
            params![new_seed, tournament_id],
        )?;
    }

    tx.execute(
        "UPDATE tournaments SET status = 'registration', finished_at = NULL WHERE id = ?1",
        params![tournament_id],
    )?;

    crate::db::audit(
        &tx,
        "admin",
        "restart_tournament",
        "tournament",
        Some(tournament_id),
        Some(if shuffle_seed { "shuffle_seed=true" } else { "shuffle_seed=false" }),
    );

    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn remove_team(db: State<AppDb>, team_id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    remove_team_impl(&conn, team_id)
}

pub fn remove_team_impl(conn: &rusqlite::Connection, team_id: i64) -> Result<(), DbError> {
    let tx = conn.unchecked_transaction()?;

    let playing: i64 = tx.query_row(
        "SELECT COUNT(*) FROM matches
         WHERE (team_a_id = ?1 OR team_b_id = ?1) AND status = 'playing'",
        params![team_id],
        |r| r.get(0),
    )?;
    if playing > 0 {
        return Err(DbError::Validation(
            "Equipa tem partida a jogar - termina ou reverte primeiro".into(),
        ));
    }

    tx.execute(
        "DELETE FROM matches WHERE team_a_id = ?1 OR team_b_id = ?1",
        params![team_id],
    )?;
    tx.execute("DELETE FROM partnerships WHERE team_id = ?1", params![team_id])?;
    let n = tx.execute("DELETE FROM teams WHERE id = ?1", params![team_id])?;
    if n == 0 {
        return Err(DbError::NotFound);
    }
    crate::db::audit(&tx, "admin", "remove_team", "team", Some(team_id), None);
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn remove_player(db: State<AppDb>, player_id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    remove_player_impl(&conn, player_id)
}

pub fn remove_player_impl(conn: &rusqlite::Connection, player_id: i64) -> Result<(), DbError> {
    let tx = conn.unchecked_transaction()?;

    let team_ids: Vec<i64> = {
        let mut stmt = tx.prepare(
            "SELECT id FROM teams WHERE player_a_id = ?1 OR player_b_id = ?1",
        )?;
        let rows = stmt.query_map(params![player_id], |r| r.get::<_, i64>(0))?;
        rows.collect::<Result<_, _>>()?
    };

    for tid in &team_ids {
        let playing: i64 = tx.query_row(
            "SELECT COUNT(*) FROM matches
             WHERE (team_a_id = ?1 OR team_b_id = ?1) AND status = 'playing'",
            params![tid],
            |r| r.get(0),
        )?;
        if playing > 0 {
            return Err(DbError::Validation(
                "Jogador tem partida a jogar - termina primeiro".into(),
            ));
        }
        tx.execute(
            "DELETE FROM matches WHERE team_a_id = ?1 OR team_b_id = ?1",
            params![tid],
        )?;
        tx.execute("DELETE FROM partnerships WHERE team_id = ?1", params![tid])?;
        tx.execute("DELETE FROM teams WHERE id = ?1", params![tid])?;
    }

    let n = tx.execute("DELETE FROM players WHERE id = ?1", params![player_id])?;
    if n == 0 {
        return Err(DbError::NotFound);
    }
    crate::db::audit(&tx, "admin", "remove_player", "player", Some(player_id), None);
    tx.commit()?;
    Ok(())
}

// ============ REMOTE ============

use crate::server::RunningServer;

pub struct DataDir(pub std::path::PathBuf);

#[derive(serde::Serialize)]
pub struct RemoteInfo {
    pub running: bool,
    pub ip: Option<String>,
    pub port: Option<u16>,
    pub has_password: bool,
}

#[tauri::command]
pub async fn start_remote_server(
    runtime: State<'_, Arc<crate::AppRuntime>>,
    port: Option<u16>,
) -> Result<RemoteInfo, String> {
    let port = port.unwrap_or(8080);
    let mut guard = runtime.remote.lock().await;
    if guard.is_some() {
        return Err("Servidor remoto já está a correr".into());
    }

    let db = runtime.db.conn.clone();
    let data_dir = runtime.data_dir.clone();
    let server = crate::server::start(db, data_dir.clone(), port).await?;

    let ip = local_ip_address::local_ip()
        .map(|i| i.to_string())
        .unwrap_or_else(|_| "127.0.0.1".into());

    let has_password = crate::server::auth::has_password(&data_dir);
    *guard = Some(RunningServer {
        state: server.state,
        port: server.port,
    });

    Ok(RemoteInfo {
        running: true,
        ip: Some(ip),
        port: Some(server.port),
        has_password,
    })
}

#[tauri::command]
pub async fn stop_remote_server(
    runtime: State<'_, Arc<crate::AppRuntime>>,
) -> Result<(), String> {
    let mut guard = runtime.remote.lock().await;
    if let Some(srv) = guard.take() {
        srv.state.signal_shutdown();
    }
    Ok(())
}

#[tauri::command]
pub async fn get_remote_info(
    runtime: State<'_, Arc<crate::AppRuntime>>,
) -> Result<RemoteInfo, String> {
    let guard = runtime.remote.lock().await;
    let data_dir = runtime.data_dir.clone();
    let has_password = crate::server::auth::has_password(&data_dir);
    match guard.as_ref() {
        Some(srv) => {
            let ip = local_ip_address::local_ip()
                .map(|i| i.to_string())
                .unwrap_or_else(|_| "127.0.0.1".into());
            Ok(RemoteInfo {
                running: true,
                ip: Some(ip),
                port: Some(srv.port),
                has_password,
            })
        }
        None => Ok(RemoteInfo {
            running: false,
            ip: None,
            port: None,
            has_password,
        }),
    }
}

#[tauri::command]
pub async fn set_admin_password(
    data_dir: State<'_, DataDir>,
    runtime: State<'_, Arc<crate::AppRuntime>>,
    password: String,
) -> Result<(), String> {
    crate::server::auth::set_password(&data_dir.0, &password)?;
    
    let guard = runtime.remote.lock().await;
    if let Some(srv) = guard.as_ref() {
        srv.state.clear_sessions().await;
        srv.state.broadcast_refresh(None);
    }
    
    Ok(())
}

#[tauri::command]
pub fn has_admin_password(data_dir: State<'_, DataDir>) -> bool {
    crate::server::auth::has_password(&data_dir.0)
}

// ============ TABLE / MATCH LIFECYCLE ============

#[tauri::command]
pub fn assign_table(db: State<AppDb>, match_id: i64, table_no: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    assign_table_impl(&conn, match_id, table_no)
}

pub fn assign_table_impl(
    conn: &rusqlite::Connection,
    match_id: i64,
    table_no: i64,
) -> Result<(), DbError> {
    if table_no <= 0 {
        return Err(DbError::Validation("Número de mesa inválido".into()));
    }

    let (tid, current_status): (i64, String) = conn
        .query_row(
            "SELECT tournament_id, status FROM matches WHERE id = ?1",
            params![match_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or(DbError::NotFound)?;

    if current_status != "draft" {
        return Err(DbError::Validation(
            "Só podes atribuir mesa a partidas em rascunho".into(),
        ));
    }

    // Verifica se a mesa já tem uma partida a jogar
    let occupied: bool = conn.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM matches
            WHERE tournament_id = ?1 AND table_no = ?2 AND status = 'playing'
        )",
        params![tid, table_no],
        |r| r.get(0),
    )?;
    if occupied {
        return Err(DbError::Validation(format!(
            "Mesa {} já está ocupada por uma partida a jogar",
            table_no
        )));
    }

    let ts = now()?;
    conn.execute(
        "UPDATE matches SET table_no = ?1, status = 'pending', assigned_at = ?2 WHERE id = ?3",
        params![table_no, ts, match_id],
    )?;
    crate::db::audit(
        conn,
        "admin",
        "assign_table",
        "match",
        Some(match_id),
        Some(&format!("table={}", table_no)),
    );
    Ok(())
}

#[tauri::command]
pub fn unassign_table(db: State<AppDb>, match_id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    unassign_table_impl(&conn, match_id)
}

pub fn unassign_table_impl(conn: &rusqlite::Connection, match_id: i64) -> Result<(), DbError> {
    let n = conn.execute(
        "UPDATE matches SET table_no = 0, status = 'draft' WHERE id = ?1 AND status = 'pending'",
        params![match_id],
    )?;
    if n == 0 {
        return Err(DbError::Validation(
            "Só podes retirar mesa de partidas ainda não começadas".into(),
        ));
    }
    Ok(())
}

#[tauri::command]
pub fn start_match(db: State<AppDb>, match_id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    start_match_impl(&conn, match_id)
}

pub fn start_match_impl(conn: &rusqlite::Connection, match_id: i64) -> Result<(), DbError> {
    let (tid, table_no, status): (i64, i64, String) = conn
        .query_row(
            "SELECT tournament_id, table_no, status FROM matches WHERE id = ?1",
            params![match_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or(DbError::NotFound)?;

    if status != "pending" {
        return Err(DbError::Validation(
            "Só podes começar partidas com mesa atribuída".into(),
        ));
    }
    if table_no <= 0 {
        return Err(DbError::Validation("Mesa não atribuída".into()));
    }

    let occupied: bool = conn.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM matches
            WHERE tournament_id = ?1 AND table_no = ?2 AND status = 'playing'
        )",
        params![tid, table_no],
        |r| r.get(0),
    )?;
    if occupied {
        return Err(DbError::Validation(format!(
            "Mesa {} já tem uma partida a jogar",
            table_no
        )));
    }

    let started = now()?;
    conn.execute(
        "UPDATE matches SET status = 'playing', started_at = ?1 WHERE id = ?2",
        params![started, match_id],
    )?;
    crate::db::audit(
        conn,
        "admin",
        "start_match",
        "match",
        Some(match_id),
        None,
    );
    Ok(())
}