//! Explore mode data: hands-on tasks, plain-language concept cards, the
//! reader's idea notebook, and "uses" records that say which research work
//! used a reader's annotations.
//!
//! All four are versioned records (one collection each). The server checks
//! only the shape every consumer relies on (a title, a kind, bounded sizes);
//! the content itself (pages, regions, prompts) is manuscript data written
//! by whoever runs the manuscript, so nothing here knows about any one book.
use crate::auth::Identity;
use crate::error::{blocking, ApiError, ApiResult};
use crate::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};
use ws_core::{valid_key, Author};
use ws_store::RecordWrite;

/// Largest JSON body of one explore record.
pub const MAX_RECORD_BYTES: usize = 64 * 1024;

/// URL segment -> record collection.
fn collection(kind: &str) -> ApiResult<&'static str> {
    Ok(match kind {
        "tasks" => "explore_task",
        "concepts" => "explore_concept",
        "ideas" => "explore_idea",
        "uses" => "explore_use",
        _ => return Err(ApiError::not_found("no such explore collection (tasks, concepts, ideas, uses)")),
    })
}

const TASK_KINDS: [&str; 7] = ["spot", "count", "compare", "build", "trace", "check", "pick"];

/// Most items one `check` task record carries (a bigger queue is split over several records).
const MAX_CHECK_ITEMS: usize = 200;

fn text(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

fn unit(v: &Value) -> bool {
    v.as_f64().is_some_and(|x| x.is_finite() && (0.0..=1.0).contains(&x))
}

/// `{page, x, y, w, h}` with fractions 0..1 and a non-empty box.
fn region_ok(r: &Value) -> bool {
    r.get("page").and_then(Value::as_str).is_some_and(|p| !p.is_empty())
        && ["x", "y", "w", "h"].iter().all(|k| r.get(*k).is_some_and(unit))
        && r["w"].as_f64() > Some(0.0)
        && r["h"].as_f64() > Some(0.0)
}

/// Every `source` anywhere in the record is null or an http(s) URL: the web app turns sources
/// into links, and a `javascript:` or `data:` link would run in the reader's session.
fn sources_ok(v: &Value) -> Result<(), String> {
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                if k == "source" && !(x.is_null() || x.as_str().is_some_and(is_http_url)) {
                    return Err("every `source` must be null or an http(s) URL".into());
                }
                sources_ok(x)?;
            }
            Ok(())
        }
        Value::Array(a) => a.iter().try_for_each(sources_ok),
        _ => Ok(()),
    }
}

fn is_http_url(s: &str) -> bool {
    let l = s.trim_start().to_ascii_lowercase();
    (l.starts_with("https://") || l.starts_with("http://")) && !s.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// A transcription highlight is one character class of ASCII letters, e.g. `[ktpf]`: never a
/// general regular expression (records are shared, and a crafted pattern could hang a browser).
pub(crate) fn highlight_ok(h: &str) -> bool {
    h.len() >= 3 && h.len() <= 64 && h.starts_with('[') && h.ends_with(']') && h[1..h.len() - 1].bytes().all(|b| b.is_ascii_alphabetic())
}

/// `{label, text}` with short strings.
fn reading_ok(r: &Value) -> bool {
    let s = |k: &str, max: usize| r.get(k).and_then(Value::as_str).is_some_and(|x| x.len() <= max && !x.contains('\0'));
    s("label", 60) && s("text", 400)
}

/// A `check` task: a queue of items, each a crop of the page and the competing readings of it.
/// `check: {question?, options?: [label], items: [{id, region, readings: [{label, text}], context?: [{label, text}], note?}]}`.
fn check_ok(c: Option<&Value>) -> Result<(), String> {
    let c = c.filter(|c| c.is_object()).ok_or("missing")?;
    if let Some(o) = c.get("options").filter(|o| !o.is_null()) {
        let ok = o.as_array().is_some_and(|a| (2..=8).contains(&a.len()) && a.iter().all(|x| x.as_str().is_some_and(|s| !s.trim().is_empty() && s.len() <= 60)));
        if !ok {
            return Err("options is 2-8 short labels".into());
        }
    }
    if c.get("question").is_some_and(|q| !q.is_null() && q.as_str().is_none_or(|s| s.len() > 300)) {
        return Err("question is up to 300 bytes".into());
    }
    let items = c.get("items").and_then(Value::as_array).ok_or("items is a list")?;
    if items.is_empty() || items.len() > MAX_CHECK_ITEMS {
        return Err(format!("1-{MAX_CHECK_ITEMS} items"));
    }
    let mut ids = std::collections::HashSet::new();
    for it in items {
        let id = it.get("id").and_then(Value::as_str).filter(|i| valid_key(i)).ok_or("every item has an id (1-128 of A-Z a-z 0-9 . _ : -)")?;
        if !ids.insert(id) {
            return Err(format!("duplicate item id {id}"));
        }
        if !it.get("region").is_some_and(region_ok) {
            return Err(format!("item {id}: region is {{page, x, y, w, h}} with fractions 0..1"));
        }
        for k in ["readings", "context"] {
            match it.get(k).filter(|v| !v.is_null()) {
                None if k == "context" => {}
                Some(v) if v.as_array().is_some_and(|a| a.len() <= 8 && a.iter().all(reading_ok)) && (k == "context" || v.as_array().is_some_and(|a| !a.is_empty())) => {}
                _ => return Err(format!("item {id}: {k} is a list of up to 8 {{label, text}}")),
            }
        }
        if it.get("line").is_some_and(|l| !l.is_null() && l.as_str().is_none_or(|s| s.len() > 128)) || it.get("j").is_some_and(|j| !j.is_null() && j.as_i64().is_none()) {
            return Err(format!("item {id}: line is a short string and j an integer"));
        }
        if it.get("note").is_some_and(|n| !n.is_null() && n.as_str().is_none_or(|s| s.len() > 300)) {
            return Err(format!("item {id}: note is up to 300 bytes"));
        }
    }
    Ok(())
}

/// A `pick` task ("Which symbol is this?"): a queue of glyph crops, each answered by tapping a type.
/// `pick: {question?, items: [{id, region, line?, guess?, alts?: [type key], readings?: [{label, text}], note?}]}`.
fn pick_ok(c: Option<&Value>) -> Result<(), String> {
    let c = c.filter(|c| c.is_object()).ok_or("missing")?;
    if c.get("question").is_some_and(|q| !q.is_null() && q.as_str().is_none_or(|s| s.len() > 300)) {
        return Err("question is up to 300 bytes".into());
    }
    let items = c.get("items").and_then(Value::as_array).ok_or("items is a list")?;
    if items.is_empty() || items.len() > MAX_CHECK_ITEMS {
        return Err(format!("1-{MAX_CHECK_ITEMS} items"));
    }
    let type_key = |v: &Value| v.as_str().is_some_and(|s| s.len() <= 64 && valid_key(s));
    let mut ids = std::collections::HashSet::new();
    for it in items {
        let id = it.get("id").and_then(Value::as_str).filter(|i| valid_key(i)).ok_or("every item has an id (1-128 of A-Z a-z 0-9 . _ : -)")?;
        if !ids.insert(id) {
            return Err(format!("duplicate item id {id}"));
        }
        if !it.get("region").is_some_and(region_ok) {
            return Err(format!("item {id}: region is {{page, x, y, w, h}} with fractions 0..1"));
        }
        if it.get("guess").is_some_and(|g| !g.is_null() && !type_key(g)) {
            return Err(format!("item {id}: guess is a type key"));
        }
        if it.get("alts").is_some_and(|a| !a.is_null() && !a.as_array().is_some_and(|a| a.len() <= 12 && a.iter().all(type_key))) {
            return Err(format!("item {id}: alts is a list of up to 12 type keys"));
        }
        if it.get("readings").is_some_and(|r| !r.is_null() && !r.as_array().is_some_and(|a| a.len() <= 8 && a.iter().all(reading_ok))) {
            return Err(format!("item {id}: readings is a list of up to 8 {{label, text}}"));
        }
        if it.get("line").is_some_and(|l| !l.is_null() && l.as_str().is_none_or(|s| s.len() > 128)) {
            return Err(format!("item {id}: line is a short string"));
        }
        if it.get("note").is_some_and(|n| !n.is_null() && n.as_str().is_none_or(|s| s.len() > 300)) {
            return Err(format!("item {id}: note is up to 300 bytes"));
        }
    }
    Ok(())
}

/// The shape checks per collection. Returns a message for a 400.
fn validate(coll: &str, b: &Value) -> Result<(), String> {
    if !b.is_object() {
        return Err("body must be a JSON object".into());
    }
    sources_ok(b)?;
    if serde_json::to_vec(b).map_or(true, |v| v.len() > MAX_RECORD_BYTES) {
        return Err(format!("record is larger than {MAX_RECORD_BYTES} bytes"));
    }
    let title_ok = |max: usize| text(b, "title").is_some_and(|t| t.len() <= max);
    match coll {
        "explore_task" => {
            if !title_ok(160) {
                return Err("a task needs a title (1-160 bytes)".into());
            }
            let kind = b.get("kind").and_then(Value::as_str).unwrap_or("");
            if !TASK_KINDS.contains(&kind) {
                return Err(format!("kind is one of {TASK_KINDS:?}"));
            }
            if text(b, "why").is_none_or(|w| w.len() > 400) {
                return Err("a task needs `why`: one plain sentence, up to 400 bytes".into());
            }
            if !b.get("region").is_some_and(region_ok) {
                return Err("region is {page, x, y, w, h} with fractions 0..1".into());
            }
            if let Some(h) = b.pointer("/reveal/text/highlight").filter(|h| !h.is_null()) {
                if !h.as_str().is_some_and(highlight_ok) {
                    return Err("reveal.text.highlight is one character class of letters, like [ktpf]".into());
                }
            }
            if kind == "trace" {
                let ok = b.pointer("/trace/set").and_then(Value::as_str).is_some_and(crate::routes_trace::id_ok)
                    && b.pointer("/trace/id").and_then(Value::as_str).is_some_and(crate::routes_trace::id_ok)
                    && b.pointer("/trace/box").is_some_and(|x| x.as_array().is_some_and(|a| a.len() == 4 && a.iter().all(|n| n.as_f64().is_some())));
                let owned_fine = b.pointer("/trace/owned").is_none_or(|o| o.is_null() || crate::routes_trace::owned_ok(o).is_ok());
                if !ok || !owned_fine {
                    return Err("a trace task needs trace: {set, id, box: [x0, y0, x1, y1]}".into());
                }
            }
            if kind == "check" {
                check_ok(b.get("check")).map_err(|e| format!("a check task needs check: {{items: [...]}}: {e}"))?;
            }
            if kind == "pick" {
                pick_ok(b.get("pick")).map_err(|e| format!("a pick task needs pick: {{items: [...]}}: {e}"))?;
            }
            if kind == "compare" && !b.pointer("/compare/other").is_some_and(region_ok) {
                return Err("a compare task needs compare.other: {page, x, y, w, h}".into());
            }
        }
        "explore_concept" => {
            if !title_ok(120) || text(b, "body").is_none() {
                return Err("a concept needs a title (1-120 bytes) and a body".into());
            }
            let terms = b.get("terms").and_then(Value::as_array);
            if terms.is_none_or(|t| t.len() > 20 || t.iter().any(|x| x.as_str().is_none_or(|s| s.trim().is_empty() || s.len() > 60))) {
                return Err("terms is a list of up to 20 words or phrases (1-60 bytes)".into());
            }
        }
        "explore_idea" => {
            if text(b, "text").is_none() {
                return Err("an idea needs text".into());
            }
            if let Some(c) = b.get("crop").filter(|c| !c.is_null()) {
                if !region_ok(c) {
                    return Err("crop is {page, x, y, w, h} with fractions 0..1".into());
                }
            }
        }
        "explore_use" => {
            if !title_ok(200) {
                return Err("a use needs a title (1-200 bytes)".into());
            }
            let ids = b.get("annotations").and_then(Value::as_array);
            if ids.is_some_and(|a| a.iter().any(|x| x.as_i64().is_none())) {
                return Err("annotations is a list of annotation ids".into());
            }
        }
        _ => {}
    }
    Ok(())
}

async fn require_manuscript(state: &AppState, m: &str) -> ApiResult<()> {
    let (store, m) = (state.store.clone(), m.to_string());
    let found = blocking(move || Ok(store.list_manuscripts()?.iter().any(|ms| ms.slug == m))).await?;
    if found { Ok(()) } else { Err(ApiError::not_found("no such manuscript")) }
}

/// Tasks, concepts and uses are curated content: only agents (the coordinator and its tools)
/// write them. An idea belongs to whoever created it; an agent may also update it (to mark it
/// queued or run) without taking it over.
async fn may_write(state: &AppState, coll: &'static str, m: &str, key: &str, author: &Author) -> ApiResult<()> {
    let agent = matches!(author, Author::Agent(_));
    if coll != "explore_idea" {
        return if agent { Ok(()) } else { Err(ApiError::Forbidden("only an agent may change tasks, concepts and uses".into())) };
    }
    if agent {
        return Ok(());
    }
    let (store, mm, kk) = (state.store.clone(), m.to_string(), key.to_string());
    let history = blocking(move || store.record_history(coll, &mm, &kk)).await?;
    // The owner is whoever wrote the first version since the idea was last deleted.
    let start = history.iter().rposition(|r| r.deleted).map_or(0, |i| i + 1);
    match history.get(start) {
        Some(first) if &first.author != author => Err(ApiError::Forbidden("this idea belongs to someone else".into())),
        _ => Ok(()),
    }
}

fn view(r: ws_store::Record) -> Value {
    json!({"key": r.key, "version": r.version, "author": r.author, "ts_ms": r.ts_ms, "data": r.body})
}

/// `GET /api/manuscripts/{m}/explore/{kind}`: current records of one collection.
pub(crate) async fn list(State(state): State<AppState>, Path((m, kind)): Path<(String, String)>) -> ApiResult<Json<Vec<Value>>> {
    let coll = collection(&kind)?;
    require_manuscript(&state, &m).await?;
    let store = state.store.clone();
    let recs = blocking(move || store.list_records(coll, &m, None)).await?;
    Ok(Json(recs.into_iter().map(view).collect()))
}

/// `PUT /api/manuscripts/{m}/explore/{kind}/{key}`: write a new version.
pub(crate) async fn put(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, kind, key)): Path<(String, String, String)>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(body) = body?;
    let coll = collection(&kind)?;
    if !valid_key(&key) || key.contains('@') {
        return Err(ApiError::BadRequest("key must be 1-128 of A-Z a-z 0-9 . _ : -".into()));
    }
    validate(coll, &body).map_err(ApiError::BadRequest)?;
    require_manuscript(&state, &m).await?;
    may_write(&state, coll, &m, &key, &author).await?;
    if let Some(p) = body.pointer("/region/page").and_then(Value::as_str) {
        crate::routes_library::require_page(&state.store, &m, p).await?;
    }
    let page = body.pointer("/region/page").or_else(|| body.pointer("/crop/page")).and_then(Value::as_str).map(String::from);
    let store = state.store.clone();
    let (rec, ev) = blocking(move || {
        store.put_record(&RecordWrite { collection: coll, manuscript: &m, key: &key, page: page.as_deref(), body }, &author)
    })
    .await?;
    if let Some(ev) = ev {
        let _ = state.bus.send(ev);
    }
    Ok(Json(view(rec)))
}

/// `DELETE /api/manuscripts/{m}/explore/{kind}/{key}` (versioned: history keeps it).
pub(crate) async fn delete(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, kind, key)): Path<(String, String, String)>,
) -> ApiResult<StatusCode> {
    let coll = collection(&kind)?;
    may_write(&state, coll, &m, &key, &author).await?;
    let store = state.store.clone();
    if let Some(ev) = blocking(move || store.delete_record(coll, &m, &key, &author)).await? {
        let _ = state.bus.send(ev);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task() -> Value {
        json!({"title": "Spot the tall letters", "kind": "spot", "why": "To see if eyes and transcription agree.",
               "region": {"page": "p1", "x": 0.1, "y": 0.1, "w": 0.5, "h": 0.2}})
    }

    #[test]
    fn task_shapes() {
        assert!(validate("explore_task", &task()).is_ok());
        for (ptr, bad) in [("/kind", json!("guess")), ("/why", json!("")), ("/region/w", json!(0.0)), ("/region/x", json!(1.5)), ("/title", json!(""))] {
            let mut b = task();
            *b.pointer_mut(ptr).unwrap() = bad.clone();
            assert!(validate("explore_task", &b).is_err(), "{ptr} {bad}");
        }
        let mut c = task();
        c["kind"] = json!("compare");
        assert!(validate("explore_task", &c).is_err());
        c["compare"] = json!({"other": {"page": "p2", "x": 0.0, "y": 0.0, "w": 0.1, "h": 0.1}});
        assert!(validate("explore_task", &c).is_ok());
    }

    #[test]
    fn trace_tasks_need_their_box() {
        let mut t = task();
        t["kind"] = json!("trace");
        assert!(validate("explore_task", &t).is_err());
        t["trace"] = json!({"set": "s1", "id": "t1", "box": [1, 2, 30, 40]});
        assert!(validate("explore_task", &t).is_ok());
        t["trace"]["set"] = json!("a:b");
        assert!(validate("explore_task", &t).is_err());
    }

    #[test]
    fn check_tasks_carry_their_items() {
        let mut t = task();
        t["kind"] = json!("check");
        assert!(validate("explore_task", &t).is_err());
        let item = |id: &str| json!({"id": id, "region": {"page": "p1", "x": 0.1, "y": 0.1, "w": 0.1, "h": 0.1},
                                      "readings": [{"label": "Machine", "text": "o"}, {"label": "ZL", "text": "y"}],
                                      "context": [{"label": "Line", "text": "a.b"}]});
        t["check"] = json!({"question": "Which matches the ink?", "options": ["Machine", "ZL", "None / unclear"], "items": [item("a:1"), item("b:2")]});
        assert!(validate("explore_task", &t).is_ok());
        for (ptr, bad) in [
            ("/check/items", json!([])),
            ("/check/items/0/id", json!("a b")),
            ("/check/items/1/id", json!("a:1")),
            ("/check/items/0/region/w", json!(0.0)),
            ("/check/items/0/readings", json!([])),
            ("/check/items/0/readings/0/text", json!("x".repeat(401))),
            ("/check/options", json!(["only one"])),
        ] {
            let mut b = t.clone();
            *b.pointer_mut(ptr).unwrap() = bad.clone();
            assert!(validate("explore_task", &b).is_err(), "{ptr} {bad}");
        }
        let many: Vec<Value> = (0..=MAX_CHECK_ITEMS).map(|i| item(&format!("i{i}"))).collect();
        t["check"]["items"] = json!(many);
        assert!(validate("explore_task", &t).is_err());
    }

    #[test]
    fn pick_tasks_carry_their_items() {
        let mut t = task();
        t["kind"] = json!("pick");
        assert!(validate("explore_task", &t).is_err());
        let item = |id: &str| json!({"id": id, "region": {"page": "p1", "x": 0.1, "y": 0.1, "w": 0.02, "h": 0.03}, "line": "p1:3",
                                      "guess": "ch", "alts": ["sh", "at165"], "readings": [{"label": "ZL", "text": "ch"}]});
        t["pick"] = json!({"question": "Which symbol is this?", "items": [item("f1r.3.4"), item("f1r.3.5"), {"id": "x", "region": {"page": "p1", "x": 0.2, "y": 0.2, "w": 0.1, "h": 0.1}}]});
        assert!(validate("explore_task", &t).is_ok());
        for (ptr, bad) in [
            ("/pick/items", json!([])),
            ("/pick/items/0/id", json!("a b")),
            ("/pick/items/1/id", json!("f1r.3.4")),
            ("/pick/items/0/region/h", json!(0.0)),
            ("/pick/items/0/guess", json!("@165")),
            ("/pick/items/0/alts", json!(["ok", "a b"])),
            ("/pick/items/0/readings", json!([{"label": "ZL"}])),
            ("/pick/items/0/line", json!("x".repeat(129))),
            ("/pick/question", json!("x".repeat(301))),
        ] {
            let mut b = t.clone();
            *b.pointer_mut(ptr).unwrap() = bad.clone();
            assert!(validate("explore_task", &b).is_err(), "{ptr} {bad}");
        }
        let many: Vec<Value> = (0..=MAX_CHECK_ITEMS).map(|i| item(&format!("i{i}"))).collect();
        t["pick"]["items"] = json!(many);
        assert!(validate("explore_task", &t).is_err());
    }

    #[test]
    fn other_shapes() {
        assert!(validate("explore_concept", &json!({"title": "Ligature", "body": "An alphabet.", "terms": ["ligature"]})).is_ok());
        assert!(validate("explore_concept", &json!({"title": "Ligature", "body": "x", "terms": [""]})).is_err());
        assert!(validate("explore_idea", &json!({"text": "maybe"})).is_ok());
        assert!(validate("explore_idea", &json!({"text": "maybe", "crop": {"page": "p", "x": 0, "y": 0, "w": 2, "h": 1}})).is_err());
        assert!(validate("explore_idea", &json!({"text": " "})).is_err());
        assert!(validate("explore_use", &json!({"title": "Chapter 6", "annotations": [1, 2]})).is_ok());
        assert!(validate("explore_use", &json!({"title": "Chapter 6", "annotations": ["a"]})).is_err());
        assert!(validate("explore_idea", &json!({"text": "x".repeat(MAX_RECORD_BYTES)})).is_err());
        assert!(validate("explore_idea", &json!([1])).is_err());
    }

    #[test]
    fn sources_must_be_web_links() {
        let mut t = task();
        t["known"] = json!([{"text": "x", "source": "https://example.org/a"}, {"text": "y", "source": null}]);
        assert!(validate("explore_task", &t).is_ok());
        for bad in ["javascript:alert(1)", " JavaScript:alert(1)", "data:text/html,x", "ledger/claims/a.md", "https://a b", "http://x\n"] {
            let mut t = task();
            t["reveal"] = json!({"answer": {"value": 1, "label": "l", "source": bad}});
            assert!(validate("explore_task", &t).is_err(), "{bad}");
        }
        let c = json!({"title": "Ligature", "body": "b", "terms": ["ligature"], "sources": [{"text": "t", "source": "javascript:x"}]});
        assert!(validate("explore_concept", &c).is_err());
        assert!(validate("explore_use", &json!({"title": "R", "source": 5})).is_err());
    }

    #[test]
    fn highlights_are_letter_classes() {
        for ok in ["[ktpf]", "[A]"] {
            assert!(highlight_ok(ok), "{ok}");
        }
        for bad in ["[]", "(a+)+$", "[a-z]", "[k]+", "ktpf", "[ä]"] {
            assert!(!highlight_ok(bad), "{bad}");
            let mut t = task();
            t["reveal"] = json!({"text": {"highlight": bad}});
            assert!(validate("explore_task", &t).is_err(), "{bad}");
        }
    }
}
