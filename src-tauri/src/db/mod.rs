use rusqlite::Connection;
use serde::Serialize;
use std::path::Path;
use std::sync::{Arc, Mutex};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("Erro na base de dados: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("Bloqueio de acesso corrompido")]
    LockPoisoned,
    #[error("Erro de relógio")]
    TimeError,
    #[error("Validação: {0}")]
    Validation(String),
    #[error("Não encontrado")]
    NotFound,
}

pub mod backup;

impl Serialize for DbError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

#[derive(Clone)]
pub struct AppDb {
    pub conn: Arc<Mutex<Connection>>,
}

impl AppDb {
    pub fn init(db_path: &Path) -> Result<Self, DbError> {
        let mut conn = Connection::open(db_path)?;
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        if mode.to_lowercase() != "wal" {
            return Err(DbError::Validation(format!("WAL não ativado: {}", mode)));
        }
        conn.execute_batch(
            "PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;
             PRAGMA wal_autocheckpoint = 1000;
             PRAGMA journal_size_limit = 67108864;",
        )?;
        match conn.query_row::<String, _, _>("PRAGMA integrity_check", [], |r| r.get(0)) {
            Ok(v) if v.eq_ignore_ascii_case("ok") => {}
            Ok(v) => eprintln!("[db] integrity_check = {}", v),
            Err(e) => eprintln!("[db] integrity_check falhou: {}", e),
        }
        Self::migrate(&mut conn)?;
        Ok(Self { conn: Arc::new(Mutex::new(conn)) })
    }

    fn migrate(conn: &mut Connection) -> Result<(), DbError> {
        let tx = conn.transaction()?;
        tx.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS tournaments (
                id INTEGER PRIMARY KEY,
                preset_id TEXT NOT NULL,
                name TEXT NOT NULL,
                mode TEXT NOT NULL,
                status TEXT NOT NULL,
                config_json TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                finished_at INTEGER,
                seed INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS players (
                id INTEGER PRIMARY KEY,
                tournament_id INTEGER NOT NULL,
                name TEXT NOT NULL,
                wins INTEGER NOT NULL DEFAULT 0,
                losses INTEGER NOT NULL DEFAULT 0,
                draws INTEGER NOT NULL DEFAULT 0,
                points_for INTEGER NOT NULL DEFAULT 0,
                points_against INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(tournament_id) REFERENCES tournaments(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS teams (
                id INTEGER PRIMARY KEY,
                tournament_id INTEGER NOT NULL,
                name TEXT,
                player_a_id INTEGER NOT NULL,
                player_b_id INTEGER,
                round_formed INTEGER,
                wins INTEGER NOT NULL DEFAULT 0,
                losses INTEGER NOT NULL DEFAULT 0,
                draws INTEGER NOT NULL DEFAULT 0,
                points_for INTEGER NOT NULL DEFAULT 0,
                points_against INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(tournament_id) REFERENCES tournaments(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS team_members (
                team_id INTEGER NOT NULL,
                player_id INTEGER NOT NULL,
                slot INTEGER NOT NULL,
                PRIMARY KEY (team_id, player_id),
                FOREIGN KEY(team_id) REFERENCES teams(id) ON DELETE CASCADE,
                FOREIGN KEY(player_id) REFERENCES players(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS partnerships (
                id INTEGER PRIMARY KEY,
                tournament_id INTEGER NOT NULL,
                player_a_id INTEGER NOT NULL,
                player_b_id INTEGER NOT NULL,
                round INTEGER NOT NULL,
                team_id INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS matches (
                id INTEGER PRIMARY KEY,
                tournament_id INTEGER NOT NULL,
                round INTEGER NOT NULL,
                table_no INTEGER NOT NULL DEFAULT 0,
                bracket_position INTEGER,
                team_a_id INTEGER NOT NULL DEFAULT 0,
                team_b_id INTEGER,
                score_a INTEGER,
                score_b INTEGER,
                result_type TEXT,
                status TEXT NOT NULL,
                started_at INTEGER,
                finished_at INTEGER,
                assigned_at INTEGER,
                FOREIGN KEY(tournament_id) REFERENCES tournaments(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS audit_log (
                id INTEGER PRIMARY KEY,
                ts INTEGER NOT NULL,
                actor TEXT NOT NULL,
                action TEXT NOT NULL,
                entity TEXT NOT NULL,
                entity_id INTEGER,
                detail TEXT
            );
            CREATE INDEX IF NOT EXISTS idx_matches ON matches(tournament_id, round, status);
            CREATE INDEX IF NOT EXISTS idx_players ON players(tournament_id);
            CREATE INDEX IF NOT EXISTS idx_teams ON teams(tournament_id);
            CREATE INDEX IF NOT EXISTS idx_team_members_player ON team_members(player_id);
            CREATE INDEX IF NOT EXISTS idx_audit_ts ON audit_log(ts);
            "#,
        )?;

        // Migrações incrementais (ignoradas se a coluna já existir).
        let _ = tx.execute("ALTER TABLE tournaments ADD COLUMN seed INTEGER NOT NULL DEFAULT 0", []);
        let _ = tx.execute("ALTER TABLE matches ADD COLUMN assigned_at INTEGER", []);
        let _ = tx.execute("ALTER TABLE matches ADD COLUMN bracket_position INTEGER", []);
        let _ = tx.execute("ALTER TABLE teams ADD COLUMN name TEXT", []);
        let _ = tx.execute("ALTER TABLE teams ADD COLUMN draws INTEGER NOT NULL DEFAULT 0", []);
        let _ = tx.execute("ALTER TABLE players ADD COLUMN draws INTEGER NOT NULL DEFAULT 0", []);
        let _ = tx.execute(
            "CREATE INDEX IF NOT EXISTS idx_matches_bracket
             ON matches(tournament_id, round, bracket_position)",
            [],
        );

        // Backfill: equipas antigas (player_a_id/player_b_id) -> team_members.
        let _ = tx.execute(
            "INSERT OR IGNORE INTO team_members (team_id, player_id, slot)
             SELECT id, player_a_id, 1 FROM teams WHERE player_a_id IS NOT NULL AND player_a_id > 0",
            [],
        );
        let _ = tx.execute(
            "INSERT OR IGNORE INTO team_members (team_id, player_id, slot)
             SELECT id, player_b_id, 2 FROM teams WHERE player_b_id IS NOT NULL AND player_b_id > 0",
            [],
        );
        // Backfill: jogos antigos de bracket usavam table_no como posição.
        let _ = tx.execute(
            "UPDATE matches SET bracket_position = table_no
             WHERE bracket_position IS NULL
               AND tournament_id IN (SELECT id FROM tournaments WHERE mode = 'knockout')",
            [],
        );
        tx.commit()?;
        Ok(())
    }

    pub fn run_migrations_on(conn: &mut Connection) -> Result<(), DbError> {
        Self::migrate(conn)
    }
}

pub fn checkpoint(conn: &Connection) {
    let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
}

pub fn audit(
    conn: &Connection,
    actor: &str,
    action: &str,
    entity: &str,
    entity_id: Option<i64>,
    detail: Option<&str>,
) {
    let _ = conn.execute(
        "INSERT INTO audit_log (ts, actor, action, entity, entity_id, detail)
         VALUES (?, ?, ?, ?, ?, ?)",
        rusqlite::params![
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0),
            actor, action, entity, entity_id, detail,
        ],
    );
}