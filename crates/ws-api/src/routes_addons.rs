//! `GET /api/addons`: the installed add-ons and what each may do, read-only.
//!
//! Approvals live in `approvals.toml` beside the config file and are changed only by
//! `ws addon approve|revoke` or the native app's approval card: no HTTP route may approve
//! an add-on or change an approval (see `ws_addon`'s module docs).
use crate::error::{ApiError, ApiResult};
use crate::AppState;
use axum::extract::State;
use axum::Json;
use serde::Serialize;
use std::path::PathBuf;
use ws_addon::{describe_permission, resolve, Approvals, CandidateCache};

/// Manifests and wasm hashes, re-read only when the files change (see [`CandidateCache`]).
static CANDIDATES: std::sync::LazyLock<CandidateCache> = std::sync::LazyLock::new(CandidateCache::new);

/// One add-on as the web app lists it.
#[derive(Debug, Serialize)]
pub(crate) struct AddonView {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    /// `approved`, `approved_partial` (it asks for more than was approved), `pending` (never
    /// approved), `changed` (its code changed since it was approved) or `invalid` (unreadable).
    pub status: &'static str,
    pub requested: Vec<Permission>,
    pub granted: Vec<Permission>,
    /// Why an `invalid` add-on could not be read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct Permission {
    pub id: String,
    /// The permission in plain words, as every approval prompt words it.
    pub description: String,
}

fn perms(list: &[String]) -> Vec<Permission> {
    list.iter().map(|p| Permission { id: p.clone(), description: describe_permission(p) }).collect()
}

/// The add-ons directory: `[native] addons_dir` of the config file, else `<data_dir>/addons`.
pub(crate) fn addons_dir(state: &AppState) -> PathBuf {
    match &state.config_path {
        Some(path) => ws_addon::addons_dir(path, &state.cfg.data_dir),
        None => state.cfg.data_dir.join("addons"),
    }
}

fn list_blocking(state: &AppState) -> Result<Vec<AddonView>, String> {
    // A refused approvals file (wrong owner or mode, a symlink, unreadable) approves nothing: every
    // add-on is listed as pending with the reason, which stays generic here (it names local paths;
    // the details are in the server log and in `ws addon list`).
    let (approvals, refused) = match &state.config_path {
        Some(path) => match Approvals::load(&ws_addon::approvals_path(path)) {
            Ok(a) => (a, None),
            Err(e) => {
                tracing::warn!("add-on approvals refused: {e}");
                (Approvals::default(), Some("approvals.toml was refused (see `ws addon list` or the server log), so no add-on is approved".to_string()))
            }
        },
        // Without a config file there is nowhere approvals could have been written.
        None => (Approvals::default(), None),
    };
    let mut out = Vec::new();
    for (dir, found) in CANDIDATES.scan(&addons_dir(state)) {
        let c = match found {
            Ok(c) => c,
            Err(e) => {
                let id = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                out.push(AddonView {
                    name: id.clone(),
                    id,
                    version: String::new(),
                    description: String::new(),
                    status: "invalid",
                    requested: Vec::new(),
                    granted: Vec::new(),
                    error: Some(e.to_string()),
                });
                continue;
            }
        };
        let r = resolve(&c.manifest, &c.sha256, &approvals);
        let status = match (r.approved, approvals.get(&c.manifest.id).is_some()) {
            (true, _) if r.missing.is_empty() => "approved",
            (true, _) => "approved_partial",
            (false, true) => "changed",
            (false, false) => "pending",
        };
        let m = &c.manifest;
        out.push(AddonView {
            id: m.id.clone(),
            name: m.name.clone(),
            version: m.version.clone(),
            description: m.description.clone(),
            status,
            requested: perms(&m.granted()),
            granted: perms(&r.granted),
            error: refused.clone(),
        });
    }
    Ok(out)
}

/// `GET /api/addons`.
pub(crate) async fn list(State(state): State<AppState>) -> ApiResult<Json<Vec<AddonView>>> {
    let addons = tokio::task::spawn_blocking(move || list_blocking(&state))
        .await
        .map_err(|e| ApiError::internal("list add-ons", e))?
        .map_err(|e| ApiError::internal("read add-on approvals", e))?;
    Ok(Json(addons))
}
