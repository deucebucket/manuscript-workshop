//! Guest SDK for workshop add-ons, API v0.
//!
//! An add-on implements [`Addon`] and exports it with [`export_addon!`]. The
//! same crate compiles natively (linked into the app, macro expands to
//! nothing) and to `wasm32-unknown-unknown` (sandboxed, loaded by the host).
//!
//! ABI v0 (core WASM, JSON through linear memory, no WASI):
//! - guest exports: `memory`, `ws_abi() -> u32` (must return [`API_VERSION`]),
//!   `ws_alloc(len) -> ptr`, `ws_free(ptr, len)`, and
//!   `ws_handle(ptr, len) -> u64`: input is an [`Event`] as JSON, output is
//!   the packed `(ptr << 32) | len` of a [`Reply`] as JSON. The host frees the
//!   reply with `ws_free`.
//! - host import `ws.call(ptr, len) -> u64`: request `{"fn": "...", "args": {...}}`,
//!   reply `{"ok": value}` or `{"err": "message"}`, written by the host into
//!   memory from `ws_alloc` and returned packed the same way.
//!
//! # Approval
//!
//! The permissions in your `addon.toml` are a *request*. The host runs a
//! sandboxed add-on only after the user approved this id at this exact wasm
//! hash, and then gives it only the permissions that are both requested and
//! approved. Until then it is listed as pending and receives no events; after
//! you rebuild the wasm it needs approving again. Calls outside the approved
//! set answer `{"err": "permission denied: <perm>"}`. Writes are limited to the
//! page in view (unless `write:any-page` was approved) and are recorded under
//! the add-on's own agent identity, with the user they were done for.
//!
//! Unknown fields are ignored on input; unknown host functions answer
//! `{"err": "unknown fn"}`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

mod export;
#[doc(hidden)]
pub use export::rt;

/// The add-on API major version this SDK speaks.
pub const API_VERSION: u32 = 0;

/// A message from the host to the add-on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// First event after load: the merged settings and the granted permissions.
    Init {
        api: u32,
        addon: String,
        #[serde(default)]
        settings: Value,
        #[serde(default)]
        permissions: Vec<String>,
    },
    PageOpened { manuscript: String, page: String },
    UiEvent { id: String, #[serde(default)] value: Value },
    RecordChanged { collection: String, key: String },
    Shutdown,
}

/// What an add-on answers to an [`Event`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<UiNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub log: Vec<String>,
    /// Commands for the host's command palette, menus and toolbars (needs `ui:tool`). `None`
    /// keeps the add-on's current commands; `Some` replaces them (`Some(vec![])` removes them).
    /// Running one sends a [`Event::UiEvent`] whose `id` is the command id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commands: Option<Vec<ToolCommand>>,
}

/// A command an add-on offers (see [`Reply::commands`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCommand {
    /// 1-40 of `a-z 0-9 . _ -`; unique within the add-on.
    pub id: String,
    /// Shown in menus and the palette (at most 80 characters).
    pub label: String,
    /// A suggested shortcut such as `Ctrl+Alt+K`. The host ignores it when it is taken; core
    /// shortcuts always win.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    /// When it applies: `page` (a page is open), `selection` (an item is selected), `panel`
    /// (the add-on's panel has focus); anything else or none means always.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
}

/// Declarative UI: a tree the host draws.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UiNode {
    Column { children: Vec<UiNode> },
    Row { children: Vec<UiNode> },
    Heading { text: String },
    Label { text: String },
    Stepper { id: String, label: String, value: i64, min: i64, max: i64 },
    Button { id: String, label: String },
    Toggle { id: String, label: String, value: bool },
    TextInput { id: String, label: String, value: String },
    Badge { text: String, tone: String },
}

/// A request to a host function.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostRequest {
    #[serde(rename = "fn")]
    pub func: String,
    #[serde(default)]
    pub args: Value,
}

/// The host's answer to a [`HostRequest`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HostReply {
    Ok(Value),
    Err(String),
}

impl From<Result<Value, String>> for HostReply {
    fn from(r: Result<Value, String>) -> Self {
        match r {
            Ok(v) => HostReply::Ok(v),
            Err(e) => HostReply::Err(e),
        }
    }
}

impl From<HostReply> for Result<Value, String> {
    fn from(r: HostReply) -> Self {
        match r {
            HostReply::Ok(v) => Ok(v),
            HostReply::Err(e) => Err(e),
        }
    }
}

/// Calls into the host (capability-checked by the host).
pub trait Host {
    fn call(&mut self, func: &str, args: Value) -> Result<Value, String>;
}

/// An add-on: one entry point for every event.
pub trait Addon: Send {
    fn handle(&mut self, event: Event, host: &mut dyn Host) -> Reply;
}
