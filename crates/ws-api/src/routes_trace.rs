//! "Trace it": finger tracings of pen strokes on a zoomed crop of a page, saved as labelled ground truth
//! for a stroke tracer, plus the typed corrections of the ink-trace overlay.
//!
//! * A coordinator posts a *set* of crops (`POST .../explore/trace-sets`, agents only). Each crop becomes an
//!   ordinary `explore_task` record of kind `trace`, so it is listed and run like the other tasks. Posting the
//!   same set again replaces the set's tasks (submissions are never touched).
//! * Every submission is its own record in `explore_trace` under a fresh key: nothing is overwritten.
//! * `GET .../explore/trace-export?set=` returns the submissions in the ground-truth format.
//! * `GET .../overlay-corrections` returns the `overlay-correction` notes as typed rows.
use crate::auth::Identity;
use crate::error::{blocking, ApiError, ApiResult};
use crate::routes_library::require_page;
use crate::AppState;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::Json;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use ws_core::{valid_key, Author, Shape};
use ws_store::RecordWrite;

const COLL_TASK: &str = "explore_task";
const COLL_TRACE: &str = "explore_trace";
/// Most tasks in one set.
pub const MAX_TASKS: usize = 5_000;
/// Body limits of the two writes.
pub const MAX_SET_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_SUBMISSION_BYTES: usize = 2 * 1024 * 1024;
const MAX_STROKES: usize = 300;
const MAX_OWNED_STROKES: usize = 1_000;
const MAX_OWNED_NUMBERS: usize = 150_000;
const MAX_POINTS: usize = 40_000;
const CORRECTION_TAG: &str = "overlay-correction";
/// Tasks of a set sort after the other explore tasks.
const ORDER_BASE: i64 = 10_000;

async fn require_manuscript(state: &AppState, m: &str) -> ApiResult<()> {
    let (store, m) = (state.store.clone(), m.to_string());
    let found = blocking(move || Ok(store.list_manuscripts()?.iter().any(|ms| ms.slug == m))).await?;
    if found { Ok(()) } else { Err(ApiError::not_found("no such manuscript")) }
}

/// A set or task id: a record-key piece (no `@`, no `:` so the joined key stays unambiguous), at most 48 bytes.
pub(crate) fn id_ok(s: &str) -> bool {
    (1..=48).contains(&s.len()) && valid_key(s) && !s.contains('@') && !s.contains(':')
}

pub(crate) fn task_key(set: &str, id: &str) -> String {
    format!("trace:{set}:{id}")
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

/// `[x0, y0, x1, y1]` in page pixels, a non-empty box inside the page.
pub(crate) fn box_ok(b: &Value, w: u32, h: u32) -> Result<[f64; 4], String> {
    let a = b.as_array().filter(|a| a.len() == 4).ok_or("box is [x0, y0, x1, y1]")?;
    let v: Vec<f64> = a.iter().filter_map(num).collect();
    if v.len() != 4 {
        return Err("box holds four numbers".into());
    }
    let (w, h) = (f64::from(w), f64::from(h));
    if !(0.0 <= v[0] && v[0] < v[2] && v[2] <= w && 0.0 <= v[1] && v[1] < v[3] && v[3] <= h) {
        return Err(format!("box must be a non-empty rectangle inside the {w}x{h} page"));
    }
    Ok([v[0], v[1], v[2], v[3]])
}

/// Optional `owned`: `{line, strokes: [[x, y, w, x, y, w, ...], ...]}`, the ink the task's line owns, in page
/// pixels with a width per point. Stored with the task so the runner can dim the neighbours' ink.
pub(crate) fn owned_ok(o: &Value) -> Result<Value, String> {
    let line = o.get("line").and_then(Value::as_str).filter(|s| (1..=64).contains(&s.len()) && !s.contains('\0')).ok_or("owned.line is 1-64 bytes")?;
    let list = o.get("strokes").and_then(Value::as_array).ok_or("owned.strokes is a list")?;
    if list.len() > MAX_OWNED_STROKES {
        return Err(format!("owned.strokes has at most {MAX_OWNED_STROKES} strokes"));
    }
    let mut total = 0;
    let mut out = Vec::with_capacity(list.len());
    for (i, s) in list.iter().enumerate() {
        let a = s.as_array().filter(|a| !a.is_empty() && a.len() % 3 == 0).ok_or_else(|| format!("owned stroke {i}: x, y, w triples"))?;
        total += a.len();
        if total > MAX_OWNED_NUMBERS {
            return Err(format!("owned has at most {MAX_OWNED_NUMBERS} numbers in all"));
        }
        let nums: Option<Vec<Value>> = a.iter().map(|n| num(n).filter(|x| x.abs() < 1e6).map(|x| json!((x * 100.0).round() / 100.0))).collect();
        out.push(Value::Array(nums.ok_or_else(|| format!("owned stroke {i}: finite numbers"))?));
    }
    Ok(json!({"line": line, "strokes": out}))
}

/// `POST /api/manuscripts/{m}/explore/trace-sets`: replace a set of crops to trace. Agents only.
pub(crate) async fn post_set(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path(m): Path<String>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(body) = body?;
    if !matches!(author, Author::Agent(_)) {
        return Err(ApiError::Forbidden("only an agent may post trace sets".into()));
    }
    require_manuscript(&state, &m).await?;
    if body.get("manuscript").and_then(Value::as_str).is_some_and(|b| b != m) {
        return Err(ApiError::BadRequest("manuscript in the body does not match the URL".into()));
    }
    let set = body.get("set").and_then(Value::as_str).filter(|s| id_ok(s)).ok_or_else(|| ApiError::BadRequest("set is 1-48 of A-Z a-z 0-9 . _ -".into()))?.to_string();
    let tasks = body.get("tasks").and_then(Value::as_array).ok_or_else(|| ApiError::BadRequest("tasks is a list".into()))?;
    if tasks.is_empty() || tasks.len() > MAX_TASKS {
        return Err(ApiError::BadRequest(format!("a set has 1-{MAX_TASKS} tasks")));
    }
    let mut ids = BTreeSet::new();
    let mut pages: BTreeMap<String, (u32, u32)> = BTreeMap::new();
    let mut records = Vec::new();
    for (i, t) in tasks.iter().enumerate() {
        let bad = |why: &str| ApiError::BadRequest(format!("task {i}: {why}"));
        let id = t.get("id").and_then(Value::as_str).filter(|s| id_ok(s)).ok_or_else(|| bad("id is 1-48 of A-Z a-z 0-9 . _ -"))?;
        if !ids.insert(id.to_string()) {
            return Err(bad("duplicate id"));
        }
        let page = t.get("page").and_then(Value::as_str).filter(|s| !s.is_empty()).ok_or_else(|| bad("page is required"))?;
        let (w, h) = match pages.get(page) {
            Some(d) => *d,
            None => {
                let p = require_page(&state.store, &m, page).await?;
                pages.insert(page.to_string(), (p.image.width, p.image.height));
                (p.image.width, p.image.height)
            }
        };
        let bx = box_ok(t.get("box").unwrap_or(&Value::Null), w, h).map_err(|e| bad(&e))?;
        let hint = t.get("hint").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
        if hint.is_some_and(|h| h.len() > 400 || h.contains('\0')) {
            return Err(bad("hint is up to 400 bytes"));
        }
        let owned = match t.get("owned").filter(|o| !o.is_null()) {
            Some(o) => Some(owned_ok(o).map_err(|e| bad(&e))?),
            None => None,
        };
        let (fw, fh) = (f64::from(w), f64::from(h));
        let mut data = json!({
            "title": format!("Trace the strokes: page {page}, crop {id}"),
            "kind": "trace",
            "why": "Your tracings teach a stroke tracer where real pen strokes run, so its output can be checked against a human hand.",
            "order": ORDER_BASE + i as i64,
            "region": {"page": page, "x": bx[0] / fw, "y": bx[1] / fh, "w": (bx[2] - bx[0]) / fw, "h": (bx[3] - bx[1]) / fh},
            "trace": {"set": set, "id": id, "page": page, "box": bx, "hint": hint},
        });
        if let Some(h) = hint {
            data["prompt"] = json!(h);
        }
        if let Some(o) = owned {
            data["trace"]["owned"] = o;
        }
        records.push((task_key(&set, id), page.to_string(), data));
    }
    let (store, mm, set2) = (state.store.clone(), m.clone(), set.clone());
    let author2 = author.clone();
    let (kept, removed, evs) = blocking(move || {
        let wanted: BTreeSet<String> = records.iter().map(|r| r.0.clone()).collect();
        let mut evs = Vec::new();
        let mut removed = 0;
        for old in store.list_records(COLL_TASK, &mm, None)? {
            let in_set = old.body.pointer("/trace/set").and_then(Value::as_str) == Some(set2.as_str());
            if in_set && !wanted.contains(&old.key) {
                evs.extend(store.delete_record(COLL_TASK, &mm, &old.key, &author2)?);
                removed += 1;
            }
        }
        let n = records.len();
        for (key, page, body) in records {
            let (_, ev) = store.put_record(&RecordWrite { collection: COLL_TASK, manuscript: &mm, key: &key, page: Some(&page), body }, &author2)?;
            evs.extend(ev);
        }
        Ok((n, removed, evs))
    })
    .await?;
    for ev in evs {
        let _ = state.bus.send(ev);
    }
    Ok(Json(json!({"manuscript": m, "set": set, "tasks": kept, "removed": removed})))
}

/// Strokes as stored: `[{pts: [[x, y], ...], direction_sure}]`, coordinates in page pixels rounded to 0.01.
fn clean_strokes(v: &Value, w: u32, h: u32) -> Result<Value, String> {
    let list = v.as_array().ok_or("strokes is a list")?;
    if list.len() > MAX_STROKES {
        return Err(format!("at most {MAX_STROKES} strokes"));
    }
    let (fw, fh) = (f64::from(w), f64::from(h));
    let mut total = 0;
    let mut out = Vec::new();
    for (i, s) in list.iter().enumerate() {
        let pts = s.get("pts").and_then(Value::as_array).ok_or_else(|| format!("stroke {i}: pts is a list"))?;
        if pts.is_empty() {
            return Err(format!("stroke {i}: no points"));
        }
        total += pts.len();
        if total > MAX_POINTS {
            return Err(format!("at most {MAX_POINTS} points in all"));
        }
        let mut clean = Vec::with_capacity(pts.len());
        for p in pts {
            let xy = p.as_array().filter(|a| a.len() == 2).and_then(|a| Some((num(&a[0])?, num(&a[1])?))).ok_or_else(|| format!("stroke {i}: a point is [x, y]"))?;
            if !(-1.0..=fw + 1.0).contains(&xy.0) || !(-1.0..=fh + 1.0).contains(&xy.1) {
                return Err(format!("stroke {i}: a point lies outside the page"));
            }
            clean.push(json!([(xy.0 * 100.0).round() / 100.0, (xy.1 * 100.0).round() / 100.0]));
        }
        out.push(json!({"pts": clean, "direction_sure": s.get("direction_sure").and_then(Value::as_bool).unwrap_or(false)}));
    }
    Ok(Value::Array(out))
}

fn trace_view(r: &ws_store::Record, full: bool) -> Value {
    let mut d = r.body.clone();
    if !full {
        let n = d["strokes"].as_array().map_or(0, Vec::len);
        d.as_object_mut().map(|o| o.remove("strokes"));
        d["stroke_count"] = json!(n);
    }
    json!({"key": r.key, "user": r.author, "ts_ms": r.ts_ms, "data": d})
}

/// `POST /api/manuscripts/{m}/explore/trace-submissions`: save one tracing. Never overwrites.
pub(crate) async fn post_submission(
    State(state): State<AppState>,
    Identity(author): Identity,
    Path(m): Path<String>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let Json(body) = body?;
    require_manuscript(&state, &m).await?;
    let tkey = body.get("task").and_then(Value::as_str).ok_or_else(|| ApiError::BadRequest("task is the task key (trace:<set>:<id>)".into()))?.to_string();
    let (store, mm, k) = (state.store.clone(), m.clone(), tkey.clone());
    let task = blocking(move || store.get_record(COLL_TASK, &mm, &k)).await?;
    let task = task
        .filter(|t| t.body.get("kind").and_then(Value::as_str) == Some("trace"))
        .ok_or_else(|| ApiError::not_found("no such trace task"))?;
    let tr = &task.body["trace"];
    let (set, id, page) = (tr["set"].as_str().unwrap_or_default().to_string(), tr["id"].as_str().unwrap_or_default().to_string(), tr["page"].as_str().unwrap_or_default().to_string());
    let pg = require_page(&state.store, &m, &page).await?;
    let skipped = body.get("skipped").and_then(Value::as_bool).unwrap_or(false);
    let strokes = clean_strokes(body.get("strokes").unwrap_or(&json!([])), pg.image.width, pg.image.height).map_err(ApiError::BadRequest)?;
    let n = strokes.as_array().map_or(0, Vec::len);
    if skipped && n > 0 {
        return Err(ApiError::BadRequest("a skipped task has no strokes".into()));
    }
    if !skipped && n == 0 {
        return Err(ApiError::BadRequest("draw at least one stroke, or skip the task".into()));
    }
    let note = body.get("note").and_then(Value::as_str).map(str::trim).unwrap_or("");
    if note.len() > 2000 || note.contains('\0') {
        return Err(ApiError::BadRequest("note is up to 2000 bytes".into()));
    }
    let vp = body.get("viewport").and_then(|v| Some((num(v.get("w")?)?, num(v.get("h")?)?))).filter(|(w, h)| (0.0..=20_000.0).contains(w) && (0.0..=20_000.0).contains(h));
    let data = json!({
        "task": tkey, "task_id": id, "set": set, "page": page, "box": tr["box"],
        "strokes": strokes, "note": note, "skipped": skipped,
        "viewport": vp.map(|(w, h)| json!({"w": w.round(), "h": h.round()})),
    });
    let (store, mm, coll_key) = (state.store.clone(), m.clone(), format!("{set}:{id}"));
    let (rec, ev) = blocking(move || {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        // A fresh key every time: two submissions in one millisecond get a suffix, never a replacement.
        let mut key = format!("{coll_key}:{now}");
        let mut n = 1;
        while store.get_record(COLL_TRACE, &mm, &key)?.is_some() {
            key = format!("{coll_key}:{now}-{n}");
            n += 1;
        }
        store.put_record(&RecordWrite { collection: COLL_TRACE, manuscript: &mm, key: &key, page: Some(&page), body: data }, &author)
    })
    .await?;
    if let Some(ev) = ev {
        let _ = state.bus.send(ev);
    }
    Ok(Json(trace_view(&rec, false)))
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct SetQuery {
    set: Option<String>,
    task: Option<String>,
    /// `1` includes the strokes.
    full: Option<String>,
}

fn matches(r: &ws_store::Record, q: &SetQuery) -> bool {
    q.set.as_deref().is_none_or(|s| r.body["set"].as_str() == Some(s)) && q.task.as_deref().is_none_or(|t| r.body["task"].as_str() == Some(t))
}

/// `GET .../explore/trace-submissions[?set=&task=&full=1]`: submissions, without strokes unless `full=1`.
pub(crate) async fn list_submissions(State(state): State<AppState>, Path(m): Path<String>, Query(q): Query<SetQuery>) -> ApiResult<Json<Vec<Value>>> {
    require_manuscript(&state, &m).await?;
    let store = state.store.clone();
    let recs = blocking(move || store.list_records(COLL_TRACE, &m, None)).await?;
    let full = q.full.as_deref() == Some("1");
    Ok(Json(recs.iter().filter(|r| matches(r, &q)).map(|r| trace_view(r, full)).collect()))
}

/// UTC time as `YYYY-MM-DDTHH:MM:SSZ` (days-to-civil, proleptic Gregorian).
pub(crate) fn iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// `GET .../explore/trace-export?set=<set>[&user=<login>]`: every submission of a set as ground truth.
pub(crate) async fn export(State(state): State<AppState>, Path(m): Path<String>, Query(q): Query<SetQuery>) -> ApiResult<Json<Value>> {
    require_manuscript(&state, &m).await?;
    let set = q.set.clone().ok_or_else(|| ApiError::BadRequest("set is required".into()))?;
    let store = state.store.clone();
    let mut recs = blocking(move || store.list_records(COLL_TRACE, &m, None)).await?;
    recs.retain(|r| matches(r, &q));
    recs.sort_by_key(|r| (r.ts_ms, r.key.clone()));
    let users: BTreeSet<String> = recs.iter().map(|r| r.author.to_string()).collect();
    let tracer = match users.len() {
        1 => format!("workshop:{}", users.iter().next().unwrap()),
        _ => "workshop:multiple".to_string(),
    };
    let many = users.len() > 1;
    let snippets: Vec<Value> = recs
        .iter()
        .map(|r| {
            let strokes: Vec<Value> = r.body["strokes"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .enumerate()
                        .map(|(i, s)| json!({"id": format!("s{}", i + 1), "pts": s["pts"], "direction_sure": s["direction_sure"]}))
                        .collect()
                })
                .unwrap_or_default();
            let mut sn = json!({"id": r.body["task_id"], "page": r.body["page"], "box": r.body["box"], "strokes": strokes,
                                "junctions": [], "notes": r.body["note"], "submitted": iso(r.ts_ms)});
            if r.body["skipped"] == json!(true) {
                sn["skipped"] = json!(true);
            }
            if many {
                sn["tracer"] = json!(format!("workshop:{}", r.author));
            }
            sn
        })
        .collect();
    Ok(Json(json!({"set": set, "tracer": tracer, "snippets": snippets})))
}

// ------------------------------------------------------------ overlay corrections

/// Words of a legacy correction body: `overlay <layer> item <id> marked wrong`.
fn legacy_parts(body: &str) -> (Option<String>, Option<String>) {
    let first = body.lines().next().unwrap_or("");
    let w: Vec<&str> = first.split_whitespace().collect();
    if w.len() >= 5 && w[0] == "overlay" && w[2] == "item" {
        (Some(w[1].to_string()), Some(w[3].to_string()))
    } else {
        (None, None)
    }
}

/// `GET /api/manuscripts/{m}/overlay-corrections`: every `overlay-correction` note as
/// `{page, kind, stroke, x, y, layer, layer_version, comment, user, created}`. `x`, `y` are page pixels.
/// Notes made before corrections were typed come out with kind `unspecified`.
pub(crate) async fn corrections(State(state): State<AppState>, Path(m): Path<String>) -> ApiResult<Json<Value>> {
    require_manuscript(&state, &m).await?;
    let store = state.store.clone();
    let rows = blocking(move || {
        let mut out = Vec::new();
        for p in store.list_pages(&m)? {
            let (w, h) = (f64::from(p.image.width), f64::from(p.image.height));
            for a in store.list_annotations(&m, &p.page)? {
                if a.status.as_deref() == Some("deleted") || !a.tags.iter().any(|t| t == CORRECTION_TAG) {
                    continue;
                }
                let f = a.fields.as_ref();
                let fs = |k: &str| f.and_then(|o| o.get(k)).and_then(Value::as_str).map(String::from);
                let fnum = |k: &str| f.and_then(|o| o.get(k)).and_then(Value::as_f64);
                let (legacy_layer, legacy_stroke) = legacy_parts(&a.body);
                let (px, py) = match a.region.as_ref().map(|r| &r.shape) {
                    Some(Shape::Point { x, y }) => (Some(x * w), Some(y * h)),
                    _ => (None, None),
                };
                let comment = fs("comment").unwrap_or_else(|| a.body.lines().skip(1).collect::<Vec<_>>().join("\n"));
                out.push(json!({
                    "page": a.page,
                    "kind": fs("kind").unwrap_or_else(|| "unspecified".into()),
                    "stroke": fs("stroke").or(legacy_stroke),
                    "x": fnum("x").or(px.map(|v| (v * 10.0).round() / 10.0)),
                    "y": fnum("y").or(py.map(|v| (v * 10.0).round() / 10.0)),
                    "layer": fs("layer").or(legacy_layer),
                    "layer_version": fnum("layer_version"),
                    "comment": comment.trim(),
                    "user": a.author,
                    "created": a.created_ms,
                }));
            }
        }
        Ok(out)
    })
    .await?;
    Ok(Json(Value::Array(rows)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_dates() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(1_700_000_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(iso(951_782_400_000), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn boxes_and_ids() {
        assert!(box_ok(&json!([10, 10, 200, 90]), 1000, 800).is_ok());
        for bad in [json!([10, 10, 5, 90]), json!([0, 0, 1001, 5]), json!([1, 2, 3]), json!("x"), json!([-1, 0, 5, 5])] {
            assert!(box_ok(&bad, 1000, 800).is_err(), "{bad}");
        }
        assert!(id_ok("tr_f2v_0001") && !id_ok("a:b") && !id_ok("") && !id_ok("a@b"));
    }
}
