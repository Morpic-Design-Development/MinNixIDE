use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const DEFAULT_BASE_URL: &str = "https://ai.minnu.cloud";

#[derive(Serialize, Deserialize)]
pub struct Credentials {
    pub token: String,
    pub email: Option<String>,
}

pub fn base_url() -> String {
    let raw = std::env::var("MINNIX_BASE_URL").unwrap_or_default();
    let raw = raw.trim();
    let url = if raw.is_empty() { DEFAULT_BASE_URL } else { raw };
    url.trim_end_matches('/').to_string()
}

pub fn credentials_path() -> Result<PathBuf> {
    let dir = dirs::config_dir().context("ไม่พบโฟลเดอร์ config ของผู้ใช้")?;
    Ok(dir.join("minnix").join("credentials.json"))
}

pub fn load_credentials() -> Result<Option<Credentials>> {
    let path = credentials_path()?;
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(Some(
            serde_json::from_str(&text).context("credentials.json เสียหาย ลอง `minnix login` ใหม่")?,
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn save_credentials(creds: &Credentials) -> Result<()> {
    let path = credentials_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    write_private(&path, serde_json::to_string_pretty(creds)?.as_bytes())
}

pub fn delete_credentials() -> Result<()> {
    match std::fs::remove_file(credentials_path()?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

#[cfg(unix)]
pub fn write_private(path: &std::path::Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    file.write_all(data)?;
    Ok(())
}

#[cfg(not(unix))]
pub fn write_private(path: &std::path::Path, data: &[u8]) -> Result<()> {
    std::fs::write(path, data)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_roundtrip_json() {
        let c = Credentials { token: "mnx_x".into(), email: Some("a@b.c".into()) };
        let back: Credentials = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(back.token, "mnx_x");
    }
}
