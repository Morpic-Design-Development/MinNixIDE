use crate::config::write_private;
use crate::context;
use crate::message::Message;
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Local, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;
const TITLE_MAX: usize = 60;

#[derive(Serialize, Deserialize)]
pub struct SessionFile {
    pub version: u32,
    pub root: String,
    pub created_at: String,
    pub updated_at: String,
    pub title: String,
    #[serde(default)]
    pub effort: Option<String>,
    pub messages: Vec<Message>,
}

pub struct Session {
    pub id: String,
    pub effort: Option<String>,
    created_at: String,
    title: Option<String>,
}

pub struct Entry {
    pub id: String,
    pub root: String,
    pub updated_at: String,
    pub messages: usize,
    pub title: String,
}

#[derive(Clone, Debug)]
pub struct Store {
    base: PathBuf,
}

pub fn history_disabled() -> bool {
    std::env::var("MINNIX_NO_HISTORY").map(|v| !matches!(v.trim(), "" | "0")).unwrap_or(false)
}

pub fn project_key(root: &Path) -> String {
    let digest = Sha256::digest(root.to_string_lossy().as_bytes());
    digest[..6].iter().map(|b| format!("{b:02x}")).collect()
}

pub fn title_of(messages: &[Message]) -> String {
    let text = messages
        .iter()
        .filter(|m| m.role == "user" && !context::is_summary(m))
        .find_map(|m| m.content.as_deref().filter(|c| !c.trim().is_empty()))
        .unwrap_or("");
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    one_line.chars().take(TITLE_MAX).collect()
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

impl Entry {
    pub fn line(&self, show_root: bool) -> String {
        let when = DateTime::parse_from_rfc3339(&self.updated_at)
            .map(|d| d.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_else(|_| self.updated_at.clone());
        let base = format!("{}  {}  {} ข้อความ  {}", self.id, when, self.messages, self.title);
        if show_root {
            format!("{base}  [{}]", self.root)
        } else {
            base
        }
    }
}

impl Session {
    pub fn new(store: &Store, root: &Path) -> Self {
        Session { id: store.new_id(root), effort: None, created_at: now(), title: None }
    }
}

impl Store {
    pub fn open_default() -> Option<Store> {
        dirs::data_dir().map(|d| Store { base: d.join("minnix").join("sessions") })
    }

    #[cfg(test)]
    pub fn at(base: PathBuf) -> Store {
        Store { base }
    }

    fn dir(&self, root: &Path) -> PathBuf {
        self.base.join(project_key(root))
    }

    fn path(&self, root: &Path, id: &str) -> Result<PathBuf> {
        if !valid_id(id) {
            bail!("รหัสประวัติไม่ถูกต้อง: {id}");
        }
        Ok(self.dir(root).join(format!("{id}.json")))
    }

    fn new_id(&self, root: &Path) -> String {
        let stamp = Utc::now().format("%Y%m%d-%H%M%S").to_string();
        let dir = self.dir(root);
        let mut id = stamp.clone();
        while dir.join(format!("{id}.json")).exists() {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0);
            id = format!("{stamp}-{:04x}", nanos & 0xffff);
        }
        id
    }

    pub fn save(&self, root: &Path, session: &mut Session, messages: &[Message]) -> Result<()> {
        let title = session.title.get_or_insert_with(|| title_of(messages)).clone();
        let file = SessionFile {
            version: VERSION,
            root: root.display().to_string(),
            created_at: session.created_at.clone(),
            updated_at: now(),
            title,
            effort: session.effort.clone(),
            messages: messages.to_vec(),
        };
        let dir = self.dir(root);
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join(format!("{}.json.tmp", session.id));
        write_private(&tmp, serde_json::to_string(&file)?.as_bytes())?;
        std::fs::rename(&tmp, self.path(root, &session.id)?)?;
        Ok(())
    }

    pub fn exists(&self, root: &Path, id: &str) -> bool {
        self.path(root, id).map(|p| p.is_file()).unwrap_or(false)
    }

    pub fn load(&self, root: &Path, id: &str) -> Result<(Session, Vec<Message>)> {
        let file = read_file(&self.path(root, id)?)?;
        let session = Session { id: id.to_string(), effort: file.effort, created_at: file.created_at, title: Some(file.title) };
        Ok((session, file.messages))
    }

    pub fn list(&self, root: &Path) -> Vec<Entry> {
        entries_in(&self.dir(root))
    }

    pub fn list_all(&self) -> Vec<Entry> {
        let mut all: Vec<Entry> = project_dirs(&self.base).iter().flat_map(|d| entries_in(d)).collect();
        sort_newest(&mut all);
        all
    }

    pub fn delete(&self, root: &Path, id: &str) -> Result<()> {
        std::fs::remove_file(self.path(root, id)?).with_context(|| format!("ลบ {id} ไม่ได้"))
    }

    pub fn delete_project(&self, root: &Path) -> Result<usize> {
        remove_json_in(&self.dir(root))
    }

    pub fn count_all(&self) -> usize {
        project_dirs(&self.base).iter().map(|d| json_files(d).len()).sum()
    }

    pub fn delete_everything(&self) -> Result<usize> {
        let mut n = 0;
        for dir in project_dirs(&self.base) {
            n += remove_json_in(&dir)?;
            let _ = std::fs::remove_dir(&dir);
        }
        Ok(n)
    }
}

fn read_file(path: &Path) -> Result<SessionFile> {
    let text = std::fs::read_to_string(path).with_context(|| format!("อ่าน {} ไม่ได้", path.display()))?;
    let file: SessionFile = serde_json::from_str(&text).context("ไฟล์ประวัติเสียหาย")?;
    if file.version != VERSION {
        bail!("ไฟล์ประวัติเวอร์ชัน {} ไม่รองรับ", file.version);
    }
    Ok(file)
}

fn project_dirs(base: &Path) -> Vec<PathBuf> {
    match std::fs::read_dir(base) {
        Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect(),
        Err(_) => Vec::new(),
    }
}

fn json_files(dir: &Path) -> Vec<PathBuf> {
    match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "json").unwrap_or(false))
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn remove_json_in(dir: &Path) -> Result<usize> {
    let files = json_files(dir);
    for f in &files {
        std::fs::remove_file(f)?;
    }
    Ok(files.len())
}

fn entries_in(dir: &Path) -> Vec<Entry> {
    let mut out: Vec<Entry> = json_files(dir)
        .iter()
        .filter_map(|p| {
            let id = p.file_stem()?.to_string_lossy().into_owned();
            let f = read_file(p).ok()?;
            Some(Entry { id, root: f.root, updated_at: f.updated_at, messages: f.messages.len(), title: f.title })
        })
        .collect();
    sort_newest(&mut out);
    out
}

fn sort_newest(entries: &mut [Entry]) {
    entries.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| b.id.cmp(&a.id)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path().join("sessions"));
        (dir, store)
    }

    fn convo(first: &str) -> Vec<Message> {
        vec![Message::user(first), Message::assistant("ok".into(), Vec::new())]
    }

    fn root() -> PathBuf {
        PathBuf::from("/work/project")
    }

    #[test]
    fn roundtrip_keeps_messages_and_title() {
        let (_d, store) = store();
        let mut s = Session::new(&store, &root());
        let msgs = convo("hello world");
        store.save(&root(), &mut s, &msgs).unwrap();
        let (loaded, back) = store.load(&root(), &s.id).unwrap();
        assert_eq!(loaded.id, s.id);
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].content.as_deref(), Some("hello world"));
        assert_eq!(back[1].role, "assistant");
        assert_eq!(store.list(&root())[0].title, "hello world");
    }

    #[test]
    fn title_is_single_line_and_capped() {
        let long = format!("first\n  line   {}", "x".repeat(100));
        let t = title_of(&convo(&long));
        assert!(!t.contains('\n'));
        assert_eq!(t.chars().count(), 60);
        assert!(t.starts_with("first line xxx"));
    }

    #[test]
    fn title_skips_summary_message() {
        let msgs = vec![context::summary_message("sum"), Message::user("real question")];
        assert_eq!(title_of(&msgs), "real question");
    }

    #[test]
    fn title_survives_resave_after_history_changes() {
        let (_d, store) = store();
        let mut s = Session::new(&store, &root());
        store.save(&root(), &mut s, &convo("original")).unwrap();
        store.save(&root(), &mut s, &convo("different")).unwrap();
        assert_eq!(store.list(&root())[0].title, "original");
    }

    #[test]
    fn list_is_newest_first() {
        let (_d, store) = store();
        let dir = store.dir(&root());
        std::fs::create_dir_all(&dir).unwrap();
        for (id, ts) in [("a", "2026-12-01T10:00:00Z"), ("b", "2026-12-03T10:00:00Z"), ("c", "2026-12-02T10:00:00Z")] {
            let f = SessionFile {
                version: VERSION,
                root: "r".into(),
                created_at: ts.into(),
                updated_at: ts.into(),
                title: id.into(),
                effort: None,
                messages: convo("q"),
            };
            std::fs::write(dir.join(format!("{id}.json")), serde_json::to_string(&f).unwrap()).unwrap();
        }
        let ids: Vec<String> = store.list(&root()).into_iter().map(|e| e.id).collect();
        assert_eq!(ids, ["b", "c", "a"]);
    }

    #[test]
    fn delete_one_and_all() {
        let (_d, store) = store();
        let mut ids = Vec::new();
        for _ in 0..3 {
            let mut s = Session::new(&store, &root());
            store.save(&root(), &mut s, &convo("q")).unwrap();
            ids.push(s.id.clone());
        }
        assert_eq!(store.list(&root()).len(), 3);
        store.delete(&root(), &ids[0]).unwrap();
        assert!(!store.exists(&root(), &ids[0]));
        assert_eq!(store.list(&root()).len(), 2);
        assert_eq!(store.delete_project(&root()).unwrap(), 2);
        assert!(store.list(&root()).is_empty());
    }

    #[test]
    fn same_second_ids_do_not_collide() {
        let (_d, store) = store();
        let mut seen = std::collections::HashSet::new();
        for _ in 0..5 {
            let mut s = Session::new(&store, &root());
            store.save(&root(), &mut s, &convo("q")).unwrap();
            assert!(seen.insert(s.id));
        }
    }

    #[test]
    fn project_key_is_stable_and_distinct() {
        assert_eq!(project_key(Path::new("/a/b")), project_key(Path::new("/a/b")));
        assert_ne!(project_key(Path::new("/a/b")), project_key(Path::new("/a/c")));
        assert_eq!(project_key(Path::new("/a/b")).len(), 12);
    }

    #[test]
    fn broken_file_is_an_error_not_a_panic_and_is_not_listed() {
        let (_d, store) = store();
        let mut s = Session::new(&store, &root());
        store.save(&root(), &mut s, &convo("q")).unwrap();
        let bad = store.path(&root(), "20200101-000000").unwrap();
        std::fs::write(&bad, "{not json").unwrap();
        assert!(store.load(&root(), "20200101-000000").is_err());
        assert_eq!(store.list(&root()).len(), 1);
    }

    #[test]
    fn rejects_path_traversal_ids() {
        let (_d, store) = store();
        assert!(store.load(&root(), "../x").is_err());
        assert!(store.delete(&root(), "..\\x").is_err());
    }

    #[test]
    fn other_project_is_not_visible_but_list_all_sees_both() {
        let (_d, store) = store();
        let other = PathBuf::from("/work/other");
        let mut a = Session::new(&store, &root());
        store.save(&root(), &mut a, &convo("q")).unwrap();
        let mut b = Session::new(&store, &other);
        store.save(&other, &mut b, &convo("q")).unwrap();
        assert_eq!(store.list(&root()).len(), 1);
        assert_eq!(store.list_all().len(), 2);
        assert_eq!(store.count_all(), 2);
        assert_eq!(store.delete_everything().unwrap(), 2);
        assert_eq!(store.count_all(), 0);
    }
}
