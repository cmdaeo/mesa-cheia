use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize, Deserialize, Default)]
struct AuthFile {
    admin_password_hash: String,
}

fn auth_path(data_dir: &Path) -> PathBuf {
    data_dir.join("auth.json")
}

fn read_file(data_dir: &Path) -> AuthFile {
    std::fs::read_to_string(auth_path(data_dir))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn has_password(data_dir: &Path) -> bool {
    let f = read_file(data_dir);
    !f.admin_password_hash.is_empty()
}

pub fn set_password(data_dir: &Path, password: &str) -> Result<(), String> {
    if password.len() < 4 {
        return Err("A password precisa de pelo menos 4 caracteres".into());
    }
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| e.to_string())?
        .to_string();

    let f = AuthFile { admin_password_hash: hash };
    let json = serde_json::to_string_pretty(&f).map_err(|e| e.to_string())?;
    std::fs::write(auth_path(data_dir), json).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn clear_password(data_dir: &Path) -> Result<(), String> {
    let f = AuthFile {
        admin_password_hash: String::new(),
    };
    let json = serde_json::to_string_pretty(&f).map_err(|e| e.to_string())?;
    std::fs::write(auth_path(data_dir), json).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn verify_password(data_dir: &Path, password: &str) -> bool {
    let f = read_file(data_dir);
    if f.admin_password_hash.is_empty() {
        return false;
    }
    let Ok(parsed) = PasswordHash::new(&f.admin_password_hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}
