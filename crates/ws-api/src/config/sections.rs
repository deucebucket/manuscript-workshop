//! The optional tables of the config: `[import]`, `[layers]`, `[kb]`, `[counts]`, `[assistant]`, `[backup]`.
use super::ConfigError;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// `[import]`: optional helpers for the importer.
#[derive(Debug, Clone, Deserialize)]
pub struct ImportConfig {
    /// A program that renders PDF pages that are not a single embedded image, as an argv
    /// array (never a shell string). It is run as `<argv...> <pdf> <page-number> <out.png>`
    /// (page numbers start at 1). Empty: such pages are listed as not importable.
    #[serde(default)]
    pub pdf_renderer: Vec<String>,
    /// A render that runs longer than this is killed.
    #[serde(default = "default_pdf_renderer_timeout")]
    pub pdf_renderer_timeout_s: u64,
    /// Largest single upload from the browser (zip, PDF, images or catalogue), in MiB.
    #[serde(default = "default_max_upload_mb")]
    pub max_upload_mb: u64,
    /// Most files in one upload (a dropped folder of page images).
    #[serde(default = "default_max_upload_files")]
    pub max_upload_files: usize,
    /// Most disk, in MiB, that waiting uploads may use together.
    #[serde(default = "default_max_inbox_mb")]
    pub max_inbox_mb: u64,
}

impl Default for ImportConfig {
    fn default() -> Self {
        ImportConfig {
            pdf_renderer: Vec::new(),
            pdf_renderer_timeout_s: default_pdf_renderer_timeout(),
            max_upload_mb: default_max_upload_mb(),
            max_upload_files: default_max_upload_files(),
            max_inbox_mb: default_max_inbox_mb(),
        }
    }
}

fn default_max_upload_mb() -> u64 {
    2048
}

fn default_max_upload_files() -> usize {
    2000
}

fn default_max_inbox_mb() -> u64 {
    8192
}

fn default_pdf_renderer_timeout() -> u64 {
    300
}

impl ImportConfig {
    pub(super) fn validate(&self) -> Result<(), ConfigError> {
        let bad = |m: &str| Err(ConfigError::Invalid(format!("import: {m}")));
        if !self.pdf_renderer.is_empty()
            && (self.pdf_renderer[0].trim().is_empty() || self.pdf_renderer.iter().any(|a| a.contains('\0')))
        {
            return bad("pdf_renderer must be an argv array naming a program");
        }
        if !(1..=86_400).contains(&self.pdf_renderer_timeout_s) {
            return bad("pdf_renderer_timeout_s must be 1-86400");
        }
        if !(1..=65_536).contains(&self.max_upload_mb) || !(1..=1_048_576).contains(&self.max_inbox_mb) {
            return bad("max_upload_mb must be 1-65536 and max_inbox_mb 1-1048576");
        }
        if self.max_upload_mb > self.max_inbox_mb {
            return bad("max_upload_mb must not exceed max_inbox_mb");
        }
        if !(1..=100_000).contains(&self.max_upload_files) {
            return bad("max_upload_files must be 1-100000");
        }
        Ok(())
    }
}

/// The external image-layer renderer and where its output is cached.
#[derive(Debug, Clone, Deserialize)]
pub struct LayersConfig {
    /// The renderer program and its leading arguments, run without a shell.
    /// `render --image <path> --out <dir>` or `version` is appended.
    pub command: Vec<String>,
    /// Working directory of the renderer; resolved against the config's directory.
    pub workdir: Option<PathBuf>,
    /// Where renderings and their tiles are cached; default `<data_dir>/layers`.
    pub cache_dir: Option<PathBuf>,
    /// Renders running at once.
    #[serde(default = "default_layers_concurrent")]
    pub max_concurrent: usize,
    /// A render that runs longer than this is killed.
    #[serde(default = "default_layers_timeout")]
    pub timeout_s: u64,
    /// Niceness the renderer runs at (0 = unchanged).
    #[serde(default = "default_layers_nice")]
    pub nice: u8,
    /// Extra environment for the renderer. Thread counts default to 1.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Layer ids rendered ahead of time for every page (`ws layers prerender`) and first on demand:
    /// a quick partial rendering that is served at once. The rest is rendered when a viewer asks for it.
    /// Empty: every render is the full set.
    #[serde(default)]
    pub prerender: Vec<String>,
}

fn default_layers_concurrent() -> usize {
    1
}
fn default_layers_timeout() -> u64 {
    900
}
fn default_layers_nice() -> u8 {
    10
}

impl LayersConfig {
    pub(super) fn validate(&self) -> Result<(), ConfigError> {
        let bad = |m: &str| Err(ConfigError::Invalid(format!("layers: {m}")));
        if self.command.first().is_none_or(|c| c.trim().is_empty()) || self.command.iter().any(|a| a.contains('\0')) {
            return bad("command must be a non-empty argv array naming a program");
        }
        if !(1..=8).contains(&self.max_concurrent) {
            return bad("max_concurrent must be 1-8");
        }
        if !(1..=86_400).contains(&self.timeout_s) {
            return bad("timeout_s must be 1-86400");
        }
        if self.nice > 19 {
            return bad("nice must be 0-19");
        }
        for (k, v) in &self.env {
            let ok_key = !k.is_empty()
                && !k.starts_with(|c: char| c.is_ascii_digit())
                && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
            if !ok_key || v.contains('\0') {
                return bad(&format!("env: {k:?} is not a valid variable"));
            }
        }
        Ok(())
    }
}

/// A project knowledge base reached through a command-line program that prints JSON.
/// The workshop knows nothing about the project: it runs
/// `<command...> <subcommand> --json <options>` without a shell and relays the JSON.
/// Subcommands used: `status`, `search`, `known`, `idea` (see the KB tool's own docs).
#[derive(Debug, Clone, Deserialize)]
pub struct KbConfig {
    /// The program and its leading arguments.
    pub command: Vec<String>,
    /// Working directory of the program; resolved against the config's directory.
    pub workdir: PathBuf,
    /// Longest wait for a search or drawer, in seconds (default 60).
    #[serde(default = "default_kb_timeout")]
    pub timeout_secs: u64,
    /// Longest wait for "Check my idea", which may summarise through a model (default 240).
    #[serde(default = "default_kb_idea_timeout")]
    pub idea_timeout_secs: u64,
}

fn default_kb_timeout() -> u64 {
    60
}

fn default_kb_idea_timeout() -> u64 {
    240
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct CountsConfig {
    /// Fields offered for every manuscript, in display order.
    #[serde(default)]
    pub fields: Vec<String>,
    /// Manuscript slug -> fields, replacing `fields` for that manuscript.
    #[serde(default)]
    pub manuscripts: BTreeMap<String, Vec<String>>,
}

impl CountsConfig {
    /// The fields configured for a manuscript.
    pub fn fields_for(&self, slug: &str) -> &[String] {
        self.manuscripts.get(slug).unwrap_or(&self.fields)
    }

    pub(super) fn validate(&self) -> Result<(), ConfigError> {
        let lists = std::iter::once(("counts.fields".to_string(), &self.fields))
            .chain(self.manuscripts.iter().map(|(m, f)| (format!("counts.manuscripts.{m}"), f)));
        for (name, fields) in lists {
            let mut seen = std::collections::BTreeSet::new();
            for f in fields {
                let ok = (1..=32).contains(&f.len())
                    && f.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
                    && f.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'));
                if !ok {
                    return Err(ConfigError::Invalid(format!(
                        "{name}: {f:?} is not a field name (1-32 of a-z, 0-9, '_', '-')"
                    )));
                }
                if !seen.insert(f) {
                    return Err(ConfigError::Invalid(format!("{name}: duplicate field {f:?}")));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssistantConfig {
    /// The client program and its leading arguments, run without a shell.
    /// `ask`, the options and `-- <question>` are appended.
    pub command: Vec<String>,
    /// Directory the allowlisted sources are read from; resolved against the config's directory.
    #[serde(default = "default_backup_root")]
    pub root: PathBuf,
    /// Working directory of the client; default `root`. Resolved like `root`.
    pub workdir: Option<PathBuf>,
    /// Allowlisted source files: patterns relative to `root`, `*` matching within one path component.
    #[serde(default)]
    pub sources: Vec<String>,
    /// What the web app calls the assistant ("Chat", "Ask the archive"); reported as `chat_label`
    /// by `GET /api/features`. Re-read on SIGHUP.
    #[serde(default)]
    pub label: Option<String>,
    /// The model name written as the author of answers (`model:<author>`); default `assistant`.
    #[serde(default)]
    pub author: Option<String>,
}

impl AssistantConfig {
    /// The name answers are written under.
    pub fn author_name(&self) -> String {
        self.author.clone().unwrap_or_else(|| "assistant".to_string())
    }

    pub(super) fn validate(&self) -> Result<(), ConfigError> {
        if self.command.first().is_none_or(|c| c.trim().is_empty()) {
            return Err(ConfigError::Invalid("assistant.command must name a program".to_string()));
        }
        if let Some(a) = &self.author {
            if !matches!(format!("model:{a}").parse(), Ok(ws_core::Author::Model(_))) {
                return Err(ConfigError::Invalid(format!("assistant.author = {a:?} is not a plain model name")));
            }
        }
        if let Some(l) = &self.label {
            if l.trim().is_empty() || l.chars().count() > 60 || l.chars().any(char::is_control) {
                return Err(ConfigError::Invalid("assistant.label must be 1-60 characters, no control characters".to_string()));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct BackupConfig {
    /// Default rclone destination (`remote:directory`) when `--remote` is not given.
    pub remote: Option<String>,
    /// Files and directories to copy, relative to `root`; one `*` allowed in the last component.
    #[serde(default)]
    pub paths: Vec<String>,
    /// What `paths` are relative to; resolved against the config's directory.
    #[serde(default = "default_backup_root")]
    pub root: PathBuf,
}

impl Default for BackupConfig {
    fn default() -> Self {
        BackupConfig { remote: None, paths: Vec::new(), root: default_backup_root() }
    }
}

fn default_backup_root() -> PathBuf {
    PathBuf::from("../..")
}
