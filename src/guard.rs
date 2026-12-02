use std::path::Path;

pub struct SystemPaths {
    pub system_root: Option<String>,
    pub program_files: Vec<String>,
    pub program_data: Option<String>,
    pub home: Option<String>,
}

impl SystemPaths {
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        SystemPaths {
            system_root: var("SystemRoot"),
            program_files: ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].iter().filter_map(|k| var(k)).collect(),
            program_data: var("ProgramData"),
            home: dirs::home_dir().map(|p| p.display().to_string()),
        }
    }
}

fn norm(p: &str) -> String {
    let p = p.strip_prefix(r"\\?\").unwrap_or(p).replace('\\', "/").to_lowercase();
    let trimmed = p.trim_end_matches('/');
    if trimmed.is_empty() && p.starts_with('/') {
        "/".to_string()
    } else {
        trimmed.to_string()
    }
}

fn inside(path: &str, dir: &str) -> bool {
    path == dir || path.strip_prefix(dir).map(|rest| rest.starts_with('/')).unwrap_or(false)
}

pub fn classify(path: &Path, sys: &SystemPaths) -> Option<&'static str> {
    let p = norm(&path.display().to_string());
    let bytes = p.as_bytes();
    let is_drive_root = bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    if is_drive_root || p == "/" {
        return Some("โฟลเดอร์รากของไดรฟ์ / drive root");
    }
    if sys.system_root.as_deref().map(|d| inside(&p, &norm(d))).unwrap_or(false) {
        return Some("โฟลเดอร์ Windows / Windows folder");
    }
    if sys.program_files.iter().any(|d| inside(&p, &norm(d))) {
        return Some("Program Files");
    }
    if sys.program_data.as_deref().map(|d| p == norm(d)).unwrap_or(false) {
        return Some("ProgramData");
    }
    if sys.home.as_deref().map(|d| p == norm(d)).unwrap_or(false) {
        return Some("โฟลเดอร์ผู้ใช้ (home) / home folder");
    }
    const UNIX_EXACT: [&str; 1] = ["/usr"];
    const UNIX_TREE: [&str; 4] = ["/bin", "/etc", "/system", "/library"];
    if UNIX_EXACT.contains(&p.as_str()) || UNIX_TREE.iter().any(|d| inside(&p, d)) {
        return Some("โฟลเดอร์ระบบ / system folder");
    }
    None
}

pub fn refusal(path: &Path, reason: &str) -> String {
    format!(
        "ไม่เริ่มทำงานใน {} ({reason})\nกรุณา cd เข้าโฟลเดอร์โปรเจกต์ก่อนรัน minnix (หรือใช้ --allow-any-dir ถ้าตั้งใจ)\nRefusing to start in {}: cd into a project folder first (or pass --allow-any-dir).",
        path.display(),
        path.display()
    )
}

#[cfg(windows)]
pub fn is_elevated() -> bool {
    std::process::Command::new("net")
        .arg("session")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[cfg(not(windows))]
pub fn is_elevated() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win() -> SystemPaths {
        SystemPaths {
            system_root: Some(r"C:\Windows".into()),
            program_files: vec![r"C:\Program Files".into(), r"C:\Program Files (x86)".into()],
            program_data: Some(r"C:\ProgramData".into()),
            home: Some(r"C:\Users\Sammy".into()),
        }
    }

    fn unix() -> SystemPaths {
        SystemPaths { system_root: None, program_files: vec![], program_data: None, home: Some("/home/sam".into()) }
    }

    fn bad(p: &str, s: &SystemPaths) -> bool {
        classify(Path::new(p), s).is_some()
    }

    #[test]
    fn windows_system_locations_are_refused() {
        let s = win();
        for p in [r"C:\Windows", r"C:\Windows\System32", r"c:\windows\system32\", r"C:\Program Files", r"C:\Program Files (x86)\App", r"C:\ProgramData", r"C:\", "C:", r"C:\Users\Sammy", r"\\?\C:\Windows\System32"] {
            assert!(bad(p, &s), "{p}");
        }
    }

    #[test]
    fn windows_project_folders_are_allowed() {
        let s = win();
        for p in [r"C:\Users\Sammy\proj", r"E:\MinNixIDE", r"C:\ProgramData\myproj", r"C:\WindowsApps", r"C:\Users\SammyX"] {
            assert!(!bad(p, &s), "{p}");
        }
    }

    #[test]
    fn unix_system_locations_are_refused() {
        let s = unix();
        for p in ["/", "/usr", "/bin", "/etc/nginx", "/System/Library", "/Library", "/home/sam"] {
            assert!(bad(p, &s), "{p}");
        }
        for p in ["/usr/local/src/x", "/home/sam/work", "/srv/app", "/etcetera"] {
            assert!(!bad(p, &s), "{p}");
        }
    }
}
