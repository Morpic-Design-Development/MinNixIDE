use anyhow::{bail, Context, Result};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Workspace {
    root: PathBuf,
}

pub fn simplify(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy().into_owned();
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            let b = rest.as_bytes();
            if b.len() >= 2 && b[1] == b':' {
                return PathBuf::from(rest);
            }
        }
    }
    path
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

impl Workspace {
    pub fn new(dir: &Path) -> Result<Self> {
        let root = simplify(dir.canonicalize().with_context(|| format!("เปิดโฟลเดอร์ไม่ได้: {}", dir.display()))?);
        Ok(Workspace { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn resolve(&self, input: &str) -> Result<PathBuf> {
        if input.contains('\0') {
            bail!("invalid path");
        }
        let given = Path::new(input);
        let joined = if given.is_absolute() { given.to_path_buf() } else { self.root.join(given) };
        let norm = normalize(&joined);
        if !norm.starts_with(&self.root) {
            bail!("path is outside the workspace: {input}");
        }
        let mut probe = norm.clone();
        loop {
            match probe.canonicalize() {
                Ok(real) => {
                    if !simplify(real).starts_with(&self.root) {
                        bail!("path resolves outside the workspace (symlink): {input}");
                    }
                    break;
                }
                Err(_) => {
                    if std::fs::symlink_metadata(&probe).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
                        bail!("dangling symlink in path: {input}");
                    }
                    if !probe.pop() || !probe.starts_with(&self.root) {
                        break;
                    }
                }
            }
        }
        Ok(norm)
    }

    pub fn rel(&self, path: &Path) -> String {
        match path.strip_prefix(&self.root) {
            Ok(p) if p.as_os_str().is_empty() => ".".to_string(),
            Ok(p) => p.to_string_lossy().replace('\\', "/"),
            Err(_) => path.to_string_lossy().replace('\\', "/"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::new(dir.path()).unwrap();
        (dir, ws)
    }

    #[test]
    fn accepts_paths_inside_even_if_missing() {
        let (_d, ws) = ws();
        assert!(ws.resolve("a/b/new.txt").is_ok());
        assert!(ws.resolve("./x/../y.txt").is_ok());
        assert_eq!(ws.rel(&ws.resolve(".").unwrap()), ".");
    }

    #[test]
    fn rejects_parent_escape() {
        let (_d, ws) = ws();
        assert!(ws.resolve("../outside.txt").is_err());
        assert!(ws.resolve("a/../../outside.txt").is_err());
    }

    #[test]
    fn rejects_absolute_outside_and_accepts_absolute_inside() {
        let (_d, ws) = ws();
        let inside = ws.root().join("f.txt");
        assert!(ws.resolve(inside.to_str().unwrap()).is_ok());
        let other = tempfile::tempdir().unwrap();
        assert!(ws.resolve(other.path().join("f.txt").to_str().unwrap()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_pointing_outside() {
        let (_d, ws) = ws();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), ws.root().join("link")).unwrap();
        assert!(ws.resolve("link/secret.txt").is_err());
        assert!(ws.resolve("link").is_err());
    }
}
