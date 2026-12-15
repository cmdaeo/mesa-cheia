use rusqlite::{Connection, OptionalExtension};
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
    #[error("Não autorizado: {0}")]
    Unauthorized(String),
    #[error("Não encontrado")]
    NotFound,
    #[error("PIN inválido ou expirado")]
    InvalidPin,
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Internal(String),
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
                id INTEGER PRIMARY KEY, preset_id TEXT NOT NULL, name TEXT NOT NULL,
                mode TEXT NOT NULL, status TEXT NOT NULL, config_json TEXT NOT NULL,
                created_at INTEGER NOT NULL, finished_at INTEGER, seed INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS players (
                id INTEGER PRIMARY KEY, tournament_id INTEGER NOT NULL, name TEXT NOT NULL,
                wins INTEGER NOT NULL DEFAULT 0, losses INTEGER NOT NULL DEFAULT 0,
                draws INTEGER NOT NULL DEFAULT 0, points_for INTEGER NOT NULL DEFAULT 0,
                points_against INTEGER NOT NULL DEFAULT 0, withdrawn INTEGER NOT NULL DEFAULT 0,
                pot INTEGER NOT NULL DEFAULT 0, penalty_points INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(tournament_id) REFERENCES tournaments(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS teams (
                id INTEGER PRIMARY KEY, tournament_id INTEGER NOT NULL, name TEXT,
                player_a_id INTEGER NOT NULL, player_b_id INTEGER, round_formed INTEGER,
                wins INTEGER NOT NULL DEFAULT 0, losses INTEGER NOT NULL DEFAULT 0,
                draws INTEGER NOT NULL DEFAULT 0, points_for INTEGER NOT NULL DEFAULT 0,
                points_against INTEGER NOT NULL DEFAULT 0, withdrawn INTEGER NOT NULL DEFAULT 0,
                penalty_points INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(tournament_id) REFERENCES tournaments(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS team_members (
                team_id INTEGER NOT NULL, player_id INTEGER NOT NULL, slot INTEGER NOT NULL,
                PRIMARY KEY (team_id, player_id),
                FOREIGN KEY(team_id) REFERENCES teams(id) ON DELETE CASCADE,
                FOREIGN KEY(player_id) REFERENCES players(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS partnerships (
                id INTEGER PRIMARY KEY, tournament_id INTEGER NOT NULL,
                player_a_id INTEGER NOT NULL, player_b_id INTEGER NOT NULL,
                round INTEGER NOT NULL, team_id INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS tournament_stages (
                id INTEGER PRIMARY KEY,
                tournament_id INTEGER NOT NULL,
                stage_index INTEGER NOT NULL,
                name TEXT NOT NULL,
                format TEXT NOT NULL,
                team_size INTEGER NOT NULL,
                team_formation_json TEXT NOT NULL,
                advancement_json TEXT NOT NULL,
                scoring_override_json TEXT,
                scheduling_policy_json TEXT NOT NULL,
                match_priority INTEGER NOT NULL DEFAULT 100,
                status TEXT NOT NULL DEFAULT 'pending',
                FOREIGN KEY(tournament_id) REFERENCES tournaments(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS matches (
                id INTEGER PRIMARY KEY, tournament_id INTEGER NOT NULL, round INTEGER NOT NULL,
                table_no INTEGER NOT NULL DEFAULT 0, bracket_position INTEGER,
                team_a_id INTEGER NOT NULL DEFAULT 0, team_b_id INTEGER,
                score_a INTEGER, score_b INTEGER, result_type TEXT, status TEXT NOT NULL,
                started_at INTEGER, finished_at INTEGER, assigned_at INTEGER, sets_json TEXT,
                table_id INTEGER, stage_id INTEGER, stage TEXT NOT NULL DEFAULT 'main',
                FOREIGN KEY(tournament_id) REFERENCES tournaments(id) ON DELETE CASCADE,
                FOREIGN KEY(stage_id) REFERENCES tournament_stages(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS tables (
                id INTEGER PRIMARY KEY, tournament_id INTEGER NOT NULL,
                name TEXT NOT NULL, tags_json TEXT NOT NULL DEFAULT '[]',
                is_active INTEGER NOT NULL DEFAULT 1, display_order INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(tournament_id) REFERENCES tournaments(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS table_referee_pins (
                pin TEXT PRIMARY KEY, table_id INTEGER NOT NULL, tournament_id INTEGER NOT NULL,
                match_id INTEGER, created_at INTEGER NOT NULL, expires_at INTEGER NOT NULL,
                FOREIGN KEY(table_id) REFERENCES tables(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS referee_claims (
                table_id INTEGER PRIMARY KEY,
                tournament_id INTEGER NOT NULL,
                match_id INTEGER,
                round INTEGER,
                referee_client_id TEXT NOT NULL,
                claimed_at INTEGER NOT NULL,
                last_seen_at INTEGER NOT NULL,
                released INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(table_id) REFERENCES tables(id) ON DELETE CASCADE,
                FOREIGN KEY(tournament_id) REFERENCES tournaments(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS player_draw_prefs (
                player_id INTEGER NOT NULL, pref_type TEXT NOT NULL, target_id INTEGER NOT NULL,
                PRIMARY KEY (player_id, pref_type, target_id),
                FOREIGN KEY(player_id) REFERENCES players(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS stage_participants (
                id INTEGER PRIMARY KEY,
                stage_id INTEGER NOT NULL,
                player_id INTEGER NOT NULL,
                team_id INTEGER,
                source_stage_id INTEGER,
                advanced_at INTEGER,
                FOREIGN KEY(stage_id) REFERENCES tournament_stages(id) ON DELETE CASCADE,
                FOREIGN KEY(player_id) REFERENCES players(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS penalties (
                id INTEGER PRIMARY KEY,
                tournament_id INTEGER NOT NULL,
                target_type TEXT NOT NULL,
                target_id INTEGER NOT NULL,
                points INTEGER NOT NULL,
                reason TEXT,
                created_at INTEGER NOT NULL,
                FOREIGN KEY(tournament_id) REFERENCES tournaments(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS referee_requests (
                id INTEGER PRIMARY KEY,
                tournament_id INTEGER NOT NULL,
                match_id INTEGER NOT NULL,
                table_id INTEGER NOT NULL,
                pin TEXT NOT NULL,
                request_type TEXT NOT NULL,
                payload_json TEXT,
                status TEXT NOT NULL DEFAULT 'pending',
                ignored_by_json TEXT NOT NULL DEFAULT '[]',
                resolved_by TEXT,
                resolution_note TEXT,
                created_at INTEGER NOT NULL,
                resolved_at INTEGER,
                FOREIGN KEY(tournament_id) REFERENCES tournaments(id) ON DELETE CASCADE,
                FOREIGN KEY(match_id) REFERENCES matches(id) ON DELETE CASCADE,
                FOREIGN KEY(table_id) REFERENCES tables(id) ON DELETE CASCADE
            );
            CREATE TABLE IF NOT EXISTS audit_log (
                id INTEGER PRIMARY KEY, ts INTEGER NOT NULL, actor TEXT NOT NULL,
                action TEXT NOT NULL, entity TEXT NOT NULL, entity_id INTEGER, detail TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_penalties_tournament ON penalties(tournament_id, target_type, target_id);
            CREATE INDEX IF NOT EXISTS idx_matches ON matches(tournament_id, round, status);
            CREATE INDEX IF NOT EXISTS idx_matches_table ON matches(table_id, status);
            CREATE INDEX IF NOT EXISTS idx_matches_stage_id ON matches(stage_id, status);
            CREATE INDEX IF NOT EXISTS idx_matches_tournament_stage ON matches(tournament_id, stage);
            CREATE INDEX IF NOT EXISTS idx_matches_bracket ON matches(tournament_id, round, bracket_position);
            CREATE INDEX IF NOT EXISTS idx_players ON players(tournament_id);
            CREATE INDEX IF NOT EXISTS idx_teams ON teams(tournament_id);
            CREATE INDEX IF NOT EXISTS idx_team_members_player ON team_members(player_id);
            CREATE INDEX IF NOT EXISTS idx_audit_ts ON audit_log(ts);
            CREATE INDEX IF NOT EXISTS idx_tables_tournament ON tables(tournament_id);
            CREATE INDEX IF NOT EXISTS idx_pins_expires ON table_referee_pins(expires_at);
            CREATE INDEX IF NOT EXISTS idx_ref_req_status ON referee_requests(status, tournament_id);
            CREATE INDEX IF NOT EXISTS idx_ref_req_match ON referee_requests(match_id, status);
            CREATE INDEX IF NOT EXISTS idx_referee_claims_match ON referee_claims(match_id);
            "#,
        )?;

        let _ = tx.execute("ALTER TABLE tournaments ADD COLUMN seed INTEGER NOT NULL DEFAULT 0", []);
        let _ = tx.execute("ALTER TABLE matches ADD COLUMN assigned_at INTEGER", []);
        let _ = tx.execute("ALTER TABLE matches ADD COLUMN bracket_position INTEGER", []);
        let _ = tx.execute("ALTER TABLE teams ADD COLUMN name TEXT", []);
        let _ = tx.execute("ALTER TABLE teams ADD COLUMN draws INTEGER NOT NULL DEFAULT 0", []);
        let _ = tx.execute("ALTER TABLE players ADD COLUMN draws INTEGER NOT NULL DEFAULT 0", []);
        let _ = tx.execute("ALTER TABLE teams ADD COLUMN withdrawn INTEGER NOT NULL DEFAULT 0", []);
        let _ = tx.execute("ALTER TABLE players ADD COLUMN withdrawn INTEGER NOT NULL DEFAULT 0", []);
        let _ = tx.execute("ALTER TABLE matches ADD COLUMN sets_json TEXT", []);
        let _ = tx.execute("ALTER TABLE players ADD COLUMN pot INTEGER NOT NULL DEFAULT 0", []);
        let _ = tx.execute("ALTER TABLE matches ADD COLUMN table_id INTEGER", []);
        let _ = tx.execute("ALTER TABLE teams ADD COLUMN penalty_points INTEGER NOT NULL DEFAULT 0", []);
        let _ = tx.execute("ALTER TABLE players ADD COLUMN penalty_points INTEGER NOT NULL DEFAULT 0", []);
        let _ = tx.execute("ALTER TABLE matches ADD COLUMN stage TEXT NOT NULL DEFAULT 'main'", []);
        let _ = tx.execute("ALTER TABLE matches ADD COLUMN stage_id INTEGER", []);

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
        let _ = tx.execute(
            "UPDATE matches SET bracket_position = table_no
             WHERE bracket_position IS NULL AND tournament_id IN (SELECT id FROM tournaments WHERE mode = 'knockout')",
            [],
        );
        let _ = tx.execute(
            "INSERT INTO penalties (tournament_id, target_type, target_id, points, reason, created_at)
             SELECT tournament_id, 'team', id, penalty_points, 'legacy_migration', strftime('%s','now')
             FROM teams
             WHERE penalty_points != 0
               AND NOT EXISTS (
                   SELECT 1 FROM penalties p
                   WHERE p.tournament_id = teams.tournament_id AND p.target_type = 'team' AND p.target_id = teams.id
               )",
            [],
        );
        let _ = tx.execute(
            "INSERT INTO penalties (tournament_id, target_type, target_id, points, reason, created_at)
             SELECT tournament_id, 'player', id, penalty_points, 'legacy_migration', strftime('%s','now')
             FROM players
             WHERE penalty_points != 0
               AND NOT EXISTS (
                   SELECT 1 FROM penalties p
                   WHERE p.tournament_id = players.tournament_id AND p.target_type = 'player' AND p.target_id = players.id
               )",
            [],
        );

        let tournaments: Vec<i64> = {
            let mut s = tx.prepare("SELECT id FROM tournaments")?;
            s.query_map([], |r| r.get::<_, i64>(0))?.collect::<Result<_, _>>()?
        };
        for tid in tournaments {
            let table_nos: Vec<i64> = {
                let mut s = tx.prepare("SELECT DISTINCT table_no FROM matches WHERE tournament_id = ?1 AND table_no > 0")?;
                s.query_map(rusqlite::params![tid], |r| r.get::<_, i64>(0))?.collect::<Result<_, _>>()?
            };
            for tn in table_nos {
                let existing: Option<i64> = tx
                    .query_row(
                        "SELECT id FROM tables WHERE tournament_id = ?1 AND name = ?2",
                        rusqlite::params![tid, format!("Mesa {}", tn)],
                        |r| r.get(0),
                    )
                    .optional()?;
                if existing.is_none() {
                    tx.execute(
                        "INSERT INTO tables (tournament_id, name, display_order) VALUES (?1, ?2, ?3)",
                        rusqlite::params![tid, format!("Mesa {}", tn), tn],
                    )?;
                    let new_id = tx.last_insert_rowid();
                    tx.execute(
                        "UPDATE matches SET table_id = ?1 WHERE tournament_id = ?2 AND table_no = ?3",
                        rusqlite::params![new_id, tid, tn],
                    )?;
                }
            }
        }

        tx.commit()?;
        Ok(())
    }

    #[cfg(test)]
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
        "INSERT INTO audit_log (ts, actor, action, entity, entity_id, detail) VALUES (?, ?, ?, ?, ?, ?)",
        rusqlite::params![
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0),
            actor,
            action,
            entity,
            entity_id,
            detail,
        ],
    );
}
