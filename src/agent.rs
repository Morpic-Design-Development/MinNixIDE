use crate::api::{ApiError, ChatResponse, Client, Delta};
use crate::context::{self, ContextState};
use crate::effort::Effort;
use crate::message::{Message, ToolCall};
use crate::permissions::{Action, Permissions, Verdict};
use crate::session::{Entry, Session, Store};
use crate::tools::{self, Workspace};
use crate::sink::{Event, Sink};
use crate::ui::{self, Choice};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

pub const MAX_ROUNDS: usize = 40;
const DENIED: &str = "error: the user denied this action. Do not retry it; ask the user what to do instead.";
const DENIED_ONE_SHOT: &str =
    "error: denied because this is non-interactive mode; the user must pass --allow-edits or --allow-shell.";

pub struct Agent {
    client: Client,
    ws: Workspace,
    perms: Permissions,
    history: Vec<Message>,
    ctx: ContextState,
    system: String,
    tools: Vec<Value>,
    model: Option<String>,
    effort: Effort,
    safe_len: usize,
    store: Option<Store>,
    session: Option<Session>,
    sink: Sink,
}

impl Agent {
    pub async fn new(
        client: Client,
        ws: Workspace,
        perms: Permissions,
        effort: Effort,
        store: Option<Store>,
        sink: Sink,
    ) -> Result<Self> {
        let wanted = std::env::var("MINNIX_MODEL").ok().filter(|m| !m.trim().is_empty());
        let (model, limit) = match client.models().await {
            Ok(models) => {
                let chosen = match &wanted {
                    Some(id) => models.iter().find(|m| &m.id == id),
                    None => models.iter().find(|m| m.available).or_else(|| models.first()),
                };
                (
                    chosen.map(|m| m.id.clone()).or(wanted),
                    chosen.and_then(|m| m.context_limit).unwrap_or(context::DEFAULT_LIMIT),
                )
            }
            Err(e @ (ApiError::Unauthorized | ApiError::NoAccess(_))) => return Err(e.into()),
            Err(e) => {
                sink.info(format!("ดึงรายการโมเดลไม่ได้ ({e}) ใช้ค่าเริ่มต้น {} โทเคน", context::DEFAULT_LIMIT));
                (wanted, context::DEFAULT_LIMIT)
            }
        };
        let system = crate::prompt::system_prompt(ws.root());
        Ok(Agent {
            client,
            ws,
            perms,
            history: Vec::new(),
            ctx: ContextState::new(limit),
            system,
            tools: tools::definitions(),
            model,
            effort,
            safe_len: 0,
            store,
            session: None,
            sink,
        })
    }

    pub fn effort(&self) -> Effort {
        self.effort
    }

    pub fn set_effort(&mut self, effort: Effort) {
        if self.effort != effort {
            self.effort = effort;
            self.persist();
        }
    }

    pub fn session_id(&self) -> Option<String> {
        self.session.as_ref().map(|s| s.id.clone())
    }

    pub fn sink(&self) -> Sink {
        self.sink.clone()
    }

    pub fn model_label(&self) -> String {
        self.model.clone().unwrap_or_else(|| "Auto".to_string())
    }

    pub fn context_usage(&self) -> (u64, u64) {
        (self.ctx.used.unwrap_or(0), self.ctx.limit)
    }

    pub fn root_display(&self) -> String {
        self.ws.root().display().to_string()
    }

    pub fn history_enabled(&self) -> bool {
        self.store.is_some()
    }

    fn persist(&mut self) {
        let Some(store) = &self.store else { return };
        if self.history.is_empty() {
            return;
        }
        let root = self.ws.root();
        let session = self.session.get_or_insert_with(|| Session::new(store, root));
        session.effort = Some(self.effort.key().to_string());
        if let Err(e) = store.save(root, session, &self.history) {
            self.sink.info(format!("บันทึกประวัติไม่สำเร็จ: {e:#}"));
        }
    }

    pub fn resume(&mut self, id: &str) -> Result<String> {
        let store = self.store.as_ref().ok_or_else(|| anyhow!("ปิดการบันทึกประวัติอยู่"))?;
        let (session, messages) = store.load(self.ws.root(), id)?;
        if let Some(effort) = session.effort.as_deref().and_then(Effort::parse) {
            self.effort = effort;
        }
        let count = messages.len();
        self.ctx.used = Some(context::estimate_tokens(&messages));
        self.ctx.compacted = 0;
        self.history = messages;
        self.safe_len = count;
        let line = format!("กลับมาต่อแชต {} · {count} ข้อความ · {}", session.id, self.ctx.status_line());
        self.session = Some(session);
        Ok(line)
    }

    pub fn transcript(&self) -> Vec<(bool, String)> {
        let mut out: Vec<(bool, String)> = self
            .history
            .iter()
            .filter(|m| (m.role == "user" && !context::is_summary(m)) || (m.role == "assistant"))
            .filter_map(|m| m.content.as_ref().filter(|c| !c.trim().is_empty()).map(|c| (m.role == "user", c.clone())))
            .collect();
        let skip = out.len().saturating_sub(40);
        out.drain(..skip);
        out
    }

    pub fn latest_session_id(&self) -> Option<String> {
        self.sessions().into_iter().next().map(|e| e.id)
    }

    pub fn has_session(&self, id: &str) -> bool {
        self.store.as_ref().map(|s| s.exists(self.ws.root(), id)).unwrap_or(false)
    }

    pub fn sessions(&self) -> Vec<Entry> {
        self.store.as_ref().map(|s| s.list(self.ws.root())).unwrap_or_default()
    }

    pub fn delete_session(&mut self, id: &str) -> Result<()> {
        let store = self.store.as_ref().ok_or_else(|| anyhow!("ปิดการบันทึกประวัติอยู่"))?;
        store.delete(self.ws.root(), id)?;
        if self.session.as_ref().map(|s| s.id == id).unwrap_or(false) {
            self.clear();
        }
        Ok(())
    }

    pub fn delete_all_sessions(&mut self) -> Result<usize> {
        let store = self.store.as_ref().ok_or_else(|| anyhow!("ปิดการบันทึกประวัติอยู่"))?;
        let n = store.delete_project(self.ws.root())?;
        if self.session.is_some() {
            self.clear();
        }
        Ok(n)
    }

    pub async fn run_turn(&mut self, input: &str) -> Result<bool> {
        self.history.push(Message::user(input));
        self.safe_len = self.history.len();
        let sink = self.sink.clone();
        let outcome = tokio::select! {
            r = self.drive() => Some(r),
            _ = sink.cancelled() => None,
        };
        if outcome.is_none() {
            self.history.truncate(self.safe_len);
        }
        self.persist();
        match outcome {
            Some(r) => r.map(|_| false),
            None => {
                self.sink.emit(Event::Cancelled);
                Ok(true)
            }
        }
    }

    async fn drive(&mut self) -> Result<()> {
        for _ in 0..MAX_ROUNDS {
            let resp = self.complete().await?;
            if let Some(total) = resp.usage_total {
                self.ctx.used = Some(total);
            }
            let (used, limit) = self.context_usage();
            self.sink.emit(Event::Context { used, limit });
            if resp.content.is_empty() && resp.tool_calls.is_empty() {
                self.sink.info("(โมเดลไม่ได้ตอบอะไร / empty response)");
                return Ok(());
            }
            let calls = resp.tool_calls.clone();
            self.history.push(Message::assistant(resp.content, resp.tool_calls));
            if calls.is_empty() {
                self.safe_len = self.history.len();
                return Ok(());
            }
            for call in &calls {
                let out = self.run_tool(call).await;
                self.sink.emit(Event::ToolDone);
                self.history.push(Message::tool(&call.id, out));
            }
            self.safe_len = self.history.len();
        }
        self.sink.error(format!("ครบ {MAX_ROUNDS} รอบแล้ว หยุดเพื่อความปลอดภัย พิมพ์ต่อได้เลย (round cap reached)"));
        Ok(())
    }

    async fn complete(&mut self) -> Result<ChatResponse> {
        if self.ctx.should_compact() {
            self.sink.info("บริบทเกือบเต็ม กำลังสรุปประวัติเก่า...");
            if let Err(e) = self.compact().await {
                self.sink.info(format!("สรุปอัตโนมัติไม่สำเร็จ: {e:#}"));
            }
        }
        self.safe_len = self.history.len();
        match self.send().await {
            Err(ApiError::ContextLength) => {
                self.sink.info("เซิร์ฟเวอร์แจ้งบริบทเต็ม กำลังสรุปประวัติเก่าแล้วลองใหม่...");
                self.compact().await?;
                self.safe_len = self.history.len();
                Ok(self.send().await?)
            }
            other => Ok(other?),
        }
    }

    async fn send(&self) -> Result<ChatResponse, ApiError> {
        let mut messages = Vec::with_capacity(self.history.len() + 1);
        messages.push(Message::system(self.system.clone()));
        messages.extend(self.history.iter().cloned());
        let mut thinking_shown = false;
        let mut printed = false;
        let mut thinking_open = false;
        let mut ends_with_newline = true;
        let sink = &self.sink;
        let mut on_delta = |d: &Delta| match d {
            Delta::Reasoning(t) => {
                if !thinking_shown {
                    thinking_shown = true;
                    sink.emit(Event::Thinking);
                }
                thinking_open = true;
                sink.emit(Event::Reasoning(t.clone()));
            }
            Delta::ToolArgs { index, name, progress } => {
                if thinking_open {
                    thinking_open = false;
                    sink.emit(Event::ThinkingEnd);
                }
                sink.emit(Event::Writing { index: *index, label: crate::partial::label(name, progress), tail: progress.tail.clone() });
            }
            Delta::Text(t) => {
                if thinking_open {
                    thinking_open = false;
                    sink.emit(Event::ThinkingEnd);
                }
                printed = true;
                ends_with_newline = t.ends_with('\n');
                sink.emit(Event::Text(t.clone()));
            }
        };
        let resp = self
            .client
            .chat_stream(self.model.as_deref(), &messages, &self.tools, self.effort.api(), &mut on_delta)
            .await?;
        if thinking_open {
            self.sink.emit(Event::ThinkingEnd);
        }
        if printed {
            self.sink.emit(Event::TextEnd { newline: !ends_with_newline });
        }
        Ok(resp)
    }

    pub async fn compact(&mut self) -> Result<()> {
        let cut = context::split_point(&self.history)
            .ok_or_else(|| anyhow!("ยังไม่มีประวัติเก่าพอให้สรุป (nothing to compact)"))?;
        let transcript = context::transcript(&self.history[..cut], (self.ctx.limit / 2) as usize);
        let request = [
            Message::system(context::SUMMARY_SYSTEM),
            Message::user(context::summary_request(&transcript)),
        ];
        let summary = self.client.chat_once(self.model.as_deref(), &request, 1024).await?;
        if summary.is_empty() {
            bail!("เซิร์ฟเวอร์ส่งสรุปว่างเปล่า (empty summary)");
        }
        self.history = context::rebuild(std::mem::take(&mut self.history), cut, &summary);
        self.ctx.compacted += 1;
        self.ctx.used = Some(context::estimate_tokens(&self.history));
        self.safe_len = self.history.len();
        self.persist();
        Ok(())
    }

    pub fn clear(&mut self) {
        self.session = None;
        self.history.clear();
        self.ctx.used = None;
        self.ctx.compacted = 0;
        self.safe_len = 0;
    }

    pub fn context_report(&self) -> String {
        let compacted = if self.ctx.compacted == 0 {
            "ยังไม่เคยสรุป".to_string()
        } else {
            format!("สรุปแล้ว {} ครั้ง", self.ctx.compacted)
        };
        format!("{} · {} ข้อความ · {compacted}", self.ctx.status_line(), self.history.len())
    }

    async fn run_tool(&mut self, call: &ToolCall) -> String {
        let name = call.function.name.as_str();
        if !tools::is_known(name) {
            return format!("error: unknown tool: {name}");
        }
        let raw = call.function.arguments.trim();
        let args: Value = if raw.is_empty() {
            json!({})
        } else {
            match serde_json::from_str(raw) {
                Ok(v) => v,
                Err(e) => return format!("error: arguments are not valid JSON: {e}"),
            }
        };
        self.sink.emit(Event::Tool { name: name.to_string(), summary: ui::tool_summary(&args) });
        let action = match name {
            "edit_file" | "write_file" => Some(Action::Edit),
            "run_shell" => match tools::shell::command_of(&args) {
                Some(cmd) => Some(Action::Shell(cmd)),
                None => return "error: missing command".into(),
            },
            _ => None,
        };
        if let Some(action) = action {
            let preview = match tools::preview(&self.ws, name, &args) {
                Ok(p) => p,
                Err(e) => return format!("error: {e}"),
            };
            match self.perms.verdict(&action) {
                Verdict::Allow => {}
                Verdict::Deny => return DENIED_ONE_SHOT.into(),
                Verdict::Ask => match self.sink.ask(&preview, &action).await {
                    Choice::Yes => {}
                    Choice::Always => self.perms.grant_session(&action),
                    Choice::No => return DENIED.into(),
                },
            }
        }
        tools::execute(&self.ws, name, &args).await
    }
}
