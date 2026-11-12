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

        // WAL obrigatório
        let mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        if mode.to_lowercase() != "wal" {
            return Err(DbError::Validation(format!("WAL não ativado: {}", mode)));
        }

        // NORMAL em WAL é seguro (fsync no commit, sync extra apenas em checkpoint)
        // autocheckpoint a cada 1000 páginas (~4 MB) mantém WAL pequeno
        // journal_size_limit evita crescimento anormal
        conn.execute_batch(
            "PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;
             PRAGMA wal_autocheckpoint = 1000;
             PRAGMA journal_size_limit = 67108864;",
        )?;

        // Verificação de integridade - avisa mas não bloqueia o arranque,
        // para que o utilizador veja o estado em vez de uma app que não abre.
        match conn.query_row::<String, _, _>("PRAGMA integrity_check", [], |r| r.get(0)) {
            Ok(v) if v.eq_ignore_ascii_case("ok") => {}
            Ok(v) => eprintln!("[db] integrity_check = {}", v),
            Err(e) => eprintln!("[db] integrity_check falhou ao executar: {}", e),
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
                wins INTEGER DEFAULT 0,
                losses INTEGER DEFAULT 0,
                points_for INTEGER DEFAULT 0,
                points_against INTEGER DEFAULT 0,
                FOREIGN KEY(tournament_id) REFERENCES tournaments(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS teams (
                id INTEGER PRIMARY KEY,
                tournament_id INTEGER NOT NULL,
                player_a_id INTEGER NOT NULL,
                player_b_id INTEGER,
                round_formed INTEGER,
                wins INTEGER DEFAULT 0,
                losses INTEGER DEFAULT 0,
                points_for INTEGER DEFAULT 0,
                points_against INTEGER DEFAULT 0,
                FOREIGN KEY(tournament_id) REFERENCES tournaments(id) ON DELETE CASCADE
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
                table_no INTEGER NOT NULL,
                team_a_id INTEGER NOT NULL,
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
            CREATE INDEX IF NOT EXISTS idx_audit_ts ON audit_log(ts);
            "#,
        )?;

        // Migrações incrementais para bases antigas
        let _ = tx.execute(
            "ALTER TABLE tournaments ADD COLUMN seed INTEGER NOT NULL DEFAULT 0",
            [],
        );
        let _ = tx.execute("ALTER TABLE matches ADD COLUMN assigned_at INTEGER", []);

        tx.commit()?;
        Ok(())
    }
}

/// Força o WAL a ir para o ficheiro principal. Chamado no fecho da app.
pub fn checkpoint(conn: &Connection) {
    let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
}

/// Regista uma ação no audit log (mesma transação da mutação).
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
            actor,
            action,
            entity,
            entity_id,
            detail,
        ],
    );
}