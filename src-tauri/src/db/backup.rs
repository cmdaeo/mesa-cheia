use rusqlite::{backup::Backup, Connection};
use std::path::Path;
use std::time::Duration;
use tokio::time::interval;

/// Corre a cada 5 minutos, faz backup atómico e mantém os últimos 20.
pub async fn run(db_path: std::path::PathBuf, backup_dir: std::path::PathBuf) {
    let mut ticker = interval(Duration::from_secs(300));
    ticker.tick().await;
    loop {
        ticker.tick().await;
        if let Err(e) = do_backup(&db_path, &backup_dir) {
            eprintln!("[backup] falhou: {}", e);
        }
        let _ = prune(&backup_dir, 20);
    }
}

fn do_backup(db_path: &Path, backup_dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let dest = backup_dir.join(format!("data-{}.sqlite3", ts));
    let _ = std::fs::remove_file(&dest);

    let src = Connection::open(db_path)?;
    let mut dst = Connection::open(&dest)?;
    let backup = Backup::new(&src, &mut dst)?;
    backup.run_to_completion(100, Duration::from_millis(0), None)?;
    Ok(())
}

fn prune(dir: &Path, keep: usize) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.file_name()
                .to_str()
                .map(|s| s.starts_with("data-") && s.ends_with(".sqlite3"))
                .unwrap_or(false)
        })
        .collect();
    entries.sort_by_key(|e| e.file_name());
    if entries.len() > keep {
        for e in &entries[..entries.len() - keep] {
            let _ = std::fs::remove_file(e.path());
        }
    }
    Ok(())
}
