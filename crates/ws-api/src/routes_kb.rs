//! Knowledge base: cited search, "What's known" drawers and "Check my idea".
//!
//! The workshop holds no knowledge itself. It runs the configured program
//! (`[kb] command`) without a shell, one short-lived process per request, at
//! most [`MAX_PARALLEL`] at once, with a timeout, and relays the JSON it prints.
//! Every input is validated before it reaches the argument list, and free text
//! is passed after `--` so it can never be read as an option.
use crate::config::KbConfig;
use crate::error::{ApiError, ApiResult};
use crate::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::Value;
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// Knowledge-base processes running at once; more wait for a slot.
pub const MAX_PARALLEL: usize = 2;
/// Longest query or idea text accepted.
pub const MAX_TEXT: usize = 1000;
/// Most results a search returns.
pub const MAX_K: u32 = 30;
const MAX_OUTPUT: usize = 4 * 1024 * 1024;

fn kb_cfg(state: &AppState) -> ApiResult<&KbConfig> {
    state.cfg.kb.as_ref().ok_or_else(|| ApiError::not_found("no knowledge base configured"))
}

fn clean_text(s: &str, what: &str) -> ApiResult<String> {
    let t = s.trim();
    if t.is_empty() {
        return Err(ApiError::BadRequest(format!("{what} is empty")));
    }
    if t.chars().count() > MAX_TEXT {
        return Err(ApiError::BadRequest(format!("{what} is longer than {MAX_TEXT} characters")));
    }
    if t.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(ApiError::BadRequest(format!("{what} contains control characters")));
    }
    Ok(t.to_string())
}

/// A short identifier (page id, round label, type name): letters, digits, `_`, `-`, `.`,
/// starting with a letter or digit (so it can never look like an option).
fn clean_id(s: &str, what: &str) -> ApiResult<String> {
    let ok = (1..=64).contains(&s.len())
        && s.starts_with(|c: char| c.is_ascii_alphanumeric())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
    if ok {
        Ok(s.to_string())
    } else {
        Err(ApiError::BadRequest(format!("{what}: {s:?} is not a valid identifier")))
    }
}

async fn run(state: &AppState, args: Vec<String>, timeout: Duration) -> ApiResult<Value> {
    let cfg = kb_cfg(state)?;
    let _slot = state.kb_slots.acquire().await.map_err(|e| ApiError::internal("kb slot", e))?;
    let (program, leading) = cfg.command.split_first().ok_or(ApiError::Internal)?;
    let mut cmd = Command::new(program);
    cmd.args(leading)
        .args(&args)
        .current_dir(&cfg.workdir)
        // A shared machine: keep the embedding runtime to two threads.
        .env("OMP_NUM_THREADS", "2")
        .env("TOKENIZERS_PARALLELISM", "false")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let child = cmd.spawn().map_err(|e| ApiError::internal("run kb", e))?;
    let out = match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(Ok(o)) => o,
        Ok(Err(e)) => return Err(ApiError::internal("kb process", e)),
        Err(_) => return Err(ApiError::BadRequest(format!("the knowledge base took longer than {}s", timeout.as_secs()))),
    };
    if out.stdout.len() > MAX_OUTPUT {
        return Err(ApiError::internal("kb output", "too large"));
    }
    match serde_json::from_slice::<Value>(&out.stdout) {
        Ok(v) => {
            if let Some(e) = v.get("error").and_then(Value::as_str) {
                return Err(ApiError::NotFound(format!("knowledge base: {e}")));
            }
            Ok(v)
        }
        Err(e) => {
            let err = String::from_utf8_lossy(&out.stderr);
            Err(ApiError::internal("kb json", format!("{e}; exit {:?}; stderr: {}", out.status.code(), err.chars().take(800).collect::<String>())))
        }
    }
}

fn short(state: &AppState) -> ApiResult<Duration> {
    Ok(Duration::from_secs(kb_cfg(state)?.timeout_secs))
}

/// `GET /api/kb/status`: index size, build time, whether generation is available; or
/// `{"enabled": false}` when no knowledge base is configured (the other `/api/kb/*` routes 404).
pub async fn status(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    if state.cfg.kb.is_none() {
        return Ok(Json(serde_json::json!({"enabled": false})));
    }
    let t = short(&state)?;
    Ok(Json(run(&state, vec!["status".into(), "--json".into()], t).await?))
}

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    pub q: String,
    pub k: Option<u32>,
    /// Comma-separated chunk types.
    #[serde(rename = "type")]
    pub types: Option<String>,
    pub page: Option<String>,
    pub round: Option<String>,
}

/// `GET /api/kb/search?q=...`: ranked, cited snippets (hybrid keyword + meaning search).
pub async fn search(State(state): State<AppState>, Query(q): Query<SearchQuery>) -> ApiResult<Json<Value>> {
    let t = short(&state)?;
    let mut args = vec!["search".to_string(), "--json".into(), "-k".into(), q.k.unwrap_or(10).clamp(1, MAX_K).to_string()];
    if let Some(types) = q.types.as_deref().filter(|s| !s.is_empty()) {
        let list: Vec<String> = types.split(',').map(|x| clean_id(x.trim(), "type")).collect::<ApiResult<_>>()?;
        args.push(format!("--type={}", list.join(",")));
    }
    if let Some(p) = q.page.as_deref().filter(|s| !s.is_empty()) {
        args.push(format!("--page={}", clean_id(p, "page")?));
    }
    if let Some(r) = q.round.as_deref().filter(|s| !s.is_empty()) {
        args.push(format!("--round={}", clean_id(r, "round")?));
    }
    args.push("--".into());
    args.push(clean_text(&q.q, "query")?);
    Ok(Json(run(&state, args, t).await?))
}

#[derive(Debug, Deserialize)]
pub struct GetQuery {
    /// A chunk id from a search result, or a record key (e.g. a registry id).
    pub id: String,
}

/// `GET /api/kb/get?id=123`: the full cited chunk (or every chunk of a key).
pub async fn get(State(state): State<AppState>, Query(q): Query<GetQuery>) -> ApiResult<Json<Value>> {
    let t = short(&state)?;
    let id = clean_id(&q.id, "id")?;
    Ok(Json(run(&state, vec!["get".into(), "--json".into(), "--".into(), id], t).await?))
}

#[derive(Debug, Deserialize)]
pub struct KnownQuery {
    /// page | symbol | finding | test
    pub kind: String,
    pub value: String,
}

/// `GET /api/kb/known?kind=page&value=f1r`: what the record holds about one thing, grouped into
/// measured / proposals / owner ideas, each item cited and status-badged.
pub async fn known(State(state): State<AppState>, Query(q): Query<KnownQuery>) -> ApiResult<Json<Value>> {
    let t = short(&state)?;
    let value = match q.kind.as_str() {
        "page" | "test" => clean_id(&q.value, &q.kind)?,
        "symbol" | "finding" => clean_text(&q.value, &q.kind)?,
        other => return Err(ApiError::BadRequest(format!("kind {other:?}: use page, symbol, finding or test"))),
    };
    let args = vec!["known".into(), "--json".into(), format!("--{}={}", q.kind, value)];
    Ok(Json(run(&state, args, t).await?))
}

#[derive(Debug, Deserialize)]
pub struct IdeaBody {
    pub text: String,
    /// Allow a model-written summary when the knowledge-base program offers one (default true).
    pub summarise: Option<bool>,
}

/// `POST /api/kb/idea`: has it been tested, constraints it must fit, prior research, what a fair
/// test needs. Every claim is a cited snippet; a model summary, when present, is labelled.
pub async fn idea(State(state): State<AppState>, body: Result<Json<IdeaBody>, JsonRejection>) -> ApiResult<Json<Value>> {
    let Json(body) = body?;
    let t = Duration::from_secs(kb_cfg(&state)?.idea_timeout_secs);
    let mut args = vec!["idea".to_string(), "--json".into()];
    if body.summarise == Some(false) {
        args.push("--no-llm".into());
    }
    args.push("--".into());
    args.push(clean_text(&body.text, "idea")?);
    Ok(Json(run(&state, args, t).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_text_are_checked() {
        assert!(clean_id("f1r", "page").is_ok());
        assert!(clean_id("f67r2", "page").is_ok());
        assert!(clean_id("--root=/", "page").is_err());
        assert!(clean_id("a b", "page").is_err());
        assert!(clean_text("  ", "q").is_err());
        assert!(clean_text("is daiin a period", "q").is_ok());
        assert!(clean_text(&"x".repeat(MAX_TEXT + 1), "q").is_err());
        assert!(clean_text("bad\u{0}", "q").is_err());
    }
}
