use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const REPO: &str = "Morpic-Design-Development/MinNixIDE";
const CHECK_EVERY_SECS: u64 = 24 * 60 * 60;
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Serialize, Deserialize)]
struct CheckCache {
    checked_at: u64,
    latest: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.split(['-', '+']).next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

pub fn asset_name() -> Option<&'static str> {
    if cfg!(all(windows, target_arch = "x86_64")) {
        Some("minnix-windows-x64.exe")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("minnix-linux-x64")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("minnix-macos-arm64")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("minnix-macos-x64")
    } else {
        None
    }
}

pub fn expected_sha(sums: &str, asset: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut it = line.split_whitespace();
        let hash = it.next()?;
        let name = it.next()?.trim_start_matches('*');
        (name == asset).then(|| hash.to_lowercase())
    })
}

fn http() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .user_agent(concat!("minnix/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(120))
        .build()?)
}

async fn latest_tag(client: &reqwest::Client) -> Result<String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let release: Release = client.get(url).send().await?.error_for_status()?.json().await?;
    Ok(release.tag_name)
}

fn cache_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("minnix").join("update-check.json"))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn read_cache() -> Option<CheckCache> {
    serde_json::from_str(&std::fs::read_to_string(cache_path()?).ok()?).ok()
}

fn write_cache(latest: &str) {
    let Some(path) = cache_path() else { return };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let cache = CheckCache { checked_at: now(), latest: latest.to_string() };
    if let Ok(text) = serde_json::to_string(&cache) {
        let _ = std::fs::write(path, text);
    }
}

pub async fn newer_release_notice() -> Option<String> {
    if std::env::var_os("MINNIX_NO_UPDATE_CHECK").is_some() {
        return None;
    }
    let latest = match read_cache() {
        Some(c) if now().saturating_sub(c.checked_at) < CHECK_EVERY_SECS => c.latest,
        _ => {
            let client = http().ok()?;
            let tag = tokio::time::timeout(Duration::from_secs(3), latest_tag(&client)).await.ok()?.ok()?;
            write_cache(&tag);
            tag
        }
    };
    is_newer(&latest, CURRENT).then(|| {
        format!("มี MinNix CLI เวอร์ชันใหม่ {latest} (ตอนนี้ v{CURRENT}) · พิมพ์ `minnix update` เพื่ออัปเดต / new version available")
    })
}

pub fn cleanup_old_binary() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
    }
}

fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("old")
}

pub async fn run() -> Result<()> {
    let asset = asset_name().ok_or_else(|| anyhow!("ยังไม่มีไฟล์สำหรับเครื่องนี้ / unsupported platform"))?;
    let client = http()?;
    let tag = latest_tag(&client).await.context("เช็คเวอร์ชันล่าสุดไม่ได้")?;
    write_cache(&tag);
    if !is_newer(&tag, CURRENT) {
        println!("ใช้เวอร์ชันล่าสุดอยู่แล้ว v{CURRENT} / already up to date");
        return Ok(());
    }
    println!("กำลังอัปเดต v{CURRENT} → {tag} ...");
    let base = format!("https://github.com/{REPO}/releases/download/{tag}");
    let sums = client.get(format!("{base}/SHA256SUMS")).send().await?.error_for_status()?.text().await?;
    let expected = expected_sha(&sums, asset).ok_or_else(|| anyhow!("ไม่พบ checksum ของ {asset}"))?;
    let bytes = client.get(format!("{base}/{asset}")).send().await?.error_for_status()?.bytes().await?;
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if actual != expected {
        bail!("checksum ไม่ตรง ยกเลิกการอัปเดต / checksum mismatch");
    }
    replace_self(&bytes)?;
    println!("อัปเดตเป็น {tag} แล้ว / updated");
    Ok(())
}

fn replace_self(bytes: &[u8]) -> Result<()> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().ok_or_else(|| anyhow!("ไม่พบโฟลเดอร์ของ minnix"))?;
    let staged = dir.join(".minnix-update.tmp");
    std::fs::write(&staged, bytes).context("เขียนไฟล์ใหม่ไม่ได้ (สิทธิ์โฟลเดอร์?)")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))?;
    }
    let old = old_path(&exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).context("ย้ายไฟล์เดิมไม่ได้")?;
    if let Err(e) = std::fs::rename(&staged, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(anyhow!(e).context("วางไฟล์ใหม่ไม่ได้ คืนไฟล์เดิมแล้ว"));
    }
    #[cfg(unix)]
    let _ = std::fs::remove_file(&old);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_numerically() {
        assert!(is_newer("v0.10.0", "0.9.9"));
        assert!(is_newer("v0.2.1", "0.2.0"));
        assert!(!is_newer("v0.2.0", "0.2.0"));
        assert!(!is_newer("v0.1.9", "0.2.0"));
        assert!(!is_newer("garbage", "0.2.0"));
        assert_eq!(parse_version("v1.2.3-beta"), Some((1, 2, 3)));
    }

    #[test]
    fn checksum_line_is_matched_by_exact_name() {
        let sums = "aa11  minnix-linux-x64\nBB22  minnix-windows-x64.exe\n";
        assert_eq!(expected_sha(sums, "minnix-windows-x64.exe").as_deref(), Some("bb22"));
        assert_eq!(expected_sha(sums, "minnix-linux"), None);
    }
}
