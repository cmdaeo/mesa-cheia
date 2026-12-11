use rusqlite::Connection;
use std::sync::{Arc, Mutex};

type Db = Arc<Mutex<Connection>>;

#[derive(Debug)]
pub struct BridgeError(pub String);
impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

fn lock(db: &Db) -> Result<std::sync::MutexGuard<'_, Connection>, BridgeError> {
    db.lock().map_err(|_| BridgeError("db lock".into()))
}

pub fn start_tournament(db: &Db, tid: i64) -> Result<(), BridgeError> {
    let mut conn = lock(db)?;
    crate::commands::start_tournament_impl(&mut conn, tid)
        .map(|_| ())
        .map_err(|e| BridgeError(e.to_string()))
}

pub fn next_round(db: &Db, tid: i64) -> Result<(), BridgeError> {
    let mut conn = lock(db)?;
    crate::commands::next_round_impl(&mut conn, tid)
        .map(|_| ())
        .map_err(|e| BridgeError(e.to_string()))
}

pub fn register_result(
    db: &Db,
    mid: i64,
    result_type: &str,
    winner: Option<&str>,
    score_a: Option<u32>,
    score_b: Option<u32>,
) -> Result<(), BridgeError> {
    let mut conn = lock(db)?;
    let input = crate::commands::RegisterResultInput {
        match_id: mid,
        result_type: result_type.into(),
        winner: winner.map(Into::into),
        score_a,
        score_b,
        sets: None,
    };
    crate::commands::register_result_impl(&mut conn, input)
        .map_err(|e| BridgeError(e.to_string()))
}

pub fn revert_result(db: &Db, mid: i64) -> Result<(), BridgeError> {
    let mut conn = lock(db)?;
    crate::commands::revert_result_impl(&mut conn, mid)
        .map_err(|e| BridgeError(e.to_string()))
}

pub fn assign_table(db: &Db, mid: i64, table_no: i64) -> Result<(), BridgeError> {
    let conn = lock(db)?;
    crate::commands::assign_table_impl(&conn, mid, table_no)
        .map_err(|e| BridgeError(e.to_string()))
}

pub fn unassign_table(db: &Db, mid: i64) -> Result<(), BridgeError> {
    let conn = lock(db)?;
    crate::commands::unassign_table_impl(&conn, mid)
        .map_err(|e| BridgeError(e.to_string()))
}

pub fn start_match(db: &Db, mid: i64) -> Result<(), BridgeError> {
    let conn = lock(db)?;
    crate::commands::start_match_impl(&conn, mid)
        .map_err(|e| BridgeError(e.to_string()))
}

pub fn restart_tournament(db: &Db, tid: i64, shuffle: bool) -> Result<(), BridgeError> {
    let mut conn = lock(db)?;
    crate::commands::restart_tournament_impl(&mut conn, tid, shuffle)
        .map_err(|e| BridgeError(e.to_string()))
}

pub fn remove_team(db: &Db, team_id: i64) -> Result<(), BridgeError> {
    let mut conn = lock(db)?;
    crate::commands::remove_team_impl(&mut conn, team_id)
        .map_err(|e| BridgeError(e.to_string()))
}

pub fn remove_player(db: &Db, player_id: i64) -> Result<(), BridgeError> {
    let mut conn = lock(db)?;
    crate::commands::remove_player_impl(&mut conn, player_id)
        .map_err(|e| BridgeError(e.to_string()))
}