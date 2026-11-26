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

fn now() -> Result<i64, DbError> {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).map_err(|_| DbError::TimeError)
}

fn validate_name(s: &str, max: usize, field: &str) -> Result<String, DbError> {
    let t = s.trim();
    if t.is_empty() { return Err(DbError::Validation(format!("{} vazio", field))); }
    if t.chars().count() > max {
        return Err(DbError::Validation(format!("{} excede {} caracteres", field, max)));
    }
    if t.chars().any(|c| c.is_control()) {
        return Err(DbError::Validation(format!("{} contém caracteres inválidos", field)));
    }
    Ok(t.to_string())
}

const VALID_MODES: [&str; 5] = ["fixed_pairs", "random_once", "rotating", "knockout", "league"];

/// (team_size, scoring) lidos do config_json, já normalizados para o modo.
fn cfg(conn: &Connection, tid: i64) -> Result<(u32, Scoring), DbError> {
    let (mode, raw): (String, String) = conn.query_row(
        "SELECT mode, config_json FROM tournaments WHERE id = ?1", params![tid],
        |r| Ok((r.get(0)?, r.get(1)?)),
    ).optional()?.ok_or(DbError::NotFound)?;
    let v: serde_json::Value = serde_json::from_str(&raw).unwrap_or(serde_json::json!({}));
    let size = v.get("team_size").and_then(|x| x.as_u64()).unwrap_or(2) as u32;
    Ok((size, Scoring::from_json(&v, &mode)))
}

fn order_clause(s: &Scoring, mode: &str) -> String {
    if mode == "league" || s.victory == Victory::Points {
        format!("{} DESC, (points_for - points_against) DESC, points_for DESC, id ASC", s.points_expr())
    } else {
        "wins DESC, (points_for - points_against) DESC, points_for DESC, id ASC".into()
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
    let col = match s.victory {
        Victory::Points => s.points_expr(),
        _ => "wins".to_string(),
    };
    let sql = format!(
        "SELECT EXISTS(SELECT 1 FROM {} WHERE tournament_id = ?1 AND {} >= ?2)", table, col
    );
    let hit: bool = conn.query_row(&sql, params![tid, s.target_wins], |r| r.get(0))?;
    Ok(hit)
}

fn victory_message(s: &Scoring) -> String {
    match s.victory {
        Victory::Wins => format!("Torneio terminou - alguém chegou a {} vitórias", s.target_wins),
        Victory::Points => format!("Torneio terminou - alguém chegou a {} pontos", s.target_wins),
        Victory::Rounds => format!("Torneio terminou - {} rondas concluídas", s.target_wins),
    }
}

// ---------- linhas ----------
const TEAM_COLS: &str = "id, tournament_id, name, player_a_id, player_b_id, round_formed, wins, losses, draws, points_for, points_against";
const MATCH_COLS: &str = "id, tournament_id, round, table_no, bracket_position, team_a_id, team_b_id, score_a, score_b, result_type, status, started_at, finished_at, assigned_at";
const TOURN_COLS: &str = "id, preset_id, name, mode, status, config_json, created_at, finished_at, seed";

fn row_team(r: &rusqlite::Row) -> rusqlite::Result<Team> {
    Ok(Team {
        id: r.get(0)?, tournament_id: r.get(1)?, name: r.get(2)?, player_a_id: r.get(3)?,
        player_b_id: r.get(4)?, round_formed: r.get(5)?, wins: r.get(6)?, losses: r.get(7)?,
        draws: r.get(8)?, points_for: r.get(9)?, points_against: r.get(10)?,
    })
}
fn row_match(r: &rusqlite::Row) -> rusqlite::Result<Match> {
    Ok(Match {
        id: r.get(0)?, tournament_id: r.get(1)?, round: r.get(2)?, table_no: r.get(3)?,
        bracket_position: r.get(4)?, team_a_id: r.get(5)?, team_b_id: r.get(6)?,
        score_a: r.get(7)?, score_b: r.get(8)?, result_type: r.get(9)?, status: r.get(10)?,
        started_at: r.get(11)?, finished_at: r.get(12)?, assigned_at: r.get(13)?,
    })
}

#[derive(Debug, Serialize)]
pub struct Tournament {
    pub id: i64, pub preset_id: String, pub name: String, pub mode: String, pub status: String,
    pub config_json: String, pub created_at: i64, pub finished_at: Option<i64>, pub seed: u64,
}
fn row_tourn(r: &rusqlite::Row) -> rusqlite::Result<Tournament> {
    Ok(Tournament {
        id: r.get(0)?, preset_id: r.get(1)?, name: r.get(2)?, mode: r.get(3)?, status: r.get(4)?,
        config_json: r.get(5)?, created_at: r.get(6)?, finished_at: r.get(7)?, seed: r.get(8)?,
    })
}

fn load_teams(conn: &Connection, tid: i64) -> Result<Vec<Team>, DbError> {
    let mut s = conn.prepare(&format!("SELECT {} FROM teams WHERE tournament_id = ?1 ORDER BY id", TEAM_COLS))?;
    let rows = s.query_map(params![tid], row_team)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

pub fn load_players(conn: &Connection, tid: i64) -> Result<Vec<Player>, DbError> {
    let mut s = conn.prepare(
        "SELECT id, tournament_id, name, wins, losses, draws, points_for, points_against
         FROM players WHERE tournament_id = ?1 ORDER BY id")?;
    let rows = s.query_map(params![tid], |r| Ok(Player {
        id: r.get(0)?, tournament_id: r.get(1)?, name: r.get(2)?, wins: r.get(3)?,
        losses: r.get(4)?, draws: r.get(5)?, points_for: r.get(6)?, points_against: r.get(7)?,
    }))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn member_ids(conn: &Connection, team_id: i64) -> Result<Vec<i64>, DbError> {
    let mut s = conn.prepare("SELECT player_id FROM team_members WHERE team_id = ?1 ORDER BY slot")?;
    let rows = s.query_map(params![team_id], |r| r.get::<_, i64>(0))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

fn insert_team(conn: &Connection, tid: i64, name: Option<&str>, ids: &[i64], round: u32) -> Result<i64, DbError> {
    if ids.is_empty() || ids.len() > TEAM_SIZE_MAX as usize {
        return Err(DbError::Validation(format!("Uma equipa tem entre 1 e {} pessoas", TEAM_SIZE_MAX)));
    }
    conn.execute(
        "INSERT INTO teams (tournament_id, name, player_a_id, player_b_id, round_formed)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![tid, name, ids[0], ids.get(1).copied(), round],
    )?;
    let team_id = conn.last_insert_rowid();
    for (i, pid) in ids.iter().enumerate() {
        conn.execute("INSERT INTO team_members (team_id, player_id, slot) VALUES (?1, ?2, ?3)",
            params![team_id, pid, (i + 1) as i64])?;
    }
    Ok(team_id)
}

fn played_player_pairs(conn: &Connection, tid: i64) -> Result<HashSet<(i64, i64)>, DbError> {
    let mut out = HashSet::new();
    let pairs: Vec<(i64, i64)> = {
        let mut s = conn.prepare(
            "SELECT team_a_id, team_b_id FROM matches
             WHERE tournament_id = ?1 AND team_a_id > 0 AND team_b_id IS NOT NULL AND team_b_id > 0")?;
        let rows = s.query_map(params![tid], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    for (a, b) in pairs {
        for x in member_ids(conn, a)? { for y in member_ids(conn, b)? { out.insert(canonical(x, y)); } }
    }
    Ok(out)
}

// ============ PRESETS ============
#[tauri::command]
pub fn list_presets() -> Vec<Preset> { presets::all() }

// ============ TORNEIOS ============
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
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    create_tournament_impl(&conn, input)
}

pub fn create_tournament_impl(conn: &Connection, input: CreateTournamentInput) -> Result<Tournament, DbError> {
    let name = validate_name(&input.name, 100, "Nome")?;
    let preset = presets::resolve(&input.preset_id)
        .ok_or_else(|| DbError::Validation(format!("Formato desconhecido: {}", input.preset_id)))?;
    let mode = input.mode.unwrap_or_else(|| preset.mode.clone());
    if !VALID_MODES.contains(&mode.as_str()) {
        return Err(DbError::Validation(format!("Formato inválido: {}", mode)));
    }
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
    // Escritos DEPOIS do extra: nenhum cliente consegue injectar tamanho ou régua.
    let m = config.as_object_mut().unwrap();
    m.insert("team_size".into(), serde_json::json!(team_size));
    scoring.write_json(m);
    let config = config.to_string();

    let created_at = now()?;
    let seed: u64 = (uuid::Uuid::new_v4().as_u128() as u64) & 0x7FFF_FFFF_FFFF_FFFF;
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO tournaments (preset_id, name, mode, status, config_json, created_at, seed)
         VALUES (?1, ?2, ?3, 'registration', ?4, ?5, ?6)",
        params![preset.id, &name, mode, config, created_at, seed],
    )?;
    let id = tx.last_insert_rowid();
    crate::db::audit(&tx, "admin", "create_tournament", "tournament", Some(id), Some(&name));
    tx.commit()?;
    Ok(Tournament { id, preset_id: preset.id, name, mode, status: "registration".into(),
        config_json: config, created_at, finished_at: None, seed })
}

#[tauri::command]
pub fn get_tournament(db: State<AppDb>, id: i64) -> Result<Tournament, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    get_tournament_impl(&conn, id)
}
pub fn get_tournament_impl(conn: &Connection, id: i64) -> Result<Tournament, DbError> {
    conn.query_row(&format!("SELECT {} FROM tournaments WHERE id = ?1", TOURN_COLS), params![id], row_tourn)
        .optional()?.ok_or(DbError::NotFound)
}

#[tauri::command]
pub fn list_tournaments(db: State<AppDb>) -> Result<Vec<Tournament>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_tournaments_impl(&conn)
}
pub fn list_tournaments_impl(conn: &Connection) -> Result<Vec<Tournament>, DbError> {
    let mut s = conn.prepare(&format!("SELECT {} FROM tournaments ORDER BY created_at DESC LIMIT 200", TOURN_COLS))?;
    let rows = s.query_map([], row_tourn)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

#[tauri::command]
pub fn delete_tournament(db: State<AppDb>, id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    delete_tournament_impl(&conn, id)
}
pub fn delete_tournament_impl(conn: &Connection, id: i64) -> Result<(), DbError> {
    let tx = conn.unchecked_transaction()?;
    let n = tx.execute("DELETE FROM tournaments WHERE id = ?1", params![id])?;
    crate::db::audit(&tx, "admin", "delete_tournament", "tournament", Some(id), None);
    tx.commit()?;
    if n == 0 { return Err(DbError::NotFound); }
    Ok(())
}

// ============ EDITAR A DECORRER ============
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
    pub reset: String,
    pub reasons: Vec<String>,
    pub matches_lost: i64,
    pub finished_lost: i64,
    pub teams_lost: i64,
    pub players_kept: i64,
    pub structural: bool,
    pub new_mode: String,
    pub new_team_size: u32,
}

fn rank(level: &str) -> u8 { match level { "matches" => 1, "roster" => 2, _ => 0 } }

pub fn plan_tournament_update_impl(conn: &Connection, id: i64, patch: &TournamentPatch) -> Result<UpdatePlan, DbError> {
    let t = get_tournament_impl(conn, id)?;
    let (size_now, sc_now) = cfg(conn, id)?;
    let new_mode = patch.mode.clone().unwrap_or_else(|| t.mode.clone());
    if !VALID_MODES.contains(&new_mode.as_str()) {
        return Err(DbError::Validation(format!("Formato inválido: {}", new_mode)));
    }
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

    let matches_lost: i64 = conn.query_row("SELECT COUNT(*) FROM matches WHERE tournament_id = ?1", params![id], |r| r.get(0))?;
    let finished_lost: i64 = conn.query_row("SELECT COUNT(*) FROM matches WHERE tournament_id = ?1 AND status = 'finished'", params![id], |r| r.get(0))?;
    let draws_exist: i64 = conn.query_row("SELECT COALESCE(SUM(draws), 0) FROM teams WHERE tournament_id = ?1", params![id], |r| r.get(0))?;
    let teams = load_teams(conn, id)?;
    let players_kept: i64 = conn.query_row("SELECT COUNT(*) FROM players WHERE tournament_id = ?1", params![id], |r| r.get(0))?;

    let mode_changed = new_mode != t.mode;
    let size_changed = new_size != size_now;
    let structural = mode_changed || size_changed;

    let mut reasons: Vec<String> = Vec::new();
    let mut level = "none";

    if structural && (matches_lost > 0 || !teams.is_empty()) {
        let category_change = presets::is_individual(&t.mode) != presets::is_individual(&new_mode);
        let mismatch = size_changed && !presets::is_individual(&new_mode)
            && teams.iter().any(|tm| member_ids(conn, tm.id).map(|m| m.len()).unwrap_or(0) != new_size as usize);

        if category_change {
            level = "roster";
            reasons.push(if presets::is_individual(&new_mode) {
                "O novo formato sorteia equipas a partir de pessoas: as equipas atuais são dissolvidas e toda a gente volta à lista de inscritos.".into()
            } else {
                "O novo formato usa equipas fixas: as equipas sorteadas são dissolvidas e tens de inscrever as equipas à mão.".into()
            });
        } else if mismatch {
            level = "roster";
            reasons.push(format!("Há equipas com um número de pessoas diferente de {}. São dissolvidas, mas as {} pessoas ficam inscritas.", new_size, players_kept));
        } else {
            level = "matches";
            if mode_changed { reasons.push(format!("Mudar de formato apaga os jogos já gerados ({}).", matches_lost)); }
            if size_changed { reasons.push("As equipas são sorteadas de novo com o novo tamanho.".into()); }
        }
    }

    // Pontuação: mudar a régua invalida resultados já lançados.
    let ruler_changed = sc_new.unit != sc_now.unit || sc_new.mode != sc_now.mode
        || (sc_new.mode != ScoreMode::Free && sc_new.target != sc_now.target);
    let draws_conflict = !sc_new.allow_draws && draws_exist > 0;

    if (ruler_changed || draws_conflict) && finished_lost > 0 {
        if rank(level) < rank("matches") { level = "matches"; }
        if ruler_changed {
            reasons.push(format!(
                "A régua do jogo mudou - os {} resultados já lançados deixam de ser comparáveis e são apagados.",
                finished_lost
            ));
        }
        if draws_conflict {
            reasons.push("Já existem empates registados e estás a desligar os empates - esses jogos são apagados.".into());
        }
    }

    if level != "none" {
        if matches_lost > 0 && !reasons.iter().any(|r| r.contains("jogo") || r.contains("resultados")) {
            reasons.push(format!("{} jogo(s) apagado(s), sendo {} já com resultado.", matches_lost, finished_lost));
        }
        reasons.push("O torneio volta a «Inscrições» para arrancares de novo.".into());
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
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    update_tournament_impl(&conn, id, patch, reset)
}

pub fn update_tournament_impl(conn: &Connection, id: i64, patch: TournamentPatch, reset: Option<String>) -> Result<Tournament, DbError> {
    let t = get_tournament_impl(conn, id)?;
    let (_, sc_now) = cfg(conn, id)?;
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
            if let Some(e) = extra.as_object() { for (k, v) in e { m.insert(k.clone(), v.clone()); } }
        }
        m.insert("team_size".into(), serde_json::json!(team_size));
        scoring.write_json(m);
    }

    let tx = conn.unchecked_transaction()?;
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
        tx.execute("UPDATE tournaments SET status = 'registration', finished_at = NULL WHERE id = ?1", params![id])?;
    }

    tx.execute("UPDATE tournaments SET name = ?1, mode = ?2, config_json = ?3 WHERE id = ?4",
        params![name, mode, json.to_string(), id])?;
    crate::db::audit(&tx, "admin", "update_tournament", "tournament", Some(id),
        Some(&format!("reset={} mode={} size={} score={:?}/{:?}", level, mode, team_size, scoring.unit, scoring.mode)));
    tx.commit()?;
    get_tournament_impl(conn, id)
}

// ============ PESSOAS ============
#[tauri::command]
pub fn add_player(db: State<AppDb>, tournament_id: i64, name: String) -> Result<Player, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    add_player_impl(&conn, tournament_id, name)
}
pub fn add_player_impl(conn: &Connection, tid: i64, name: String) -> Result<Player, DbError> {
    let name = validate_name(&name, 100, "Nome")?;
    let (mode, status): (String, String) = conn.query_row(
        "SELECT mode, status FROM tournaments WHERE id = ?1", params![tid],
        |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or(DbError::NotFound)?;
    if status == "finished" || status == "aborted" {
        return Err(DbError::Validation("Torneio já terminou. Reinicia-o para voltar a inscrever.".into()));
    }
    if status == "running" && !presets::is_individual(&mode) {
        return Err(DbError::Validation("Este formato usa equipas. Adiciona uma equipa, ou reinicia os jogos na Gestão.".into()));
    }
    let tx = conn.unchecked_transaction()?;
    tx.execute("INSERT INTO players (tournament_id, name) VALUES (?1, ?2)", params![tid, &name])?;
    let id = tx.last_insert_rowid();
    crate::db::audit(&tx, "admin", "add_player", "player", Some(id), Some(&name));
    tx.commit()?;
    Ok(Player { id, tournament_id: tid, name, wins: 0, losses: 0, draws: 0, points_for: 0, points_against: 0 })
}

#[tauri::command]
pub fn list_players(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Player>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    load_players(&conn, tournament_id)
}
pub fn list_players_impl(conn: &Connection, tid: i64) -> Result<Vec<Player>, DbError> { load_players(conn, tid) }

#[tauri::command]
pub fn remove_player(db: State<AppDb>, player_id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    remove_player_impl(&conn, player_id)
}
pub fn remove_player_impl(conn: &Connection, pid: i64) -> Result<(), DbError> {
    let tx = conn.unchecked_transaction()?;
    let team_ids: Vec<i64> = {
        let mut s = tx.prepare(
            "SELECT DISTINCT team_id FROM team_members WHERE player_id = ?1
             UNION SELECT id FROM teams WHERE player_a_id = ?1 OR player_b_id = ?1")?;
        let rows = s.query_map(params![pid], |r| r.get::<_, i64>(0))?;
        rows.collect::<Result<_, _>>()?
    };
    for tid in &team_ids {
        let playing: i64 = tx.query_row(
            "SELECT COUNT(*) FROM matches WHERE (team_a_id = ?1 OR team_b_id = ?1) AND status = 'playing'",
            params![tid], |r| r.get(0))?;
        if playing > 0 {
            return Err(DbError::Validation("Essa pessoa tem uma partida a jogar. Termina ou reverte primeiro.".into()));
        }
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

// ============ EQUIPAS ============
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
pub fn add_team(db: State<AppDb>, tournament_id: i64, player_names: Vec<String>, team_name: Option<String>)
    -> Result<TeamWithPlayers, DbError>
{
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    add_team_impl(&conn, tournament_id, player_names, team_name)
}

pub fn add_team_impl(conn: &Connection, tid: i64, player_names: Vec<String>, team_name: Option<String>)
    -> Result<TeamWithPlayers, DbError>
{
    let (mode, status): (String, String) = conn.query_row(
        "SELECT mode, status FROM tournaments WHERE id = ?1", params![tid],
        |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or(DbError::NotFound)?;
    if presets::is_individual(&mode) {
        return Err(DbError::Validation("Este formato sorteia as equipas. Inscreve pessoas individualmente.".into()));
    }
    if status == "finished" || status == "aborted" {
        return Err(DbError::Validation("Torneio já terminou. Reinicia-o para voltar a inscrever.".into()));
    }
    if status == "running" && presets::is_closed(&mode) {
        return Err(DbError::Validation("Eliminatória e Liga têm quadro fechado. Na Gestão, reinicia os jogos ou muda o formato.".into()));
    }
    let (size, _) = cfg(conn, tid)?;
    if player_names.len() != size as usize {
        return Err(DbError::Validation(format!("Esta equipa precisa de exatamente {} pessoa(s)", size)));
    }
    let label = match team_name { Some(n) if !n.trim().is_empty() => Some(validate_name(&n, 100, "Nome da equipa")?), _ => None };
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    for (i, n) in player_names.iter().enumerate() {
        let v = validate_name(n, 100, &format!("Pessoa {}", i + 1))?;
        if !seen.insert(v.to_lowercase()) {
            return Err(DbError::Validation("Nomes repetidos na mesma equipa".into()));
        }
        names.push(v);
    }
    let tx = conn.unchecked_transaction()?;
    let mut ids = Vec::new();
    for n in &names {
        tx.execute("INSERT INTO players (tournament_id, name) VALUES (?1, ?2)", params![tid, n])?;
        ids.push(tx.last_insert_rowid());
    }
    let team_id = insert_team(&tx, tid, label.as_deref(), &ids, 1)?;
    crate::db::audit(&tx, "admin", "add_team", "team", Some(team_id),
        Some(label.as_deref().unwrap_or(&names.join(" & "))));
    tx.commit()?;
    load_team_full(conn, team_id)
}

#[tauri::command]
pub fn add_team_pair(db: State<AppDb>, tournament_id: i64, player_a_name: String, player_b_name: String)
    -> Result<TeamWithPlayers, DbError>
{
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    add_team_impl(&conn, tournament_id, vec![player_a_name, player_b_name], None)
}
pub fn add_team_pair_impl(conn: &Connection, tid: i64, a: String, b: String) -> Result<TeamWithPlayers, DbError> {
    add_team_impl(conn, tid, vec![a, b], None)
}

#[tauri::command]
pub fn update_team(db: State<AppDb>, team_id: i64, name: Option<String>, player_names: Option<Vec<String>>)
    -> Result<TeamWithPlayers, DbError>
{
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    update_team_impl(&conn, team_id, name, player_names)
}

pub fn update_team_impl(conn: &Connection, team_id: i64, name: Option<String>, player_names: Option<Vec<String>>)
    -> Result<TeamWithPlayers, DbError>
{
    let team = conn.query_row(&format!("SELECT {} FROM teams WHERE id = ?1", TEAM_COLS), params![team_id], row_team)
        .optional()?.ok_or(DbError::NotFound)?;
    let tid = team.tournament_id;
    let (size, _) = cfg(conn, tid)?;
    let tx = conn.unchecked_transaction()?;

    if let Some(n) = &name {
        let label = if n.trim().is_empty() { None } else { Some(validate_name(n, 100, "Nome da equipa")?) };
        tx.execute("UPDATE teams SET name = ?1 WHERE id = ?2", params![label, team_id])?;
    }

    if let Some(names) = player_names {
        if names.len() != size as usize {
            return Err(DbError::Validation(format!("Esta equipa precisa de exatamente {} pessoa(s)", size)));
        }
        let games: i64 = tx.query_row("SELECT COUNT(*) FROM matches WHERE team_a_id = ?1 OR team_b_id = ?1",
            params![team_id], |r| r.get(0))?;
        if games > 0 {
            return Err(DbError::Validation("Esta equipa já tem jogos. Só podes mudar o nome - ou reinicia os jogos na Gestão.".into()));
        }
        let mut seen = HashSet::new();
        let mut clean = Vec::new();
        for (i, n) in names.iter().enumerate() {
            let v = validate_name(n, 100, &format!("Pessoa {}", i + 1))?;
            if !seen.insert(v.to_lowercase()) {
                return Err(DbError::Validation("Nomes repetidos na mesma equipa".into()));
            }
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
            tx.execute("INSERT INTO team_members (team_id, player_id, slot) VALUES (?1, ?2, ?3)",
                params![team_id, pid, (i + 1) as i64])?;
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
    let (_, scoring) = cfg(conn, tid)?;
    let mut by_team: HashMap<i64, Vec<TeamMember>> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT tm.team_id, tm.player_id, tm.slot, p.name FROM team_members tm
             JOIN players p ON p.id = tm.player_id JOIN teams t ON t.id = tm.team_id
             WHERE t.tournament_id = ?1 ORDER BY tm.team_id, tm.slot")?;
        let rows = s.query_map(params![tid], |r| Ok((r.get::<_, i64>(0)?,
            TeamMember { player_id: r.get(1)?, slot: r.get(2)?, name: r.get(3)? })))?;
        for row in rows { let (k, m) = row?; by_team.entry(k).or_default().push(m); }
    }
    let mut s = conn.prepare(&format!("SELECT {} FROM teams WHERE tournament_id = ?1 ORDER BY {}",
        TEAM_COLS, order_clause(&scoring, &mode)))?;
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
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    remove_team_impl(&conn, team_id)
}
pub fn remove_team_impl(conn: &Connection, team_id: i64) -> Result<(), DbError> {
    let tx = conn.unchecked_transaction()?;
    let playing: i64 = tx.query_row(
        "SELECT COUNT(*) FROM matches WHERE (team_a_id = ?1 OR team_b_id = ?1) AND status = 'playing'",
        params![team_id], |r| r.get(0))?;
    if playing > 0 {
        return Err(DbError::Validation("Equipa com partida a jogar. Termina ou reverte primeiro.".into()));
    }
    tx.execute("DELETE FROM matches WHERE team_a_id = ?1 OR team_b_id = ?1", params![team_id])?;
    tx.execute("DELETE FROM partnerships WHERE team_id = ?1", params![team_id])?;
    tx.execute("DELETE FROM team_members WHERE team_id = ?1", params![team_id])?;
    let n = tx.execute("DELETE FROM teams WHERE id = ?1", params![team_id])?;
    if n == 0 { return Err(DbError::NotFound); }
    crate::db::audit(&tx, "admin", "remove_team", "team", Some(team_id), None);
    tx.commit()?;
    Ok(())
}

// ============ JOGOS ============
pub fn list_matches_impl(conn: &Connection, tid: i64) -> Result<Vec<Match>, DbError> {
    let mut s = conn.prepare(&format!(
        "SELECT {} FROM matches WHERE tournament_id = ?1
         ORDER BY round, COALESCE(bracket_position, table_no), table_no, id", MATCH_COLS))?;
    let rows = s.query_map(params![tid], row_match)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}
#[tauri::command]
pub fn list_matches(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Match>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    list_matches_impl(&conn, tournament_id)
}

// ============ ARRANCAR ============
#[tauri::command]
pub fn start_tournament(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Match>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    start_tournament_impl(&conn, tournament_id)
}

pub fn start_tournament_impl(conn: &Connection, tid: i64) -> Result<Vec<Match>, DbError> {
    let (mode, status, seed): (String, String, u64) = conn.query_row(
        "SELECT mode, status, seed FROM tournaments WHERE id = ?1", params![tid],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?.ok_or(DbError::NotFound)?;
    if status != "registration" { return Err(DbError::Validation("Torneio já arrancou".into())); }
    let (team_size, _) = cfg(conn, tid)?;
    let size = team_size as usize;
    let players = load_players(conn, tid)?;
    let tx = conn.unchecked_transaction()?;

    match mode.as_str() {
        "fixed_pairs" => {
            if load_teams(&tx, tid)?.len() < 2 {
                return Err(DbError::Validation("Precisas de pelo menos 2 equipas inscritas".into()));
            }
        }
        "random_once" | "rotating" => {
            if players.len() < size * 2 || players.len() % size != 0 {
                return Err(DbError::Validation(format!(
                    "Com equipas de {}, precisas de um múltiplo de {} pessoas (mínimo {}). Tens {}.",
                    size, size, size * 2, players.len())));
            }
            if mode == "random_once" {
                let mut shuffled = players.clone();
                shuffle(&mut shuffled, seed);
                for chunk in shuffled.chunks(size) {
                    let ids: Vec<i64> = chunk.iter().map(|p| p.id).collect();
                    insert_team(&tx, tid, None, &ids, 1)?;
                }
            } else {
                let mut sorted = players.clone();
                sorted.sort_by_key(|p| std::cmp::Reverse(p.id));
                let mut avail: Vec<i64> = sorted.iter().map(|p| p.id).collect();
                while avail.len() >= size {
                    let g: Vec<i64> = avail.drain(..size).collect();
                    let team_id = insert_team(&tx, tid, None, &g, 1)?;
                    if g.len() == 2 {
                        tx.execute("INSERT INTO partnerships (tournament_id, player_a_id, player_b_id, round, team_id)
                            VALUES (?1, ?2, ?3, 1, ?4)", params![tid, g[0], g[1], team_id])?;
                    }
                }
            }
        }
        "knockout" | "league" => {
            if load_teams(&tx, tid)?.len() < 2 {
                if players.len() < size * 2 || players.len() % size != 0 {
                    return Err(DbError::Validation(format!(
                        "Inscreve equipas, ou um múltiplo de {} pessoas avulsas (mínimo {})", size, size * 2)));
                }
                let mut sorted = players.clone();
                sorted.sort_by_key(|p| p.id);
                for chunk in sorted.chunks(size) {
                    let ids: Vec<i64> = chunk.iter().map(|p| p.id).collect();
                    insert_team(&tx, tid, None, &ids, 1)?;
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
                    "INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id,
                        status, score_a, score_b, result_type, finished_at)
                     VALUES (?1, 1, ?2, 0, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![tid, bm.position, bm.team_a_id.unwrap_or(0), bm.team_b_id,
                        if w.is_some() { "finished" } else { "draft" },
                        if w.is_some() && w == bm.team_a_id { Some(1) } else { None },
                        if w.is_some() && w == bm.team_b_id { Some(1) } else { None },
                        if w.is_some() { Some("bye") } else { None },
                        if w.is_some() { Some(now()?) } else { None }])?;
                if let Some(x) = w { tx.execute("UPDATE teams SET wins = wins + 1 WHERE id = ?1", params![x])?; }
            }
            for r in 2..=bracket_rounds(ids.len()) {
                for pos in 0..bracket_slots(bsize, r) {
                    tx.execute("INSERT INTO matches (tournament_id, round, bracket_position, table_no, team_a_id, team_b_id, status)
                        VALUES (?1, ?2, ?3, 0, 0, NULL, 'draft')", params![tid, r, pos as u32])?;
                }
            }
            let byes: Vec<(i64, i64)> = {
                let mut s = tx.prepare("SELECT id, COALESCE(NULLIF(team_a_id, 0), team_b_id) FROM matches
                    WHERE tournament_id = ?1 AND round = 1 AND result_type = 'bye'")?;
                let rows = s.query_map(params![tid], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<Result<_, _>>()?
            };
            for (mid, w) in byes { propagate_bracket_winner(&tx, tid, mid, w)?; }
        }
        "league" => {
            let ids: Vec<i64> = teams.iter().map(|t| t.id).collect();
            for (round, a, b) in generate_round_robin(&ids) {
                tx.execute(
                    "INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status, result_type, score_a)
                     VALUES (?1, ?2, 0, ?3, ?4, ?5, ?6, ?7)",
                    params![tid, round, a, b, if b.is_some() { "draft" } else { "finished" },
                        if b.is_none() { Some("bye") } else { None }, if b.is_none() { Some(1) } else { None }])?;
                if b.is_none() { tx.execute("UPDATE teams SET wins = wins + 1 WHERE id = ?1", params![a])?; }
            }
        }
        _ => {
            let (pairs, bye) = pair_by_level(&teams, &HashSet::new());
            for (a, b) in pairs {
                tx.execute("INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status)
                    VALUES (?1, 1, 0, ?2, ?3, 'draft')", params![tid, a, b])?;
            }
            if let Some(b) = bye {
                    tx.execute("INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, score_a, status, result_type)
                        VALUES (?1, 1, 0, ?2, NULL, 1, 'finished', 'bye')", params![tid, b])?;
                    tx.execute("UPDATE teams SET wins = wins + 1 WHERE id = ?1", params![b])?;
                    // Na rotação a classificação é individual: a isenção tem de contar
                    // para as pessoas, tal como já acontece em next_round.
                    if mode == "rotating" {
                        for pid in member_ids(&tx, b)? {
                            tx.execute("UPDATE players SET wins = wins + 1 WHERE id = ?1", params![pid])?;
                        }
                    }
                }
        }
    }

    tx.execute("UPDATE tournaments SET status = 'running' WHERE id = ?1", params![tid])?;
    crate::db::audit(&tx, "admin", "start_tournament", "tournament", Some(tid), None);
    let out = list_matches_impl(&tx, tid)?;
    tx.commit()?;
    Ok(out)
}

// ============ RESULTADOS ============
#[derive(Debug, Deserialize)]
pub struct RegisterResultInput {
    pub match_id: i64,
    /// Mantido por compatibilidade de API. O resultado é sempre o marcador lançado.
    #[serde(default)] pub result_type: String,
    #[serde(default)] pub winner: Option<String>,
    pub score_a: Option<u32>,
    pub score_b: Option<u32>,
}

#[tauri::command]
pub fn register_result(db: State<AppDb>, input: RegisterResultInput) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    register_result_impl(&conn, input)
}

pub fn register_result_impl(conn: &Connection, input: RegisterResultInput) -> Result<(), DbError> {
    let (tid, ta, tb, status, mode): (i64, i64, Option<i64>, String, String) = conn.query_row(
        "SELECT m.tournament_id, m.team_a_id, m.team_b_id, m.status, t.mode
         FROM matches m JOIN tournaments t ON t.id = m.tournament_id WHERE m.id = ?1",
        params![input.match_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).optional()?.ok_or(DbError::NotFound)?;

    if status == "finished" { return Err(DbError::Validation("Partida já tem resultado".into())); }
    if status != "playing" { return Err(DbError::Validation("Atribui mesa e começa a partida primeiro".into())); }
    if ta <= 0 { return Err(DbError::Validation("Este jogo ainda não tem o lado A definido".into())); }
    let tb = tb.filter(|&v| v > 0).ok_or(DbError::Validation("Este jogo ainda não tem adversário definido".into()))?;

    let (_, scoring) = cfg(conn, tid)?;
    let raw_a = input.score_a.ok_or(DbError::Validation("Falta o marcador do lado A".into()))?;
    let raw_b = input.score_b.ok_or(DbError::Validation("Falta o marcador do lado B".into()))?;
    let size_a = member_ids(conn, ta)?.len().max(1);
    let size_b = member_ids(conn, tb)?.len().max(1);
    let (sa, sb) = scoring.resolve(raw_a, raw_b, size_a, size_b, &mode)?;

    let finished = now()?;
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE matches SET score_a = ?1, score_b = ?2, result_type = 'manual', status = 'finished', finished_at = ?3
         WHERE id = ?4", params![sa, sb, finished, input.match_id])?;

    if sa == sb {
        for t in [ta, tb] {
            tx.execute("UPDATE teams SET draws = draws + 1, points_for = points_for + ?1, points_against = points_against + ?2 WHERE id = ?3",
                params![sa, sb, t])?;
        }
    } else {
        let (w, l) = if sa > sb { (ta, tb) } else { (tb, ta) };
        tx.execute("UPDATE teams SET wins = wins + 1, points_for = points_for + ?1, points_against = points_against + ?2 WHERE id = ?3",
            params![sa.max(sb), sa.min(sb), w])?;
        tx.execute("UPDATE teams SET losses = losses + 1, points_for = points_for + ?1, points_against = points_against + ?2 WHERE id = ?3",
            params![sa.min(sb), sa.max(sb), l])?;
    }

    if mode == "rotating" {
        let am = member_ids(&tx, ta)?;
        let bm = member_ids(&tx, tb)?;
        let draw = u32::from(sa == sb);
        let upd = |id: i64, w: u32, l: u32, pf: u32, pa: u32| -> Result<(), DbError> {
            tx.execute("UPDATE players SET wins = wins + ?1, losses = losses + ?2, draws = draws + ?3,
                points_for = points_for + ?4, points_against = points_against + ?5 WHERE id = ?6",
                params![w, l, draw, pf, pa, id])?;
            Ok(())
        };
        for id in &am { upd(*id, u32::from(sa > sb), u32::from(sa < sb), sa, sb)?; }
        for id in &bm { upd(*id, u32::from(sb > sa), u32::from(sb < sa), sb, sa)?; }
    }

    if mode == "knockout" && sa != sb {
        propagate_bracket_winner(&tx, tid, input.match_id, if sa > sb { ta } else { tb })?;
    }
    if presets::is_closed(&mode) {
        let left: i64 = tx.query_row("SELECT COUNT(*) FROM matches WHERE tournament_id = ?1 AND status != 'finished'",
            params![tid], |r| r.get(0))?;
        if left == 0 {
            tx.execute("UPDATE tournaments SET status = 'finished', finished_at = ?1 WHERE id = ?2", params![finished, tid])?;
            crate::db::audit(&tx, "admin", "finish_tournament", "tournament", Some(tid), None);
        }
    }
    crate::db::audit(&tx, "admin", "register_result", "match", Some(input.match_id), Some(&format!("{}:{}", sa, sb)));
    tx.commit()?;
    Ok(())
}

#[tauri::command]
pub fn revert_result(db: State<AppDb>, match_id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    revert_result_impl(&conn, match_id)
}

pub fn revert_result_impl(conn: &Connection, mid: i64) -> Result<(), DbError> {
    let (tid, round, pos, ta, tb, sa, sb, status, mode) = conn.query_row(
        "SELECT m.tournament_id, m.round, COALESCE(m.bracket_position, m.table_no), m.team_a_id, m.team_b_id,
                m.score_a, m.score_b, m.status, t.mode
         FROM matches m JOIN tournaments t ON t.id = m.tournament_id WHERE m.id = ?1", params![mid],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, u32>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?,
                r.get::<_, Option<i64>>(4)?, r.get::<_, Option<u32>>(5)?, r.get::<_, Option<u32>>(6)?,
                r.get::<_, String>(7)?, r.get::<_, String>(8)?))).optional()?.ok_or(DbError::NotFound)?;

    if status != "finished" { return Err(DbError::Validation("Só podes reverter resultados lançados".into())); }
    // Isenção primeiro: um bye não tem adversário nem marcador dos dois lados.
    let tb = tb.filter(|&v| v > 0).ok_or(DbError::Validation("Isenções não se revertem".into()))?;
    let sa = sa.ok_or(DbError::Validation("Sem pontuação".into()))?;
    let sb = sb.ok_or(DbError::Validation("Sem pontuação".into()))?;

    if mode == "knockout" {
        let next: Option<String> = conn.query_row(
            "SELECT status FROM matches WHERE tournament_id = ?1 AND round = ?2
               AND COALESCE(bracket_position, table_no) = ?3",
            params![tid, round + 1, pos / 2], |r| r.get(0)).optional()?;
        if let Some(st) = next {
            if st != "draft" { return Err(DbError::Validation("Não podes reverter: o jogo seguinte já começou".into())); }
        }
    } else if mode != "league" {
        let max: u32 = conn.query_row("SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1",
            params![tid], |r| r.get(0))?;
        if round != max { return Err(DbError::Validation("Só podes reverter a última ronda".into())); }
    }

    let tx = conn.unchecked_transaction()?;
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
            tx.execute("UPDATE players SET wins = wins - ?1, losses = losses - ?2, draws = draws - ?3,
                points_for = points_for - ?4, points_against = points_against - ?5 WHERE id = ?6",
                params![w, l, draw, pf, pa, id])?;
            Ok(())
        };
        for id in &am { undo(*id, u32::from(sa > sb), u32::from(sa < sb), sa, sb)?; }
        for id in &bm { undo(*id, u32::from(sb > sa), u32::from(sb < sa), sb, sa)?; }
    }
    if mode == "knockout" {
        let next: Option<i64> = tx.query_row(
            "SELECT id FROM matches WHERE tournament_id = ?1 AND round = ?2
               AND COALESCE(bracket_position, table_no) = ?3",
            params![tid, round + 1, pos / 2], |r| r.get(0)).optional()?;
        if let Some(nid) = next {
            if pos % 2 == 0 { tx.execute("UPDATE matches SET team_a_id = 0 WHERE id = ?1", params![nid])?; }
            else { tx.execute("UPDATE matches SET team_b_id = NULL WHERE id = ?1", params![nid])?; }
        }
    }
    if presets::is_closed(&mode) {
        tx.execute("UPDATE tournaments SET status = 'running', finished_at = NULL WHERE id = ?1", params![tid])?;
    }
    tx.execute("UPDATE matches SET score_a = NULL, score_b = NULL, result_type = NULL,
        status = 'pending', finished_at = NULL WHERE id = ?1", params![mid])?;
    crate::db::audit(&tx, "admin", "revert_result", "match", Some(mid), None);
    tx.commit()?;
    Ok(())
}

// ============ PRÓXIMA RONDA ============
#[tauri::command]
pub fn next_round(db: State<AppDb>, tournament_id: i64) -> Result<Vec<Match>, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    next_round_impl(&conn, tournament_id)
}

pub fn next_round_impl(conn: &Connection, tid: i64) -> Result<Vec<Match>, DbError> {
    let (mode, status, seed): (String, String, u64) = conn.query_row(
        "SELECT mode, status, seed FROM tournaments WHERE id = ?1", params![tid],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?.ok_or(DbError::NotFound)?;
    let (_, scoring) = cfg(conn, tid)?;
    if status != "running" { return Err(DbError::Validation("Torneio não está a decorrer".into())); }
    if mode == "knockout" { return Err(DbError::Validation("A eliminatória avança sozinha com os resultados".into())); }
    if mode == "league" { return Err(DbError::Validation("A liga tem todas as jornadas geradas no arranque".into())); }

    let left: i64 = conn.query_row("SELECT COUNT(*) FROM matches WHERE tournament_id = ?1 AND status != 'finished'",
        params![tid], |r| r.get(0))?;
    if left > 0 { return Err(DbError::Validation(format!("{} partida(s) por terminar", left))); }

    if victory_reached(conn, tid, &mode, &scoring)? {
        conn.execute("UPDATE tournaments SET status = 'finished', finished_at = ?1 WHERE id = ?2", params![now()?, tid])?;
        crate::db::audit(conn, "admin", "finish_tournament", "tournament", Some(tid), None);
        return Err(DbError::Validation(victory_message(&scoring)));
    }

    let current: u32 = conn.query_row("SELECT COALESCE(MAX(round), 0) FROM matches WHERE tournament_id = ?1",
        params![tid], |r| r.get(0))?;
    let next = current + 1;
    let tx = conn.unchecked_transaction()?;

    if mode == "rotating" {
        let players = load_players(&tx, tid)?;
        let size = scoring_size(&tx, tid)?;
        if players.len() < size * 2 || players.len() % size != 0 {
            return Err(DbError::Validation(format!(
                "Com equipas de {}, precisas de um múltiplo de {} pessoas (tens {})", size, size, players.len())));
        }
        let mut partnerships: HashSet<(i64, i64)> = HashSet::new();
        {
            let mut s = tx.prepare("SELECT player_a_id, player_b_id FROM partnerships WHERE tournament_id = ?1")?;
            let rows = s.query_map(params![tid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
            for row in rows { let (a, b) = row?; partnerships.insert(canonical(a, b)); }
        }
        let played = played_player_pairs(&tx, tid)?;
        let mut ids: Vec<i64> = players.iter().map(|p| p.id).collect();
        shuffle(&mut ids, seed.wrapping_add(next as u64 * 7919));
        let mut groups: Vec<Vec<i64>> = Vec::new();
        while ids.len() >= size {
            let mut g = vec![ids.remove(0)];
            while g.len() < size {
                let pick = ids.iter().position(|c| g.iter().all(|m| !partnerships.contains(&canonical(*m, *c)))).unwrap_or(0);
                g.push(ids.remove(pick));
            }
            groups.push(g);
        }
        let strength = |g: &Vec<i64>| -> u32 {
            g.iter().map(|id| players.iter().find(|p| p.id == *id).map(|p| p.wins).unwrap_or(0)).sum()
        };
        groups.sort_by(|a, b| strength(b).cmp(&strength(a)));
        let bye = if groups.len() % 2 == 1 { groups.pop() } else { None };
        while groups.len() >= 2 {
            let ga = groups.remove(0);
            let idx = groups.iter().position(|gb| {
                !ga.iter().any(|x| gb.iter().any(|y| played.contains(&canonical(*x, *y))))
            }).unwrap_or(0);
            let gb = groups.remove(idx);
            let t1 = insert_team(&tx, tid, None, &ga, next)?;
            let t2 = insert_team(&tx, tid, None, &gb, next)?;
            if ga.len() == 2 {
                tx.execute("INSERT INTO partnerships (tournament_id, player_a_id, player_b_id, round, team_id)
                    VALUES (?1, ?2, ?3, ?4, ?5)", params![tid, ga[0], ga[1], next, t1])?;
            }
            if gb.len() == 2 {
                tx.execute("INSERT INTO partnerships (tournament_id, player_a_id, player_b_id, round, team_id)
                    VALUES (?1, ?2, ?3, ?4, ?5)", params![tid, gb[0], gb[1], next, t2])?;
            }
            tx.execute("INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status)
                VALUES (?1, ?2, 0, ?3, ?4, 'draft')", params![tid, next, t1, t2])?;
        }
        if let Some(g) = bye {
            let t = insert_team(&tx, tid, None, &g, next)?;
            tx.execute("INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, score_a, status, result_type)
                VALUES (?1, ?2, 0, ?3, NULL, 1, 'finished', 'bye')", params![tid, next, t])?;
            tx.execute("UPDATE teams SET wins = wins + 1 WHERE id = ?1", params![t])?;
            for id in &g { tx.execute("UPDATE players SET wins = wins + 1 WHERE id = ?1", params![id])?; }
        }
    } else {
        let mut played: HashSet<(i64, i64)> = HashSet::new();
        {
            let mut s = tx.prepare("SELECT team_a_id, team_b_id FROM matches WHERE tournament_id = ?1
                AND team_a_id > 0 AND team_b_id IS NOT NULL AND team_b_id > 0")?;
            let rows = s.query_map(params![tid], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))?;
            for row in rows { let (a, b) = row?; played.insert(canonical(a, b)); }
        }
        let teams = load_teams(&tx, tid)?;
        let (pairs, bye) = pair_by_level(&teams, &played);
        for (a, b) in pairs {
            tx.execute("INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, status)
                VALUES (?1, ?2, 0, ?3, ?4, 'draft')", params![tid, next, a, b])?;
        }
        if let Some(b) = bye {
            tx.execute("INSERT INTO matches (tournament_id, round, table_no, team_a_id, team_b_id, score_a, status, result_type)
                VALUES (?1, ?2, 0, ?3, NULL, 1, 'finished', 'bye')", params![tid, next, b])?;
            tx.execute("UPDATE teams SET wins = wins + 1 WHERE id = ?1", params![b])?;
        }
    }
    crate::db::audit(&tx, "admin", "next_round", "tournament", Some(tid), Some(&format!("round={}", next)));
    let out = list_matches_impl(&tx, tid)?;
    tx.commit()?;
    Ok(out.into_iter().filter(|m| m.round == next).collect())
}

fn scoring_size(conn: &Connection, tid: i64) -> Result<usize, DbError> {
    Ok(cfg(conn, tid)?.0 as usize)
}

// ============ REINICIAR ============
#[tauri::command]
pub fn restart_tournament(db: State<AppDb>, tournament_id: i64, shuffle_seed: bool) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    restart_tournament_impl(&conn, tournament_id, shuffle_seed)
}
pub fn restart_tournament_impl(conn: &Connection, tid: i64, shuffle: bool) -> Result<(), DbError> {
    let mode: String = conn.query_row("SELECT mode FROM tournaments WHERE id = ?1", params![tid], |r| r.get(0))
        .optional()?.ok_or(DbError::NotFound)?;
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM matches WHERE tournament_id = ?1", params![tid])?;
    tx.execute("DELETE FROM partnerships WHERE tournament_id = ?1", params![tid])?;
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
    tx.execute("UPDATE tournaments SET status = 'registration', finished_at = NULL WHERE id = ?1", params![tid])?;
    crate::db::audit(&tx, "admin", "restart_tournament", "tournament", Some(tid),
        Some(if shuffle { "shuffle=true" } else { "shuffle=false" }));
    tx.commit()?;
    Ok(())
}

// ============ MESAS ============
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
    if ta <= 0 || tb.map_or(true, |v| v <= 0) {
        return Err(DbError::Validation("Este jogo aguarda o apuramento dos participantes".into()));
    }
    let busy: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM matches WHERE tournament_id = ?1 AND table_no = ?2 AND status = 'playing')",
        params![tid, table], |r| r.get(0))?;
    if busy { return Err(DbError::Validation(format!("Mesa {} já está ocupada", table))); }
    conn.execute("UPDATE matches SET table_no = ?1, status = 'pending', assigned_at = ?2 WHERE id = ?3",
        params![table, now()?, mid])?;
    crate::db::audit(conn, "admin", "assign_table", "match", Some(mid), Some(&format!("table={}", table)));
    Ok(())
}

#[tauri::command]
pub fn unassign_table(db: State<AppDb>, match_id: i64) -> Result<(), DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    unassign_table_impl(&conn, match_id)
}
pub fn unassign_table_impl(conn: &Connection, mid: i64) -> Result<(), DbError> {
    let n = conn.execute("UPDATE matches SET table_no = 0, status = 'draft', assigned_at = NULL
        WHERE id = ?1 AND status = 'pending'", params![mid])?;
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

// ============ EXPORT ============
fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') { format!("\"{}\"", s.replace('"', "\"\"")) }
    else { s.to_string() }
}
fn team_label(conn: &Connection, id: i64) -> Result<String, DbError> {
    let n: Option<String> = conn.query_row("SELECT name FROM teams WHERE id = ?1", params![id], |r| r.get(0))
        .optional()?.ok_or(DbError::NotFound)?;
    if let Some(n) = n { return Ok(n); }
    let mut s = conn.prepare("SELECT p.name FROM team_members tm JOIN players p ON p.id = tm.player_id
        WHERE tm.team_id = ?1 ORDER BY tm.slot")?;
    let names: Vec<String> = s.query_map(params![id], |r| r.get::<_, String>(0))?.collect::<Result<_, _>>()?;
    Ok(if names.is_empty() { "-".into() } else { names.join(" & ") })
}

#[tauri::command]
pub fn export_tournament_csv(db: State<AppDb>, tournament_id: i64) -> Result<String, DbError> {
    let conn = db.conn.lock().map_err(|_| DbError::LockPoisoned)?;
    export_tournament_csv_impl(&conn, tournament_id)
}
pub fn export_tournament_csv_impl(conn: &Connection, tid: i64) -> Result<String, DbError> {
    let t = get_tournament_impl(conn, tid)?;
    let (_, s) = cfg(conn, tid)?;
    let mut csv = String::from("\u{FEFF}");
    csv.push_str(&format!("# Torneio,{}\n# Formato,{}\n# Estado,{}\n# Contagem,{}\n# Jogo,{}\n# Alvo do jogo,{}\n# Pontos V/E/D,{}/{}/{}\n\n",
        csv_escape(&t.name), t.mode, t.status,
        match s.unit { ScoreUnit::Team => "por equipa", ScoreUnit::Player => "por pessoa" },
        match s.mode { ScoreMode::Free => "marcador livre", ScoreMode::Race => "primeiro a X", ScoreMode::Split => "total fixo" },
        if s.mode == ScoreMode::Free { "-".to_string() } else { s.target.to_string() },
        s.win_points, s.draw_points, s.loss_points));

    csv.push_str("=== CLASSIFICACAO ===\n");
    if t.mode == "rotating" {
        csv.push_str("Pos,Pessoa,V,E,D,Pts,PF,PA,Diff\n");
        let mut ps = load_players(conn, tid)?;
        ps.sort_by(|a, b| s.points(b.wins, b.draws, b.losses).cmp(&s.points(a.wins, a.draws, a.losses)));
        for (i, p) in ps.iter().enumerate() {
            csv.push_str(&format!("{},{},{},{},{},{},{},{},{}\n", i + 1, csv_escape(&p.name),
                p.wins, p.draws, p.losses, s.points(p.wins, p.draws, p.losses),
                p.points_for, p.points_against, p.points_for as i64 - p.points_against as i64));
        }
    } else {
        csv.push_str("Pos,Equipa,Pessoas,V,E,D,Pts,PF,PA,Diff\n");
        for (i, tw) in list_teams_impl(conn, tid)?.iter().enumerate() {
            let label = tw.team.name.clone().unwrap_or_else(|| tw.members.iter().map(|m| m.name.clone()).collect::<Vec<_>>().join(" & "));
            let members = tw.members.iter().map(|m| m.name.clone()).collect::<Vec<_>>().join(" & ");
            csv.push_str(&format!("{},{},{},{},{},{},{},{},{},{}\n", i + 1, csv_escape(&label), csv_escape(&members),
                tw.team.wins, tw.team.draws, tw.team.losses,
                s.points(tw.team.wins, tw.team.draws, tw.team.losses),
                tw.team.points_for, tw.team.points_against,
                tw.team.points_for as i64 - tw.team.points_against as i64));
        }
    }
    csv.push_str("\n=== PARTIDAS ===\nRonda,Pos,Mesa,Equipa A,Equipa B,A,B,Estado\n");
    for m in list_matches_impl(conn, tid)? {
        let a = if m.team_a_id > 0 { team_label(conn, m.team_a_id)? } else { "A definir".into() };
        let b = match m.team_b_id {
            Some(id) if id > 0 => team_label(conn, id)?,
            _ => if m.result_type.as_deref() == Some("bye") { "Isento".into() } else { "A definir".into() },
        };
        csv.push_str(&format!("{},{},{},{},{},{},{},{}\n", m.round,
            m.bracket_position.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
            if m.table_no > 0 { m.table_no.to_string() } else { "-".into() },
            csv_escape(&a), csv_escape(&b),
            m.score_a.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
            m.score_b.map(|v| v.to_string()).unwrap_or_else(|| "-".into()), m.status));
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
    let (_, s) = cfg(conn, tid)?;
    let config: serde_json::Value = serde_json::from_str(&t.config_json).unwrap_or(serde_json::json!({}));
    let teams: Vec<serde_json::Value> = list_teams_impl(conn, tid)?.into_iter().map(|tw| serde_json::json!({
        "id": tw.team.id, "name": tw.team.name,
        "members": tw.members.iter().map(|m| m.name.clone()).collect::<Vec<_>>(),
        "wins": tw.team.wins, "draws": tw.team.draws, "losses": tw.team.losses,
        "points": s.points(tw.team.wins, tw.team.draws, tw.team.losses),
        "points_for": tw.team.points_for, "points_against": tw.team.points_against,
    })).collect();
    let matches: Vec<serde_json::Value> = list_matches_impl(conn, tid)?.into_iter().map(|m| serde_json::json!({
        "id": m.id, "round": m.round, "table_no": m.table_no, "bracket_position": m.bracket_position,
        "team_a_id": m.team_a_id, "team_b_id": m.team_b_id, "score_a": m.score_a, "score_b": m.score_b,
        "result_type": m.result_type, "status": m.status,
        "started_at": m.started_at, "finished_at": m.finished_at, "assigned_at": m.assigned_at,
    })).collect();
    Ok(serde_json::to_string_pretty(&serde_json::json!({
        "exported_at": now()?,
        "tournament": { "id": t.id, "preset_id": t.preset_id, "name": t.name, "mode": t.mode,
            "status": t.status, "config": config, "created_at": t.created_at,
            "finished_at": t.finished_at, "seed": t.seed },
        "teams": teams, "players": load_players(conn, tid)?, "matches": matches,
    })).unwrap_or_default())
}

// ============ BACKUP / AUDIT ============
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
    let mut s = conn.prepare("SELECT id, ts, actor, action, entity, entity_id, detail
        FROM audit_log ORDER BY ts DESC, id DESC LIMIT ?1")?;
    let rows = s.query_map(params![limit], |r| Ok(AuditEntry {
        id: r.get(0)?, ts: r.get(1)?, actor: r.get(2)?, action: r.get(3)?,
        entity: r.get(4)?, entity_id: r.get(5)?, detail: r.get(6)? }))?;
    rows.collect::<Result<Vec<_>, _>>().map_err(Into::into)
}

// ============ REMOTO ============
use crate::server::RunningServer;

#[derive(serde::Serialize)]
pub struct RemoteInfo { pub running: bool, pub ip: Option<String>, pub port: Option<u16>, pub has_password: bool }

fn local_ip() -> String {
    local_ip_address::local_ip().map(|i| i.to_string()).unwrap_or_else(|_| "127.0.0.1".into())
}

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