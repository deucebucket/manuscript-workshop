//! Host side of the workshop add-on API v0.
//!
//! An add-on is a `Manifest` (`addon.toml`) plus code, loaded one of two ways
//! behind one [`AddonHost`]: in-process (`add_builtin`, a first-party crate
//! linked natively) or sandboxed (`add_wasm`, a `wasm32-unknown-unknown`
//! module run by wasmtime with no WASI, 64 MiB memory, fuel per dispatch and
//! an epoch deadline). Both see the same capability-checked host functions
//! ([`HostApi`]); the SDK crate (`ws-addon-sdk`) documents the byte-level ABI.
//!
//! # Approval
//!
//! A manifest only *requests* permissions. A sandboxed add-on is instantiated
//! only if the [`Approvals`] list (`approvals.toml`, beside the app's config)
//! has an entry for its id and the sha256 of its wasm, and its effective
//! permissions are always `requested ∩ approved` ([`resolve`]). Anything else
//! is registered as `PendingApproval` (not instantiated, no events) and listed
//! so a UI can ask, using [`describe_permission`] for plain-words prompts. A
//! changed wasm is a new add-on and needs a new approval; hot reload keeps it
//! pending. Linked-in first-party add-ons are approved implicitly with what
//! their bundled manifest declares. Only code that holds the user's decision
//! (the native app's approval card, `ws addon approve`) may call
//! `Approvals::approve`; nothing reachable from the web UI or HTTP API does.
//!
//! A trap, timeout, out-of-fuel or panic marks the add-on `Failed` and never
//! takes the host down.
mod approvals;
mod cache;
mod host;
mod hostapi;
mod import;
mod manifest;
mod paths;
mod wasm;

pub use cache::CandidateCache;
pub use approvals::{describe_permission, resolve, Approval, ApprovalError, Approvals, Resolved};
pub use host::{AddonError, AddonHost, AddonStatus, Candidate, Origin, Status};
pub use paths::{addons_dir, approvals_path};
pub use hostapi::{Ctx, HostApi};
pub use import::ImportHandle;
pub use manifest::{Manifest, ManifestError, Permissions};
pub use wasm::Limits;
