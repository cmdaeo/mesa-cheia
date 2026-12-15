use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{broadcast, RwLock};

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerEvent {
    Refresh { tournament_id: Option<i64> },
}

#[derive(Clone, Debug)]
pub struct Session {
    pub role: String,
    pub expires_at: u64,
}

pub const ADMIN_PRESENCE_TTL_SECS: u64 = 35;

pub struct ServerState {
    pub shutdown: broadcast::Sender<()>,
    pub events: broadcast::Sender<ServerEvent>,
    pub sessions: RwLock<HashMap<String, Session>>,
    pub active_admins: RwLock<HashMap<String, u64>>,
}

impl ServerState {
    pub fn new() -> Arc<Self> {
        let (shutdown, _) = broadcast::channel(1);
        let (events, _) = broadcast::channel(64);
        Arc::new(Self {
            shutdown,
            events,
            sessions: RwLock::new(HashMap::new()),
            active_admins: RwLock::new(HashMap::new()),
        })
    }

    pub fn broadcast_refresh(&self, tournament_id: Option<i64>) {
        let _ = self.events.send(ServerEvent::Refresh { tournament_id });
    }

    pub async fn create_session(&self) -> String {
        let token = uuid::Uuid::new_v4().to_string();
        let mut s = self.sessions.write().await;
        s.insert(
            token.clone(),
            Session {
                role: "admin".into(),
                expires_at: now() + 12 * 3600,
            },
        );
        token
    }

    pub async fn clear_sessions(&self) {
        self.sessions.write().await.clear();
    }

    pub async fn validate(&self, token: &str) -> Option<Session> {
        let s = self.sessions.read().await;
        let session = s.get(token)?;
        if session.expires_at < now() {
            return None;
        }
        Some(session.clone())
    }

    pub async fn remove_session(&self, token: &str) {
        self.sessions.write().await.remove(token);
    }

    pub async fn touch_admin(&self, client_id: &str) {
        let trimmed = client_id.trim();
        if trimmed.is_empty() {
            return;
        }
        let t = now();
        let mut map = self.active_admins.write().await;
        map.retain(|_, ts| t.saturating_sub(*ts) < ADMIN_PRESENCE_TTL_SECS);
        map.insert(trimmed.to_string(), t);
    }

    pub async fn remove_admin(&self, client_id: &str) {
        let trimmed = client_id.trim();
        if trimmed.is_empty() {
            return;
        }
        self.active_admins.write().await.remove(trimmed);
    }

    pub async fn active_admin_ids(&self) -> Vec<String> {
        let t = now();
        let mut map = self.active_admins.write().await;
        map.retain(|_, ts| t.saturating_sub(*ts) < ADMIN_PRESENCE_TTL_SECS);
        map.keys().cloned().collect()
    }

    pub fn signal_shutdown(&self) {
        let _ = self.shutdown.send(());
    }

    pub fn subscribe_events(&self) -> tokio::sync::broadcast::Receiver<ServerEvent> {
        self.events.subscribe()
    }
}
