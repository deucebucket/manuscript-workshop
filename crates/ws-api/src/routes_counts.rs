//! Per-page counts: read and write one page, export a whole manuscript.
//! The author is always the caller's [`Identity`]. Which fields exist is
//! set by `[counts]` in the config.
use crate::auth::Identity;
use crate::error::{blocking, ApiError, ApiResult};
use crate::routes_library::require_page;
use crate::{csv, AppState};
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use ws_core::{Author, CountChange, CountData, Measurement};
use ws_store::RecordWrite;

/// Record collection of the per-manuscript field library.
pub const COLLECTION_COUNT_FIELD: &str = "count_field";
/// Rows of a page's count history returned at most.
const HISTORY_LIMIT: u32 = 500;

/// Marker for a count nobody has entered, in CSV (and the default of `?missing=`).
pub const MISSING: &str = "missing";

/// One field of a page as clients see it. Never entered: `value`,
/// `author` and `ts_ms` are null. `data` is the per-item or sequence detail.
#[derive(Debug, Serialize)]
pub(crate) struct Entry {
    field: String,
    value: Option<i64>,
    note: Option<String>,
    author: Option<Author>,
    ts_ms: Option<i64>,
    #[serde(flatten)]
    info: FieldInfo,
    data: Option<Value>,
    /// The field the value was recorded under, when it came from a merged field.
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<String>,
}

/// What a field is: from the config (`builtin`) or the library on the page.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct FieldInfo {
    /// Display name.
    name: String,
    /// Group path, outermost first, e.g. ["Roots"].
    #[serde(default)]
    group: Vec<String>,
    /// number | list | sequence
    #[serde(default = "default_kind")]
    kind: String,
    /// Sequence codes and what they mean, e.g. {"y": "yellow"}.
    #[serde(default)]
    legend: BTreeMap<String, String>,
    #[serde(default)]
    order: i64,
    #[serde(default)]
    merged_into: Option<String>,
    #[serde(default, skip_deserializing)]
    builtin: bool,
}

fn default_kind() -> String {
    "number".into()
}

/// A field id: 1-48 of a-z 0-9 _ -, starting with a letter or digit.
pub(crate) fn valid_field_id(f: &str) -> bool {
    (1..=48).contains(&f.len())
        && f.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && f.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

/// Every field of the manuscript in display order, merged ones included:
/// configured fields, then the library (a library entry with a configured
/// id overrides its description).
pub(crate) async fn field_library(state: &AppState, m: &str) -> ApiResult<Vec<(String, FieldInfo)>> {
    let (store, mm) = (state.store.clone(), m.to_string());
    let records = blocking(move || store.list_records(COLLECTION_COUNT_FIELD, &mm, None)).await?;
    let live = state.live();
    let mut out: Vec<(String, FieldInfo)> = live
        .counts
        .fields_for(m)
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let info = FieldInfo { name: f.replace(['_', '-'], " "), group: vec![], kind: default_kind(), legend: BTreeMap::new(), order: i as i64 - 1000, merged_into: None, builtin: true };
            (f.clone(), info)
        })
        .collect();
    for r in records {
        let Ok(mut info) = serde_json::from_value::<FieldInfo>(r.body) else { continue };
        if let Some(slot) = out.iter_mut().find(|(id, _)| *id == r.key) {
            info.builtin = true;
            slot.1 = info;
        } else {
            out.push((r.key, info));
        }
    }
    out.sort_by(|a, b| a.1.group.cmp(&b.1.group).then(a.1.order.cmp(&b.1.order)).then_with(|| a.1.name.cmp(&b.1.name)));
    Ok(out)
}

#[derive(Debug, Serialize)]
pub(crate) struct PageCounts {
    manuscript: String,
    page: String,
    fields: Vec<Entry>,
}

/// A value alone, or a value with a note and optionally per-item values
/// (`items`) or a sequence (`sequence`), whose total becomes the value.
/// `null` clears the count.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum Input {
    Detail {
        #[serde(default)]
        value: Option<i64>,
        #[serde(default)]
        note: Option<String>,
        #[serde(default)]
        items: Option<Value>,
        #[serde(default)]
        sequence: Option<Value>,
    },
    Value(Option<i64>),
}

/// The live (not merged) field ids, in display order.
async fn fields_of(state: &AppState, m: &str) -> ApiResult<Vec<String>> {
    Ok(field_library(state, m).await?.into_iter().filter(|(_, i)| i.merged_into.is_none()).map(|(id, _)| id).collect())
}

/// The latest value per live field; a field with no value of its own shows
/// the newest value of a field merged into it.
fn entries(library: &[(String, FieldInfo)], latest: &[Measurement]) -> Vec<Entry> {
    library
        .iter()
        .filter(|(_, info)| info.merged_into.is_none())
        .map(|(f, info)| {
            let own = latest.iter().find(|m| &m.field == f);
            let merged = || {
                latest
                    .iter()
                    .filter(|m| library.iter().any(|(id, i)| id == &m.field && i.merged_into.as_deref() == Some(f.as_str())))
                    .max_by_key(|m| m.ts_ms)
            };
            let (hit, from) = match own {
                Some(m) => (Some(m), None),
                None => match merged() {
                    Some(m) => (Some(m), Some(m.field.clone())),
                    None => (None, None),
                },
            };
            match hit {
                Some(m) => Entry { field: f.clone(), value: m.value, note: m.note.clone(), author: Some(m.author.clone()), ts_ms: Some(m.ts_ms), info: info.clone(), data: m.data.clone(), from },
                None => Entry { field: f.clone(), value: None, note: None, author: None, ts_ms: None, info: info.clone(), data: None, from: None },
            }
        })
        .collect()
}

async fn read_page(state: &AppState, m: &str, p: &str) -> ApiResult<PageCounts> {
    let library = field_library(state, m).await?;
    let (store, mm, pp) = (state.store.clone(), m.to_string(), p.to_string());
    let latest = blocking(move || store.page_counts(&mm, &pp)).await?;
    Ok(PageCounts { manuscript: m.into(), page: p.into(), fields: entries(&library, &latest) })
}

/// The page's counts as plain text for the assistant: every field with a
/// value, its per-item values or sequence (with the legend), and its note.
pub(crate) async fn page_counts_text(state: &AppState, m: &str, p: &str) -> ApiResult<String> {
    let counts = read_page(state, m, p).await?;
    let mut out = String::new();
    for e in counts.fields.iter().filter(|e| e.value.is_some() || e.note.is_some()) {
        let path = e.info.group.iter().chain(std::iter::once(&e.info.name)).cloned().collect::<Vec<_>>().join(" > ");
        let mut line = format!("- {path}: {}", e.value.map_or("(no value)".to_string(), |v| v.to_string()));
        match e.data.as_ref().and_then(|d| serde_json::from_value::<CountData>(d.clone()).ok()) {
            Some(CountData::Items(items)) => {
                let parts: Vec<String> = items
                    .iter()
                    .enumerate()
                    .map(|(i, it)| format!("{}={}", it.label.clone().unwrap_or_else(|| format!("#{}", i + 1)), it.value))
                    .collect();
                line.push_str(&format!(" (total of {} sub-items: {})", items.len(), parts.join(", ")));
            }
            Some(CountData::Sequence(seq)) => {
                line.push_str(&format!(" (sequence of {}: {})", seq.len(), seq.join(" ")));
                if !e.info.legend.is_empty() {
                    let legend: Vec<String> = e.info.legend.iter().map(|(k, v)| format!("{k}={v}")).collect();
                    line.push_str(&format!("; legend {}", legend.join(", ")));
                }
            }
            None => {}
        }
        if let Some(n) = &e.note {
            line.push_str(&format!("; note: {n}"));
        }
        out.push_str(&line);
        out.push('\n');
    }
    if out.is_empty() {
        return Ok(out);
    }
    Ok(format!(
        "Hand counts on this page (entered by the researcher; a total is the sum of its sub-items or the length of its sequence):\n{out}"
    ))
}

/// `GET /api/manuscripts/{m}/pages/{p}/counts`
pub(crate) async fn get_page(
    State(state): State<AppState>,
    Path((m, p)): Path<(String, String)>,
) -> ApiResult<Json<PageCounts>> {
    require_page(&state.store, &m, &p).await?;
    Ok(Json(read_page(&state, &m, &p).await?))
}

/// `PUT /api/manuscripts/{m}/pages/{p}/counts` with `{field: value | {value, note}}`.
/// Fields not named are left alone.
pub(crate) async fn put_page(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, p)): Path<(String, String)>,
    body: Result<Json<BTreeMap<String, Input>>, JsonRejection>,
) -> ApiResult<Json<PageCounts>> {
    let Json(body) = body?;
    require_page(&state.store, &m, &p).await?;
    let fields = fields_of(&state, &m).await?;
    if body.is_empty() {
        return Err(ApiError::BadRequest("no fields given".into()));
    }
    let mut changes = Vec::new();
    for (field, input) in body {
        if !fields.contains(&field) {
            return Err(ApiError::BadRequest(format!("unknown field {field:?}; fields are: {}", fields.join(", "))));
        }
        let (value, note, data) = match input {
            Input::Detail { value, note, items, sequence } => {
                let detail = match (items, sequence) {
                    (Some(_), Some(_)) => return Err(ApiError::BadRequest(format!("{field}: give items or sequence, not both"))),
                    (Some(items), None) => Some(json!({"items": items})),
                    (None, Some(seq)) => Some(json!({"sequence": seq})),
                    (None, None) => None,
                };
                match detail {
                    Some(d) => {
                        let parsed: CountData = serde_json::from_value(d).map_err(|e| ApiError::BadRequest(format!("{field}: {e}")))?;
                        let total = parsed.validate().map_err(|e| ApiError::BadRequest(format!("{field}: {e}")))?;
                        let stored = serde_json::to_value(&parsed).map_err(|e| ApiError::internal("count detail", e))?;
                        (Some(total), note, Some(stored))
                    }
                    None => (value, note, None),
                }
            }
            Input::Value(value) => (value, None, None),
        };
        changes.push(CountChange { field, value, note, data });
    }
    let (store, mm, pp) = (state.store.clone(), m.clone(), p.clone());
    let event = blocking(move || store.set_counts(&mm, &pp, &changes, &author)).await?;
    if let Some(event) = event {
        // No subscribers is not an error: the event is already in the log.
        let _ = state.bus.send(event);
    }
    Ok(Json(read_page(&state, &m, &p).await?))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ExportQuery {
    /// `json` (default) or `csv`.
    format: Option<String>,
    /// CSV text for a never-entered count; default [`MISSING`].
    missing: Option<String>,
}

/// `GET /api/manuscripts/{m}/counts/export[?format=csv&missing=NA]`: every
/// page (in order) by every configured field. A count nobody entered is
/// `null` in JSON (the page also lists it under `missing`) and the marker in CSV.
pub(crate) async fn export(
    State(state): State<AppState>,
    Path(m): Path<String>,
    query: Result<Query<ExportQuery>, QueryRejection>,
) -> ApiResult<Response> {
    let Query(q) = query.map_err(|e| ApiError::BadRequest(e.body_text()))?;
    let csv_out = match q.format.as_deref() {
        None | Some("json") => false,
        Some("csv") => true,
        Some(other) => return Err(ApiError::BadRequest(format!("format must be json or csv, not {other:?}"))),
    };
    let library = field_library(&state, &m).await?;
    let fields: Vec<String> = library.iter().filter(|(_, i)| i.merged_into.is_none()).map(|(id, _)| id.clone()).collect();
    let (store, mm) = (state.store.clone(), m.clone());
    let (pages, latest) = blocking(move || {
        if !store.list_manuscripts()?.iter().any(|ms| ms.slug == mm) {
            return Ok(None);
        }
        Ok(Some((store.list_pages(&mm)?, store.manuscript_counts(&mm)?)))
    })
    .await?
    .ok_or_else(|| ApiError::not_found(format!("no manuscript {m:?}")))?;

    // Latest per (page, field); a merged field's values fill its target where the target has none.
    let target = |f: &str| library.iter().find(|(id, _)| id == f).and_then(|(_, i)| i.merged_into.clone()).unwrap_or_else(|| f.to_string());
    let mut by_page: BTreeMap<&str, BTreeMap<String, &Measurement>> = BTreeMap::new();
    for own in [true, false] {
        for meas in latest.iter().filter(|x| (target(&x.field) == x.field) == own) {
            let slot = by_page.entry(&meas.page).or_default();
            let t = target(&meas.field);
            let newer = slot.get(&t).is_none_or(|cur| !own && cur.field != t && cur.ts_ms < meas.ts_ms);
            if own || newer {
                slot.insert(t, meas);
            }
        }
    }
    let mut pages: Vec<_> = pages.iter().collect();
    pages.sort_by_key(|p| p.order);
    let get = |page: &str, f: &String| by_page.get(page).and_then(|c| c.get(f)).copied();
    let value = |page: &str, f: &String| get(page, f).and_then(|m| m.value);
    let detail = |page: &str, f: &String| get(page, f).and_then(|m| m.data.clone());
    // Progress counts only the configured fields, as before.
    let required: Vec<String> = library.iter().filter(|(_, i)| i.builtin && i.merged_into.is_none()).map(|(id, _)| id.clone()).collect();
    let with_detail: Vec<&String> = fields.iter().filter(|f| pages.iter().any(|p| detail(&p.page, f).is_some())).collect();

    if csv_out {
        let marker = q.missing.as_deref().unwrap_or(MISSING);
        if marker.len() > 16 || !marker.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '.' | '-')) {
            return Err(ApiError::BadRequest("missing marker must be at most 16 chars of [A-Za-z0-9_ .-]".into()));
        }
        let mut head = vec!["page".to_string(), "label".to_string()];
        head.extend(fields.iter().cloned());
        head.extend(with_detail.iter().map(|f| format!("{f}_detail")));
        let mut out = csv::row(&head);
        for p in &pages {
            let mut cells = vec![p.page.clone(), p.label.clone()];
            cells.extend(fields.iter().map(|f| value(&p.page, f).map_or(marker.to_string(), |v| v.to_string())));
            cells.extend(with_detail.iter().map(|f| detail(&p.page, f).map_or(String::new(), |d| detail_text(&d))));
            out.push_str(&csv::row(&cells));
        }
        return Ok((StatusCode::OK, [(header::CONTENT_TYPE, "text/csv; charset=utf-8")], out).into_response());
    }

    let rows: Vec<Value> = pages
        .iter()
        .map(|p| {
            let counts: BTreeMap<&String, Option<i64>> = fields.iter().map(|f| (f, value(&p.page, f))).collect();
            let details: BTreeMap<&String, Value> = fields.iter().filter_map(|f| Some((f, detail(&p.page, f)?))).collect();
            let notes: BTreeMap<&String, String> = fields.iter().filter_map(|f| Some((f, get(&p.page, f)?.note.clone()?))).collect();
            let missing: Vec<&String> = required.iter().filter(|f| value(&p.page, f).is_none()).collect();
            json!({"page": p.page, "label": p.label, "counts": counts, "details": details, "notes": notes, "missing": missing})
        })
        .collect();
    let counted = rows.iter().filter(|_| !required.is_empty()).filter(|r| r["missing"].as_array().is_some_and(|a| a.is_empty())).count();
    let field_info: BTreeMap<&String, &FieldInfo> = library.iter().map(|(id, i)| (id, i)).collect();
    Ok(Json(json!({
        "manuscript": m, "fields": fields, "field_info": field_info, "missing_marker": MISSING,
        "pages_total": rows.len(), "pages_counted": counted, "pages": rows,
    }))
    .into_response())
}

/// A detail as one CSV cell: `label=6;12` for items, `y g y` for a sequence.
fn detail_text(d: &Value) -> String {
    match serde_json::from_value::<CountData>(d.clone()) {
        Ok(CountData::Items(items)) => items
            .iter()
            .map(|i| i.label.as_ref().map_or(i.value.to_string(), |l| format!("{l}={}", i.value)))
            .collect::<Vec<_>>()
            .join(";"),
        Ok(CountData::Sequence(seq)) => seq.join(" "),
        Err(_) => String::new(),
    }
}

/// `GET /api/manuscripts/{m}/count-fields`: the field library, merged fields included.
pub(crate) async fn list_fields(State(state): State<AppState>, Path(m): Path<String>) -> ApiResult<Json<Vec<Value>>> {
    let (store, mm) = (state.store.clone(), m.clone());
    if !blocking(move || Ok(store.list_manuscripts()?.iter().any(|x| x.slug == mm))).await? {
        return Err(ApiError::not_found(format!("no manuscript {m:?}")));
    }
    let lib = field_library(&state, &m).await?;
    Ok(Json(lib.into_iter().map(|(id, info)| { let mut v = json!(info); v["field"] = json!(id); v }).collect()))
}

/// `PUT /api/manuscripts/{m}/count-fields/{id}`: add, rename, regroup or
/// merge a field. Versioned; nothing recorded under it is changed.
pub(crate) async fn put_field(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path((m, id)): Path<(String, String)>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(body) = body?;
    if !valid_field_id(&id) {
        return Err(ApiError::BadRequest("field id must be 1-48 of a-z, 0-9, '_', '-'".into()));
    }
    let info: FieldInfo = serde_json::from_value(body).map_err(|e| ApiError::BadRequest(e.to_string()))?;
    if info.name.trim().is_empty() || info.name.len() > 80 || info.group.len() > 4 || info.group.iter().any(|g| g.trim().is_empty() || g.len() > 60) {
        return Err(ApiError::BadRequest("name must be 1-80 bytes; group at most 4 parts of 1-60 bytes".into()));
    }
    if !["number", "list", "sequence"].contains(&info.kind.as_str()) {
        return Err(ApiError::BadRequest("kind must be number, list or sequence".into()));
    }
    if info.legend.len() > 40 || info.legend.iter().any(|(k, v)| k.is_empty() || k.len() > 16 || v.len() > 60) {
        return Err(ApiError::BadRequest("legend: at most 40 codes of 1-16 bytes, meanings up to 60".into()));
    }
    let library = field_library(&state, &m).await?;
    if let Some(t) = &info.merged_into {
        let ok = t != &id && library.iter().any(|(fid, i)| fid == t && i.merged_into.is_none());
        if !ok {
            return Err(ApiError::BadRequest("merged_into must name another live field".into()));
        }
        if library.iter().any(|(_, i)| i.merged_into.as_deref() == Some(id.as_str())) {
            return Err(ApiError::BadRequest("other fields are merged into this one; merge them first".into()));
        }
    }
    let (store, mm, key) = (state.store.clone(), m.clone(), id.clone());
    let data = json!(info);
    let (rec, ev) = blocking(move || {
        if !store.list_manuscripts()?.iter().any(|x| x.slug == mm) {
            return Err(ws_store::StoreError::NotFound(format!("manuscript {mm:?}")));
        }
        store.put_record(&RecordWrite { collection: COLLECTION_COUNT_FIELD, manuscript: &mm, key: &key, page: None, body: data }, &author)
    })
    .await?;
    if let Some(ev) = ev {
        let _ = state.bus.send(ev);
    }
    let mut v = rec.body;
    v["field"] = json!(id);
    v["version"] = json!(rec.version);
    Ok(Json(v))
}

/// `GET /api/manuscripts/{m}/pages/{p}/counts/history`: every recorded row, newest first.
pub(crate) async fn history(State(state): State<AppState>, Path((m, p)): Path<(String, String)>) -> ApiResult<Json<Vec<Measurement>>> {
    require_page(&state.store, &m, &p).await?;
    let store = state.store.clone();
    Ok(Json(blocking(move || store.page_count_history(&m, &p, HISTORY_LIMIT)).await?))
}
