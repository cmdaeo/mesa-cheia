pub mod auth;
pub mod embedded;
pub mod engine_bridge;
pub mod routes;
pub mod state;

use crate::server::routes::AppState;
use crate::server::state::ServerState;
use rusqlite::Connection;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;

pub struct RunningServer {
    pub state: Arc<ServerState>,
    pub port: u16,
}

pub async fn start(
    db: Arc<Mutex<Connection>>,
    data_dir: PathBuf,
    port: u16,
) -> Result<RunningServer, String> {
    let server = ServerState::new();
    let app_state = AppState {
        server: server.clone(),
        db,
        data_dir,
    };

    let router = routes::build_router(app_state);
    let addr: SocketAddr = format!("0.0.0.0:{}", port).parse().map_err(|e| format!("{}", e))?;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| format!("Porta {} indisponível: {}", port, e))?;

    let actual_port = listener.local_addr().map(|a| a.port()).map_err(|e| e.to_string())?;

    let shutdown = server.shutdown.clone();
    let mut shutdown_rx = shutdown.subscribe();

    tokio::spawn(async move {
        let _ = axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.recv().await;
            })
            .await;
    });

    Ok(RunningServer {
        state: server,
        port: actual_port,
    })
}