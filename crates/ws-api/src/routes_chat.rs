//! Multi-turn chat with the assistant, streamed.
//!
//! The model is reached only through the configured client program
//! (`[assistant] command` and `args`): argv only, never a shell, one request at a time
//! with a FIFO queue whose positions are broadcast, and a hard timeout.
//! Conversations are stored as chat messages; deltas go out live on
//! `GET /api/chat/stream`, and each stored message is also an event on the
//! main log, so every open window (docked panel or pop-out) stays in sync.
use crate::auth::Identity;
use crate::assistant_sources;
use crate::config::AssistantConfig;
use crate::error::{blocking, ApiError, ApiResult};
use crate::routes_library::require_page;
use crate::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::Json;
use futures_util::stream::{self, Stream};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::path::Path as FsPath;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tempfile::NamedTempFile;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::broadcast;
use ws_core::{valid_key, Author, COLLECTION_FINDING, COLLECTION_TEXT};
use ws_store::ChatMessage;

/// Longest wait for one answer.
pub const CHAT_TIMEOUT: Duration = Duration::from_secs(600);
/// Questions waiting or running at once; more are refused.
pub const MAX_QUEUE: usize = 6;
const SOURCE_LIMIT: usize = 60 * 1024;
const PAGE_LIMIT: usize = 40 * 1024;
const HISTORY_LIMIT: usize = 24 * 1024;
const HISTORY_TURNS: usize = 20;
const BUSY: &str = "The assistant is busy, try again in a bit.";
const FAILED: &str = "The assistant could not answer right now. Please try again later.";

/// One queued question.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct JobInfo {
    pub job: u64,
    /// Empty when the job belongs to someone else (see [`ChatUpdate::for_viewer`]).
    pub conversation: String,
    #[serde(skip)]
    pub owner: String,
}

/// What the live chat stream carries.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatUpdate {
    /// The whole queue, running job first.
    Queue { jobs: Vec<JobInfo> },
    /// A piece of the answer being written.
    Delta {
        conversation: String,
        job: u64,
        text: String,
        #[serde(skip)]
        owner: String,
    },
    /// The answer (or notice) is stored.
    Done {
        conversation: String,
        job: u64,
        message_id: i64,
        outcome: String,
        #[serde(skip)]
        owner: String,
    },
}

impl ChatUpdate {
    /// What `viewer` may see of this update: their own deltas and answers, and
    /// the queue with other people's conversations blanked (positions only).
    pub fn for_viewer(&self, viewer: &str) -> Option<ChatUpdate> {
        match self {
            ChatUpdate::Queue { jobs } => Some(ChatUpdate::Queue {
                jobs: jobs
                    .iter()
                    .map(|j| JobInfo {
                        job: j.job,
                        conversation: if j.owner == viewer { j.conversation.clone() } else { String::new() },
                        owner: j.owner.clone(),
                    })
                    .collect(),
            }),
            ChatUpdate::Delta { owner, .. } | ChatUpdate::Done { owner, .. } => (owner == viewer).then(|| self.clone()),
        }
    }
}

/// Live state of the assistant: the queue and the delta broadcast.
pub struct ChatHub {
    tx: broadcast::Sender<ChatUpdate>,
    queue: std::sync::Mutex<VecDeque<JobInfo>>,
    /// Held by the job talking to the model. Tokio's mutex is FIFO, so
    /// jobs run in the order they were queued.
    runner: tokio::sync::Mutex<()>,
    next_job: AtomicU64,
}

impl Default for ChatHub {
    fn default() -> Self {
        let (tx, _) = broadcast::channel(1024);
        ChatHub { tx, queue: Default::default(), runner: tokio::sync::Mutex::new(()), next_job: AtomicU64::new(1) }
    }
}

impl ChatHub {
    pub fn subscribe(&self) -> broadcast::Receiver<ChatUpdate> {
        self.tx.subscribe()
    }

    pub fn jobs(&self) -> Vec<JobInfo> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
    }

    fn send(&self, u: ChatUpdate) {
        let _ = self.tx.send(u);
    }

    fn announce(&self) {
        self.send(ChatUpdate::Queue { jobs: self.jobs() });
    }

    /// Add a job unless the queue is full. The slot is held by the returned
    /// guard and freed when it drops, however the request ends.
    pub fn enqueue(self: &Arc<Self>, conversation: &str, owner: &Author) -> Option<QueueSlot> {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() >= MAX_QUEUE {
            return None;
        }
        let job = self.next_job.fetch_add(1, Ordering::Relaxed);
        q.push_back(JobInfo { job, conversation: conversation.to_string(), owner: owner.to_string() });
        Some(QueueSlot { hub: self.clone(), job, position: q.len() - 1 })
    }

    fn finish(&self, job: u64) {
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).retain(|j| j.job != job);
        self.announce();
    }
}

/// A place in the assistant queue; dropping it frees the place.
pub struct QueueSlot {
    hub: Arc<ChatHub>,
    pub job: u64,
    pub position: usize,
}

impl Drop for QueueSlot {
    fn drop(&mut self) {
        self.hub.finish(self.job);
    }
}

fn assistant(state: &AppState) -> ApiResult<AssistantConfig> {
    state.cfg.assistant.clone().ok_or_else(|| ApiError::not_found("assistant is not configured"))
}

fn check_conversation(id: &str) -> ApiResult<()> {
    if valid_key(id) && id.len() <= 64 { Ok(()) } else { Err(ApiError::BadRequest("bad conversation id".into())) }
}

/// 404 unless the conversation is new or was started by `who`.
async fn check_owner(state: &AppState, id: &str, who: &Author) -> ApiResult<()> {
    let (store, cid) = (state.store.clone(), id.to_string());
    match blocking(move || store.chat_owner(&cid)).await? {
        Some(owner) if &owner != who => Err(ApiError::not_found("no such conversation")),
        _ => Ok(()),
    }
}

pub(crate) async fn conversations(State(state): State<AppState>, Identity(who): Identity) -> ApiResult<Json<Value>> {
    assistant(&state)?;
    let store = state.store.clone();
    let list = blocking(move || store.chat_conversations(&who)).await?;
    Ok(Json(json!(list)))
}

/// `GET /api/chat/sources`: the allowlisted files a question may be grounded in, or
/// `{"enabled": false}` when no assistant is configured.
pub(crate) async fn sources(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let Some(cfg) = state.cfg.assistant.clone() else { return Ok(Json(json!({"enabled": false}))) };
    let list = tokio::task::spawn_blocking(move || assistant_sources::list(&cfg.root, &cfg.sources))
        .await
        .map_err(|e| ApiError::internal("list assistant sources", e))??;
    Ok(Json(json!(list)))
}

/// `GET /api/chat/status`: the queue, or `{"enabled": false}` when no assistant is configured.
pub(crate) async fn status(State(state): State<AppState>, Identity(who): Identity) -> ApiResult<Json<Value>> {
    if state.cfg.assistant.is_none() {
        return Ok(Json(json!({"enabled": false})));
    }
    let queue = ChatUpdate::Queue { jobs: state.chat.jobs() }.for_viewer(&who.to_string());
    let jobs = match queue {
        Some(ChatUpdate::Queue { jobs }) => jobs,
        _ => vec![],
    };
    Ok(Json(json!({"queue": jobs, "max_queue": MAX_QUEUE})))
}

pub(crate) async fn messages(State(state): State<AppState>, Identity(who): Identity, Path(id): Path<String>) -> ApiResult<Json<Vec<ChatMessage>>> {
    assistant(&state)?;
    check_conversation(&id)?;
    check_owner(&state, &id, &who).await?;
    let store = state.store.clone();
    Ok(Json(blocking(move || store.chat_messages(&id)).await?))
}

pub(crate) async fn stream(State(state): State<AppState>, Identity(who): Identity) -> ApiResult<Sse<impl Stream<Item = Result<SseEvent, axum::Error>>>> {
    assistant(&state)?;
    let viewer = who.to_string();
    let rx = state.chat.subscribe();
    let first = ChatUpdate::Queue { jobs: state.chat.jobs() }.for_viewer(&viewer);
    let updates = stream::unfold((first, rx, viewer), |(first, mut rx, viewer)| async move {
        let update = match first {
            Some(u) => u,
            None => loop {
                match rx.recv().await {
                    Ok(u) => match u.for_viewer(&viewer) {
                        Some(u) => break u,
                        None => continue,
                    },
                    // A slow reader misses deltas; the stored answer arrives with `done`.
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => return None,
                }
            },
        };
        let name = match &update {
            ChatUpdate::Queue { .. } => "queue",
            ChatUpdate::Delta { .. } => "delta",
            ChatUpdate::Done { .. } => "done",
        };
        Some((SseEvent::default().event(name).json_data(&update), (None, rx, viewer)))
    });
    Ok(Sse::new(updates).keep_alive(KeepAlive::new().interval(crate::KEEP_ALIVE)))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SendBody {
    text: String,
    /// `manuscript/page` of the page being viewed.
    page_id: Option<String>,
    /// Attach that page's transcription, notes and findings.
    #[serde(default)]
    attach_page: bool,
    /// An allowlisted source file to attach.
    source: Option<String>,
    /// A Symbol composition to attach, as `manuscript/key`.
    #[serde(default)]
    composition: Option<String>,
    /// A Symbol equation to attach, as `manuscript/key`.
    #[serde(default)]
    equation: Option<String>,
}

/// Cut `s` to at most `max` bytes on a character boundary.
fn cut(s: &str, max: usize) -> &str {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Text describing one page: transcription layers, notes and findings.
pub(crate) async fn page_context(state: &AppState, m: &str, p: &str) -> ApiResult<String> {
    require_page(&state.store, m, p).await?;
    let (m2, p2) = (m.to_string(), p.to_string());
    let (store, m, p) = (state.store.clone(), m.to_string(), p.to_string());
    let (notes, text, findings) = blocking(move || {
        Ok((
            store.list_annotations(&m, &p)?,
            store.list_records(COLLECTION_TEXT, &m, Some(&p))?,
            store.list_records(COLLECTION_FINDING, &m, Some(&p))?,
        ))
    })
    .await?;
    let mut out = String::new();
    let counts = crate::routes_counts::page_counts_text(state, &m2, &p2).await?;
    if !counts.is_empty() {
        out.push('\n');
        out.push_str(&counts);
    }
    for layer in text {
        let label = layer.body["label"].as_str().unwrap_or(&layer.key);
        out.push_str(&format!("\nTranscription ({label}):\n"));
        for line in layer.body["lines"].as_array().into_iter().flatten() {
            out.push_str(&format!("{}: {}\n", line["n"].as_str().unwrap_or(""), line["text"].as_str().unwrap_or("")));
        }
    }
    if !notes.is_empty() {
        out.push_str("\nNotes on this page (with where they are pinned on the image):\n");
        for n in notes {
            let place = n.region.as_ref().map_or("whole page".to_string(), |r| describe_region(&r.shape));
            out.push_str(&format!("- {:?} by {} [{place}]: {}", n.kind, n.author, n.body));
            if let Some(f) = n.fields.as_ref().and_then(|f| f.as_object()).filter(|o| !o.is_empty()) {
                let parts: Vec<String> = f
                    .iter()
                    .map(|(k, v)| match v {
                        Value::String(s) if s.is_empty() => format!("{k}: -"),
                        Value::String(s) => format!("{k}: {s}"),
                        Value::Array(xs) => format!("{k}: {}", xs.iter().map(|x| x.as_str().unwrap_or("?").to_string()).collect::<Vec<_>>().join(", ")),
                        Value::Null => format!("{k}: -"),
                        other => format!("{k}: {other}"),
                    })
                    .collect();
                out.push_str(&format!(" (fields: {})", parts.join("; ")));
            }
            out.push('\n');
        }
    }
    if !findings.is_empty() {
        out.push_str("\nFindings on this page:\n");
        for f in findings {
            out.push_str(&format!(
                "- {} [{}]: {}\n",
                f.body["title"].as_str().unwrap_or(""),
                f.body["status"].as_str().unwrap_or(""),
                f.body["body"].as_str().unwrap_or("")
            ));
        }
    }
    Ok(out)
}

/// Where a shape sits on the page, in words: "upper left", "centre", ...
/// with its position in percent of width and height.
pub(crate) fn describe_region(shape: &ws_core::Shape) -> String {
    use ws_core::Shape;
    let (x, y, area) = match shape {
        Shape::Point { x, y } => (*x, *y, None),
        Shape::Rect { x, y, w, h } => (x + w / 2.0, y + h / 2.0, Some((*w, *h))),
        Shape::Polygon { pts } => {
            let n = pts.len().max(1) as f64;
            (pts.iter().map(|p| p[0]).sum::<f64>() / n, pts.iter().map(|p| p[1]).sum::<f64>() / n, None)
        }
    };
    let v = if y < 1.0 / 3.0 { "upper" } else if y < 2.0 / 3.0 { "middle" } else { "lower" };
    let h = if x < 1.0 / 3.0 { "left" } else if x < 2.0 / 3.0 { "centre" } else { "right" };
    let word = if v == "middle" && h == "centre" { "centre".to_string() } else { format!("{v} {h}") };
    let at = format!("{word}, {:.0}% across, {:.0}% down", x * 100.0, y * 100.0);
    match area {
        Some((w, hh)) => format!("{at}, box {:.0}%x{:.0}%", w * 100.0, hh * 100.0),
        None => at,
    }
}

/// The messages sent to the client: earlier turns (newest kept within the
/// limits) and the new question with its context.
pub(crate) fn build_messages(history: &[ChatMessage], question: &str, context: &str) -> Vec<Value> {
    let mut turns: Vec<Value> = Vec::new();
    let mut used = 0;
    for m in history.iter().rev().filter(|m| m.role == "user" || m.role == "assistant").take(HISTORY_TURNS) {
        used += m.content.len();
        if used > HISTORY_LIMIT {
            break;
        }
        turns.push(json!({"role": m.role, "content": m.content}));
    }
    turns.reverse();
    // The model expects turns to alternate starting with the user.
    while turns.first().is_some_and(|t| t["role"] != "user") {
        turns.remove(0);
    }
    let mut merged: Vec<Value> = Vec::new();
    for t in turns {
        match merged.last_mut() {
            Some(last) if last["role"] == t["role"] => {
                let joined = format!("{}\n\n{}", last["content"].as_str().unwrap_or(""), t["content"].as_str().unwrap_or(""));
                last["content"] = json!(joined);
            }
            _ => merged.push(t),
        }
    }
    let content = if context.trim().is_empty() {
        question.to_string()
    } else {
        format!("{context}\n\nQuestion: {question}")
    };
    if merged.last().is_some_and(|l| l["role"] == "user") {
        merged.pop();
    }
    merged.push(json!({"role": "user", "content": content}));
    merged
}

pub(crate) async fn send(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path(id): Path<String>,
    body: Result<Json<SendBody>, JsonRejection>,
) -> ApiResult<Response> {
    let cfg = assistant(&state)?;
    check_conversation(&id)?;
    let Json(body) = body?;
    check_owner(&state, &id, &author).await?;
    let text = body.text.trim().to_string();
    if text.is_empty() || text.len() > 16 * 1024 || text.contains('\0') {
        return Err(ApiError::BadRequest("message must be 1-16384 bytes without NUL".into()));
    }
    // Build the context first, so a bad page or source is a 400/404 and nothing is stored.
    let mut context = String::new();
    if let Some(source) = body.source.as_deref().filter(|s| !s.is_empty()) {
        let (root, patterns, name) = (cfg.root.clone(), cfg.sources.clone(), source.to_string());
        let bytes = tokio::task::spawn_blocking(move || -> ApiResult<Vec<u8>> {
            let path = assistant_sources::validate(&root, &patterns, &name)?;
            std::fs::read(path).map_err(|e| ApiError::internal("read assistant source", e))
        })
        .await
        .map_err(|e| ApiError::internal("source task", e))??;
        let text = String::from_utf8_lossy(&bytes);
        context.push_str(&format!("Source: {source}\n{}", cut(&text, SOURCE_LIMIT)));
        if text.len() > SOURCE_LIMIT {
            context.push_str("\n\n[Source truncated at 60 KB.]");
        }
    }
    if let Some(c) = body.composition.as_deref().filter(|s| !s.is_empty()) {
        let (m, k) = c.split_once('/').ok_or_else(|| ApiError::BadRequest("composition must be manuscript/key".into()))?;
        let text = crate::routes_symbols::composition_text(&state, m, k).await?;
        context.push_str(&format!("\n\n{text}"));
    }
    if let Some(c) = body.equation.as_deref().filter(|s| !s.is_empty()) {
        let (m, k) = c.split_once('/').ok_or_else(|| ApiError::BadRequest("equation must be manuscript/key".into()))?;
        let text = crate::routes_symbols::equation_text(&state, m, k).await?;
        context.push_str(&format!("\n\n{text}"));
    }
    let page_id = body.page_id.clone().filter(|s| !s.is_empty());
    if body.attach_page {
        let pid = page_id.as_deref().ok_or_else(|| ApiError::BadRequest("attach_page needs page_id".into()))?;
        let (m, p) = pid.split_once('/').ok_or_else(|| ApiError::BadRequest("page_id must be manuscript/page".into()))?;
        let page = page_context(&state, m, p).await?;
        if !page.trim().is_empty() {
            context.push_str(&format!("\n\nPage: {pid}\n{}", cut(&page, PAGE_LIMIT)));
        }
    }

    let Some(slot) = state.chat.enqueue(&id, &author) else {
        return Ok((StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error": "queue_full", "message": "The assistant queue is full. Try again in a bit."})))
            .into_response());
    };
    let meta = json!({"page_id": page_id, "source": body.source, "composition": body.composition, "equation": body.equation, "attached": !context.trim().is_empty()});
    let store = state.store.clone();
    let (cid, who, t) = (id.clone(), author.clone(), text.clone());
    let stored = blocking(move || {
        let history = store.chat_messages(&cid)?;
        let (msg, ev) = store.add_chat_message(&cid, &who, "user", &t, meta)?;
        Ok((history, msg, ev))
    })
    .await;
    // On error (or if this request is dropped) `slot` frees the queue place.
    let (history, msg, ev) = stored?;
    let _ = state.bus.send(ev);
    state.chat.announce();

    let messages = build_messages(&history, &text, &context);
    let grounded = !context.trim().is_empty();
    let st = state.clone();
    let (job, position) = (slot.job, slot.position);
    let owner = author.to_string();
    tokio::spawn(async move { run_job(st, cfg, id, slot, owner, messages, grounded, page_id).await });
    Ok((StatusCode::ACCEPTED, Json(json!({"job": job, "position": position, "message": msg}))).into_response())
}

/// How one client run ended.
#[derive(Debug, PartialEq)]
pub(crate) enum Outcome {
    Answer { text: String, looped: bool },
    Refused,
    Failed,
}

#[allow(clippy::too_many_arguments)]
async fn run_job(state: AppState, cfg: AssistantConfig, conversation: String, slot: QueueSlot, owner: String, messages: Vec<Value>, grounded: bool, page_id: Option<String>) {
    let job = slot.job;
    let hub = state.chat.clone();
    let _turn = hub.runner.lock().await;
    hub.announce();
    let tmp = state.cfg.data_dir.join("tmp");
    let (c2, h2, o2) = (conversation.clone(), hub.clone(), owner.clone());
    let outcome = run_client(&cfg, &tmp, &messages, grounded, move |text| {
        h2.send(ChatUpdate::Delta { conversation: c2.clone(), job, text: text.to_string(), owner: o2.clone() });
    })
    .await;
    // The model is free again: release the queue place before storing the answer, so anyone who
    // sees the answer also sees the queue without this job.
    drop(_turn);
    drop(slot);
    let cfg_author = cfg.author_name();
    let (role, author, content, meta, label) = match outcome {
        Outcome::Answer { text, looped } => {
            let text = if text.trim().is_empty() { "(no answer)".to_string() } else { text };
            ("assistant", Author::Model(cfg_author.clone()), text, json!({"looped": looped, "page_id": page_id, "grounded": grounded}), if looped { "looped" } else { "answer" })
        }
        Outcome::Refused => ("notice", Author::Model(cfg_author.clone()), BUSY.to_string(), json!({"refused": true}), "refused"),
        Outcome::Failed => ("notice", Author::Model(cfg_author.clone()), FAILED.to_string(), json!({"failed": true}), "failed"),
    };
    let store = state.store.clone();
    let c = conversation.clone();
    let saved = blocking(move || store.add_chat_message(&c, &author, role, &content, meta)).await;
    let message_id = match saved {
        Ok((msg, ev)) => {
            let _ = state.bus.send(ev);
            msg.id
        }
        Err(_) => 0,
    };
    hub.send(ChatUpdate::Done { conversation, job, message_id, outcome: label.to_string(), owner });
}

/// Run `command args...` (with `{messages}` the conversation file) and read its JSON lines.
pub(crate) async fn run_client(cfg: &AssistantConfig, tmp_dir: &FsPath, messages: &[Value], grounded: bool, mut on_delta: impl FnMut(&str)) -> Outcome {
    let file = (|| -> std::io::Result<NamedTempFile> {
        std::fs::create_dir_all(tmp_dir)?;
        let mut f = NamedTempFile::new_in(tmp_dir)?;
        std::io::Write::write_all(&mut f, serde_json::to_string(messages)?.as_bytes())?;
        Ok(f)
    })();
    let file = match file {
        Ok(f) => f,
        Err(e) => {
            tracing::error!("chat messages file: {e}");
            return Outcome::Failed;
        }
    };
    let Some((program, leading)) = cfg.command.split_first() else { return Outcome::Failed };
    let mut command = Command::new(program);
    command.args(leading).args(cfg.client_args(file.path(), grounded));
    command
        .current_dir(cfg.workdir.as_deref().unwrap_or(&cfg.root))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = match command.spawn() {
        Ok(c) => c,
        Err(e) => {
            tracing::error!("run assistant client: {e}");
            return Outcome::Failed;
        }
    };
    let stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let read = async {
        let mut lines = BufReader::new(stdout).lines();
        let (mut text, mut looped, mut refused, mut done) = (String::new(), false, false, false);
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            if let Some(d) = v["delta"].as_str() {
                text.push_str(d);
                on_delta(d);
            } else if v.get("refused").is_some() {
                refused = true;
            } else if v["done"] == json!(true) {
                done = true;
                looped = v["looped"] == json!(true);
            }
        }
        let mut err = String::new();
        let _ = tokio::io::AsyncReadExt::read_to_string(&mut stderr, &mut err).await;
        let status = child.wait().await;
        (text, looped, refused, done, err, status)
    };
    match tokio::time::timeout(CHAT_TIMEOUT, read).await {
        Err(_) => {
            tracing::error!("assistant client timed out after {CHAT_TIMEOUT:?}");
            Outcome::Failed
        }
        Ok((text, looped, refused, done, err, status)) => {
            let ok = status.as_ref().is_ok_and(|s| s.success());
            if refused || (!ok && err.lines().any(|l| l.starts_with("refused:"))) {
                Outcome::Refused
            } else if ok && done {
                Outcome::Answer { text, looped }
            } else {
                tracing::error!(stderr = %err, "assistant client failed");
                Outcome::Failed
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn msg(role: &str, content: &str) -> ChatMessage {
        ChatMessage { id: 0, conversation: "c".into(), author: Author::User("j".into()), role: role.into(), content: content.into(), meta: json!({}), ts_ms: 0 }
    }

    #[test]
    fn regions_are_described_in_words() {
        use ws_core::Shape;
        assert_eq!(describe_region(&Shape::Point { x: 0.1, y: 0.1 }), "upper left, 10% across, 10% down");
        assert_eq!(describe_region(&Shape::Point { x: 0.5, y: 0.5 }), "centre, 50% across, 50% down");
        assert!(describe_region(&Shape::Rect { x: 0.7, y: 0.7, w: 0.2, h: 0.2 }).starts_with("lower right"));
    }

    #[test]
    fn messages_alternate_and_carry_context_on_the_last_turn() {
        let h = [msg("assistant", "stray"), msg("user", "q1"), msg("notice", "GPU busy"), msg("user", "q1 again"), msg("assistant", "a1")];
        let m = build_messages(&h, "q2", "PAGE TEXT");
        let roles: Vec<_> = m.iter().map(|t| t["role"].as_str().unwrap().to_string()).collect();
        assert_eq!(roles, ["user", "assistant", "user"]);
        assert_eq!(m[0]["content"], "q1\n\nq1 again");
        assert_eq!(m[2]["content"], "PAGE TEXT\n\nQuestion: q2");
        assert_eq!(build_messages(&[], "hi", " ")[0]["content"], "hi");
        // A trailing unanswered user turn is replaced by the new one.
        let m = build_messages(&[msg("user", "lost")], "new", "");
        assert_eq!(m.len(), 1);
        assert_eq!(m[0]["content"], "new");
    }

    fn fake(dir: &FsPath, body: &str) -> AssistantConfig {
        // A new file each time: rewriting a script another thread may be starting fails with
        // "text file busy" now and then.
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let script = dir.join(format!("fake-client-{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::write(&script, format!("#!/bin/sh\n{body}\n")).unwrap();
        let mut p = std::fs::metadata(&script).unwrap().permissions();
        p.set_mode(0o755);
        std::fs::set_permissions(&script, p).unwrap();
        AssistantConfig {
            command: vec![script.to_string_lossy().into_owned()],
            args: Some(vec!["chat".into(), "--messages".into(), "{messages}".into(), "{grounded}".into(), "--max-tokens".into(), "1500".into()]),
            grounded_args: Some(vec!["--grounded".into()]),
            root: dir.to_path_buf(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn client_lines_become_deltas_and_an_answer() {
        let dir = tempfile::tempdir().unwrap();
        // Checks the argv it was given, then streams.
        let cfg = fake(dir.path(), r#"case "$*" in *"chat --messages "*"--grounded --max-tokens 1500") ;; *) echo "bad args: $*" >&2; exit 9;; esac
echo '{"delta": "Hel"}'; echo 'noise'; echo '{"delta": "lo"}'; echo '{"done": true, "looped": false}'"#);
        let mut seen = Vec::new();
        let out = run_client(&cfg, &dir.path().join("tmp"), &[json!({"role": "user", "content": "x"})], true, |d| seen.push(d.to_string())).await;
        assert_eq!(out, Outcome::Answer { text: "Hello".into(), looped: false });
        assert_eq!(seen, ["Hel", "lo"]);
    }

    #[test]
    fn client_args_follow_the_config() {
        let file = FsPath::new("work/m.json");
        let os = |v: Vec<std::ffi::OsString>| v.into_iter().map(|a| a.into_string().unwrap()).collect::<Vec<_>>();
        let mut cfg = AssistantConfig { command: vec!["client".into()], args: Some(vec!["--in={messages}".into(), "{grounded}".into(), "-v".into()]), grounded_args: Some(vec!["--ctx".into()]), ..Default::default() };
        assert_eq!(os(cfg.client_args(file, true)), ["--in=work/m.json", "--ctx", "-v"]);
        assert_eq!(os(cfg.client_args(file, false)), ["--in=work/m.json", "-v"]);
        cfg.args = Some(vec!["{messages}".into()]);
        assert_eq!(os(cfg.client_args(file, true)), ["work/m.json", "--ctx"], "without {{grounded}} the extra arguments go last");
        cfg.args = Some(vec!["chat".into()]);
        assert!(cfg.validate().is_err(), "args without {{messages}} are refused");
    }

    #[tokio::test]
    async fn refusal_loop_and_failure_are_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().join("tmp");
        let m = [json!({"role": "user", "content": "x"})];
        let refused = fake(dir.path(), r#"echo '{"refused": "GPU busy"}'; echo 'refused: GPU busy' >&2; exit 1"#);
        assert_eq!(run_client(&refused, &tmp, &m, false, |_| {}).await, Outcome::Refused);
        let looped = fake(dir.path(), r#"echo '{"delta": "a a a"}'; echo '{"done": true, "looped": true}'"#);
        assert_eq!(run_client(&looped, &tmp, &m, false, |_| {}).await, Outcome::Answer { text: "a a a".into(), looped: true });
        let crashed = fake(dir.path(), r#"echo '{"delta": "half"}'; exit 3"#);
        assert_eq!(run_client(&crashed, &tmp, &m, false, |_| {}).await, Outcome::Failed);
    }

    #[test]
    fn queue_is_bounded_ordered_and_slots_free_on_drop() {
        let hub = Arc::new(ChatHub::default());
        let who = Author::User("j".into());
        let mut slots = Vec::new();
        for i in 0..MAX_QUEUE {
            let slot = hub.enqueue("c", &who).unwrap();
            assert_eq!(slot.position, i);
            slots.push(slot);
        }
        assert!(hub.enqueue("c", &who).is_none());
        drop(slots.remove(0));
        assert_eq!(hub.jobs().len(), MAX_QUEUE - 1);
        assert!(hub.enqueue("c", &who).is_some(), "a temporary slot frees itself at once");
        drop(slots);
        assert!(hub.jobs().is_empty());
    }

    #[tokio::test]
    async fn a_cancelled_request_frees_its_slot() {
        let hub = Arc::new(ChatHub::default());
        let h = hub.clone();
        let task = tokio::spawn(async move {
            let _slot = h.enqueue("c", &Author::User("j".into())).unwrap();
            std::future::pending::<()>().await;
        });
        while hub.jobs().is_empty() {
            tokio::task::yield_now().await;
        }
        task.abort();
        let _ = task.await;
        assert!(hub.jobs().is_empty());
    }

    #[test]
    fn viewers_see_only_their_own_conversations() {
        let jobs = vec![
            JobInfo { job: 1, conversation: "mine".into(), owner: "reader".into() },
            JobInfo { job: 2, conversation: "theirs".into(), owner: "ana".into() },
        ];
        let Some(ChatUpdate::Queue { jobs: seen }) = (ChatUpdate::Queue { jobs }).for_viewer("reader") else { panic!() };
        assert_eq!((seen[0].conversation.as_str(), seen[1].conversation.as_str()), ("mine", ""));
        let delta = |owner: &str| ChatUpdate::Delta { conversation: "x".into(), job: 1, text: "t".into(), owner: owner.into() };
        assert!(delta("ana").for_viewer("reader").is_none());
        assert!(delta("reader").for_viewer("reader").is_some());
        // The owner never goes over the wire.
        assert!(!serde_json::to_string(&delta("reader")).unwrap().contains("owner"));
    }
}
