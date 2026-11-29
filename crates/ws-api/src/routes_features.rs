//! `GET /api/features`: which views the web app should offer on this server.
//!
//! A view is offered when the build and the config can serve it (a hard requirement) and,
//! unless `[views]` says otherwise, when it has something to show:
//!
//! | view | needs | shown by default when |
//! |---|---|---|
//! | `lab` | | symbol sets, symbols, compositions or equations exist |
//! | `fonts`, `groups`, `atlas`, `label` | the `research-extras` build feature | their records (or a labelling queue) exist |
//! | `explore` | | explore tasks, concepts, ideas or uses exist |
//! | `research`, `tests`, `import` | | always (`import` cannot be switched off) |
//! | `chat` | `[assistant]` | always |
//! | `kb` | `[kb]` | always |
//! | `filters` | `[layers]` | always |
//! | `counts` | count fields in `[counts]` | always |
//! | `addons` | | an add-on is installed |
//!
//! The response shape is a contract with the web app:
//! `{"views": {<view>: bool, ...}, "chat_label": string|null, "filters": [layer id], "mode": "local"|"proxy"}`.
use crate::config::VIEW_NAMES;
use crate::error::{blocking, ApiResult};
use crate::AppState;
use axum::extract::State;
use axum::Json;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Record collections whose presence turns a view on.
const DATA: &[(&str, &[&str])] = &[
    ("lab", &["symbol_set", "symbol", "composition", "equation"]),
    ("fonts", &["font_candidate", "font_vote", "font_repair"]),
    ("groups", &["glyph_group"]),
    ("atlas", &["atlas", "atlas_label"]),
    ("explore", &["explore_task", "explore_concept", "explore_idea", "explore_use"]),
];

/// Views compiled only into a build with the research extras.
const EXTRAS: [&str; 4] = ["fonts", "groups", "atlas", "label"];

fn has_addons(state: &AppState) -> bool {
    let dir = crate::routes_addons::addons_dir(state);
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| e.path().join("addon.toml").is_file())
}

/// Every view name with whether it is offered (`import` included, always true).
pub(crate) async fn views(state: &AppState) -> ApiResult<BTreeMap<&'static str, bool>> {
    let live = state.live();
    let (store, library) = (state.store.clone(), state.cfg.library_dir.clone());
    let addons = has_addons(state);
    let data: BTreeMap<&'static str, bool> = blocking(move || {
        let mut out = BTreeMap::new();
        for (view, collections) in DATA {
            out.insert(*view, store.any_records(collections)?);
        }
        #[cfg(feature = "research-extras")]
        out.insert("label", crate::extras::has_label_queue(&library));
        #[cfg(not(feature = "research-extras"))]
        let _ = &library;
        Ok(out)
    })
    .await?;
    let cfg = &state.cfg;
    let counts = !live.counts.fields.is_empty() || live.counts.manuscripts.values().any(|f| !f.is_empty());
    let mut out = BTreeMap::new();
    for view in VIEW_NAMES.iter().copied() {
        let hard = match view {
            v if EXTRAS.contains(&v) => cfg!(feature = "research-extras"),
            "chat" => cfg.assistant.is_some(),
            "kb" => cfg.kb.is_some(),
            "filters" => cfg.layers.is_some(),
            "counts" => counts,
            _ => true,
        };
        let soft = match view {
            "addons" => addons,
            v => data.get(v).copied().unwrap_or(true),
        };
        out.insert(view, hard && live.views.get(view).unwrap_or(soft));
    }
    out.insert("import", true);
    Ok(out)
}

/// `GET /api/features`.
pub(crate) async fn features(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let views = views(&state).await?;
    let live = state.live();
    let mut map = Map::new();
    for view in VIEW_NAMES.iter().copied().chain(std::iter::once("import")) {
        map.insert(view.to_string(), json!(views.get(view).copied().unwrap_or(false)));
    }
    let filters: Vec<String> = if state.cfg.layers.is_some() {
        live.prerender.iter().filter(|id| crate::layers::valid_layer_id(id)).cloned().collect()
    } else {
        Vec::new()
    };
    let chat_label = if state.cfg.assistant.is_some() { live.chat_label } else { None };
    Ok(Json(json!({
        "views": map,
        "chat_label": chat_label,
        "filters": filters,
        "mode": state.cfg.mode_name(),
    })))
}
