use crate::permissions::Action;
use crate::tools::Preview;
use crate::ui::{self, Choice};
use std::sync::Arc;
use tokio::sync::{mpsc::UnboundedSender, oneshot, Notify};

pub enum Event {
    Info(String),
    Error(String),
    Line(String),
    Thinking,
    Reasoning(String),
    ThinkingEnd,
    Writing { index: usize, label: String, tail: Vec<String> },
    Text(String),
    TextEnd { newline: bool },
    Tool { name: String, summary: String },
    ToolDone,
    Context { used: u64, limit: u64 },
    Cancelled,
    Ask { preview: Preview, action: Action, reply: oneshot::Sender<Choice> },
    Confirm { question: String, reply: oneshot::Sender<bool> },
}

#[derive(Clone)]
pub enum Sink {
    Plain,
    Tui { tx: UnboundedSender<Event>, cancel: Arc<Notify> },
}

impl Sink {
    pub fn is_tui(&self) -> bool {
        matches!(self, Sink::Tui { .. })
    }

    pub fn emit(&self, event: Event) {
        match self {
            Sink::Plain => ui::render_plain(event),
            Sink::Tui { tx, .. } => {
                let _ = tx.send(event);
            }
        }
    }

    pub fn info(&self, msg: impl Into<String>) {
        self.emit(Event::Info(msg.into()));
    }

    pub fn error(&self, msg: impl Into<String>) {
        self.emit(Event::Error(msg.into()));
    }

    pub fn line(&self, msg: impl Into<String>) {
        self.emit(Event::Line(msg.into()));
    }

    pub async fn ask(&self, preview: &Preview, action: &Action) -> Choice {
        match self {
            Sink::Plain => tokio::task::block_in_place(|| ui::ask(preview, action)),
            Sink::Tui { tx, .. } => {
                let (reply, answer) = oneshot::channel();
                let event = Event::Ask { preview: preview.clone(), action: action.clone(), reply };
                if tx.send(event).is_err() {
                    return Choice::No;
                }
                answer.await.unwrap_or(Choice::No)
            }
        }
    }

    pub async fn confirm(&self, question: &str) -> bool {
        match self {
            Sink::Plain => tokio::task::block_in_place(|| ui::confirm(question)),
            Sink::Tui { tx, .. } => {
                let (reply, answer) = oneshot::channel();
                if tx.send(Event::Confirm { question: question.to_string(), reply }).is_err() {
                    return false;
                }
                answer.await.unwrap_or(false)
            }
        }
    }

    pub async fn cancelled(&self) {
        match self {
            Sink::Plain => {
                let _ = tokio::signal::ctrl_c().await;
            }
            Sink::Tui { cancel, .. } => cancel.notified().await,
        }
    }
}
