//! The optional tables of the config: `[import]`, `[layers]`, `[counts]`, `[assistant]`, `[backup]`.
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
    /// Longest side, in pixels, of an image requested from an IIIF image service. The importer
    /// asks each service for the full image; one larger than this is requested scaled down to it.
    /// `0`: no limit. A server that will not serve the full image in one request is read in tiles
    /// (stitched, stored as JPEG) when the full size is within the limit.
    #[serde(default = "default_iiif_max_px")]
    pub iiif_max_px: u32,
    /// Largest PDF the importer opens, in MiB (the whole file is read into memory).
    #[serde(default = "default_pdf_max_mb")]
    pub pdf_max_mb: u64,
    /// Most one PDF stream may inflate to, in MiB (object streams while loading, an image's data
    /// when it is decoded). Bounds what a crafted file can make the importer allocate.
    #[serde(default = "default_pdf_max_decoded_mb")]
    pub pdf_max_decoded_mb: u64,
}

impl Default for ImportConfig {
    fn default() -> Self {
        ImportConfig {
            pdf_renderer: Vec::new(),
            pdf_renderer_timeout_s: default_pdf_renderer_timeout(),
            max_upload_mb: default_max_upload_mb(),
            max_upload_files: default_max_upload_files(),
            max_inbox_mb: default_max_inbox_mb(),
            iiif_max_px: default_iiif_max_px(),
            pdf_max_mb: default_pdf_max_mb(),
            pdf_max_decoded_mb: default_pdf_max_decoded_mb(),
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

fn default_pdf_max_mb() -> u64 {
    512
}

fn default_pdf_max_decoded_mb() -> u64 {
    256
}

impl ImportConfig {
    /// The PDF limits this config sets.
    pub fn pdf_limits(&self) -> ws_import::PdfLimits {
        ws_import::PdfLimits { max_file_bytes: self.pdf_max_mb << 20, max_decoded_bytes: (self.pdf_max_decoded_mb << 20) as usize }
    }
}

fn default_iiif_max_px() -> u32 {
    ws_library::iiif_image::DEFAULT_MAX_PX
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
        if self.iiif_max_px != 0 && !(256..=200_000).contains(&self.iiif_max_px) {
            return bad("iiif_max_px must be 0 (no limit) or 256-200000");
        }
        if !(1..=4096).contains(&self.pdf_max_mb) || !(1..=4096).contains(&self.pdf_max_decoded_mb) {
            return bad("pdf_max_mb and pdf_max_decoded_mb must be 1-4096");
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

/// Image layers (filters): the renderer and where its output is cached.
///
/// Without a `command` the built-in filter set (`ws-filters`, in-process, no external program)
/// renders the layers, unless `builtin = false`. With a `command` that external program renders
/// them and `builtin` is ignored: the command wins. Without the `[layers]` table at all the
/// built-in set is on with the defaults below.
#[derive(Debug, Clone, Deserialize)]
pub struct LayersConfig {
    /// The renderer program and its leading arguments, run without a shell.
    /// `render --image <path> --out <dir>` or `version` is appended. Empty: the built-in set.
    #[serde(default)]
    pub command: Vec<String>,
    /// Without a `command`: whether the built-in filter set is offered (default true).
    #[serde(default = "default_true")]
    pub builtin: bool,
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
    /// Empty: with the built-in set, the two presets (`manuscript-ink`, `clahe-2-5`); with an
    /// external renderer, every render is the full set.
    #[serde(default)]
    pub prerender: Vec<String>,
    /// Size limit of the layers cache in MB (default 20480, 20 GB; 0: no limit). After each render
    /// the renderings of the pages looked at longest ago are removed until the cache fits. A
    /// 50-megapixel page through all 14 built-in filters takes about 600 MB.
    #[serde(default = "default_layers_cache_mb")]
    pub max_cache_mb: u64,
}

impl Default for LayersConfig {
    /// The built-in filter set with the default limits (what a config without `[layers]` gets).
    fn default() -> Self {
        LayersConfig {
            command: Vec::new(),
            builtin: true,
            workdir: None,
            cache_dir: None,
            max_concurrent: default_layers_concurrent(),
            timeout_s: default_layers_timeout(),
            nice: default_layers_nice(),
            env: BTreeMap::new(),
            prerender: Vec::new(),
            max_cache_mb: default_layers_cache_mb(),
        }
    }
}

fn default_true() -> bool {
    true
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
fn default_layers_cache_mb() -> u64 {
    20 * 1024
}

impl LayersConfig {
    /// Rendered by the built-in filter set (no `command`).
    pub fn is_builtin(&self) -> bool {
        self.command.is_empty()
    }

    /// The layers rendered first (a partial rendering): the configured `prerender`, else for the
    /// built-in set the two presets. Empty: every render is the full set.
    pub fn prerender_ids(&self) -> Vec<String> {
        if !self.prerender.is_empty() || !self.is_builtin() {
            return self.prerender.clone();
        }
        ws_filters::PRESETS.iter().map(|s| s.to_string()).collect()
    }

    /// The cache size limit in bytes (`None`: no limit).
    pub fn max_cache_bytes(&self) -> Option<u64> {
        (self.max_cache_mb > 0).then(|| self.max_cache_mb.saturating_mul(1 << 20))
    }

    pub(super) fn validate(&self) -> Result<(), ConfigError> {
        let bad = |m: &str| Err(ConfigError::Invalid(format!("layers: {m}")));
        // An empty command is the built-in set; a given one must name a program.
        if self.command.first().is_some_and(|c| c.trim().is_empty()) || self.command.iter().any(|a| a.contains('\0')) {
            return bad("command must be an argv array naming a program (or left out for the built-in filters)");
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

#[derive(Debug, Clone, Default, Deserialize)]
pub struct AssistantConfig {
    /// The client program and its leading arguments, run without a shell. `args` follow.
    pub command: Vec<String>,
    /// Arguments after `command`. `{messages}` (on its own or inside an argument) becomes the path
    /// of a JSON file with the conversation (`[{"role", "content"}, ...]`); an argument that is
    /// exactly `{grounded}` becomes `grounded_args` when the question carries page or source
    /// context, and nothing otherwise. Must use `{messages}`. Default `["{messages}"]`.
    #[serde(default)]
    pub args: Option<Vec<String>>,
    /// Arguments for a question with context: put where `args` has `{grounded}`, else at the
    /// end. Default none.
    #[serde(default)]
    pub grounded_args: Option<Vec<String>>,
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

/// The placeholder for the conversation file in `[assistant] args`.
pub const MESSAGES_PLACEHOLDER: &str = "{messages}";
/// The argument of `[assistant] args` replaced by `grounded_args`.
pub const GROUNDED_PLACEHOLDER: &str = "{grounded}";


fn default_args() -> (Vec<String>, Vec<String>) {
    (vec![MESSAGES_PLACEHOLDER.to_string()], Vec::new())
}

impl AssistantConfig {
    /// The arguments after `command` for one run: `messages` is the conversation file.
    pub fn client_args(&self, messages: &std::path::Path, grounded: bool) -> Vec<std::ffi::OsString> {
        let (default_args, default_grounded) = default_args();
        let args = self.args.as_ref().unwrap_or(&default_args);
        let extra = self.grounded_args.as_ref().unwrap_or(&default_grounded);
        let mut out = Vec::new();
        let mut placed = false;
        for a in args {
            if a == GROUNDED_PLACEHOLDER {
                placed = true;
                if grounded {
                    out.extend(extra.iter().map(Into::into));
                }
            } else if a.contains(MESSAGES_PLACEHOLDER) {
                let mut parts = a.split(MESSAGES_PLACEHOLDER);
                let mut arg = std::ffi::OsString::from(parts.next().unwrap_or_default());
                for rest in parts {
                    arg.push(messages.as_os_str());
                    arg.push(rest);
                }
                out.push(arg);
            } else {
                out.push(a.into());
            }
        }
        if grounded && !placed {
            out.extend(extra.iter().map(Into::into));
        }
        out
    }

    /// The name answers are written under.
    pub fn author_name(&self) -> String {
        self.author.clone().unwrap_or_else(|| "assistant".to_string())
    }

    pub(crate) fn validate(&self) -> Result<(), ConfigError> {
        if self.command.first().is_none_or(|c| c.trim().is_empty()) {
            return Err(ConfigError::Invalid("assistant.command must name a program".to_string()));
        }
        if let Some(args) = &self.args {
            if !args.iter().any(|a| a.contains(MESSAGES_PLACEHOLDER)) {
                return Err(ConfigError::Invalid("assistant.args must pass the conversation file: use {messages}".to_string()));
            }
        }
        if self.grounded_args.as_ref().is_some_and(|g| g.iter().any(|a| a.contains(MESSAGES_PLACEHOLDER) || a == GROUNDED_PLACEHOLDER)) {
            return Err(ConfigError::Invalid("assistant.grounded_args cannot hold {messages} or {grounded}".to_string()));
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
