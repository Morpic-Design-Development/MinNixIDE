use crate::session::Entry;
use chrono::{DateTime, Local};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub when: String,
    pub messages: usize,
    pub current: bool,
}

pub struct Picker {
    pub folder: String,
    pub rows: Vec<Row>,
    pub selected: usize,
    pub confirm_delete: bool,
}

pub fn when_label(updated_at: &str, now: DateTime<Local>) -> String {
    let Ok(parsed) = DateTime::parse_from_rfc3339(updated_at) else {
        return updated_at.to_string();
    };
    let t = parsed.with_timezone(&Local);
    let days = now.date_naive().signed_duration_since(t.date_naive()).num_days();
    match days {
        0 => format!("วันนี้ {}", t.format("%H:%M")),
        1 => format!("เมื่อวาน {}", t.format("%H:%M")),
        _ => t.format("%Y-%m-%d %H:%M").to_string(),
    }
}

pub fn rows_from(entries: &[Entry], current: Option<&str>, now: DateTime<Local>) -> Vec<Row> {
    entries
        .iter()
        .map(|e| Row {
            id: e.id.clone(),
            title: if e.title.is_empty() { "(ไม่มีชื่อ)".into() } else { e.title.clone() },
            when: when_label(&e.updated_at, now),
            messages: e.messages,
            current: current == Some(e.id.as_str()),
        })
        .collect()
}

impl Picker {
    pub fn new(folder: String, rows: Vec<Row>) -> Self {
        Picker { folder, rows, selected: 0, confirm_delete: false }
    }

    pub fn replace_rows(&mut self, rows: Vec<Row>) {
        self.rows = rows;
        self.selected = self.selected.min(self.rows.len().saturating_sub(1));
        self.confirm_delete = false;
    }

    pub fn selected_id(&self) -> Option<String> {
        self.rows.get(self.selected).map(|r| r.id.clone())
    }

    pub fn step(&mut self, delta: isize) {
        let last = self.rows.len().saturating_sub(1) as isize;
        self.selected = (self.selected as isize + delta).clamp(0, last) as usize;
    }

    pub fn window(&self, height: usize) -> std::ops::Range<usize> {
        let height = height.max(1);
        let start = (self.selected + 1).saturating_sub(height);
        start..(start + height).min(self.rows.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn local(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
    }

    fn rows(n: usize) -> Vec<Row> {
        (0..n).map(|i| Row { id: format!("id{i}"), title: format!("t{i}"), when: String::new(), messages: 2, current: false }).collect()
    }

    #[test]
    fn relative_time_labels() {
        let now = local(2026, 12, 2, 18, 0);
        let iso = |t: DateTime<Local>| t.with_timezone(&chrono::Utc).to_rfc3339();
        assert_eq!(when_label(&iso(local(2026, 12, 2, 14, 52)), now), "วันนี้ 14:52");
        assert_eq!(when_label(&iso(local(2026, 12, 1, 9, 5)), now), "เมื่อวาน 09:05");
        assert_eq!(when_label(&iso(local(2026, 11, 20, 9, 5)), now), "2026-11-20 09:05");
        assert_eq!(when_label("garbage", now), "garbage");
    }

    #[test]
    fn selection_stays_inside_the_list() {
        let mut p = Picker::new("~/w".into(), rows(3));
        p.step(-1);
        assert_eq!(p.selected, 0);
        p.step(1);
        p.step(5);
        assert_eq!(p.selected, 2);
        assert_eq!(p.selected_id().as_deref(), Some("id2"));
    }

    #[test]
    fn window_follows_the_selection() {
        let mut p = Picker::new("~/w".into(), rows(10));
        assert_eq!(p.window(4), 0..4);
        p.selected = 7;
        assert_eq!(p.window(4), 4..8);
    }

    #[test]
    fn replacing_rows_clamps_selection_and_cancels_confirm() {
        let mut p = Picker::new("~/w".into(), rows(3));
        p.selected = 2;
        p.confirm_delete = true;
        p.replace_rows(rows(1));
        assert_eq!((p.selected, p.confirm_delete), (0, false));
        p.replace_rows(Vec::new());
        assert_eq!(p.selected_id(), None);
    }
}
