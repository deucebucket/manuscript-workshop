//! Background work for the import UI. Every call returns at once; the result arrives as a
//! [`Msg`] on the channel and the UI is asked to repaint.
use super::catalogue::CatalogueState;
use super::classify::{is_image, AddInput};
use super::env::ImportEnv;
use super::remove::RemoveInfo;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use ws_discover::{Query, SourceResult};
use ws_import::catalogue::Rows;
use ws_import::{ImportPlan, JobId, MetadataEdits, RemoveReport};
use ws_texts::{ImportCounts, Preview};

pub enum Pick {
    SourceFile,
    SourceFolder,
    TextFile,
}

pub enum Msg {
    Previewed { seq: u64, result: Result<ImportPlan, String> },
    Catalogue { seq: u64, result: Result<CatalogueState, String> },
    Started(Result<JobId, String>),
    Searched { seq: u64, results: Vec<SourceResult> },
    /// One line per catalogue row that could not be queued, plus how many were.
    Queued { queued: usize, problems: Vec<String> },
    TextPreview { seq: u64, result: Result<Preview, String> },
    TextImported(Result<(ImportCounts, String), String>),
    RemoveInfo { seq: u64, result: Result<RemoveInfo, String> },
    Removed(Result<RemoveReport, String>),
    Picked(Pick, Option<PathBuf>),
}

/// The handle the UI uses to start background work.
#[derive(Clone)]
pub struct Bg {
    pub env: Arc<ImportEnv>,
    pub tx: Sender<Msg>,
    pub ctx: egui::Context,
}

/// Largest transcription file read (the same cap as the parser).
fn read_text(path: &str) -> Result<Vec<u8>, String> {
    let p = Path::new(path.trim());
    let len = std::fs::metadata(p).map_err(|e| format!("{}: {e}", p.display()))?.len();
    if len > ws_texts::MAX_INPUT_BYTES as u64 {
        return Err(format!("{} is larger than {} MiB", p.display(), ws_texts::MAX_INPUT_BYTES >> 20));
    }
    std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// Copy loose images into one staging folder (names kept, clashes numbered) and return it.
pub fn stage_images(inbox: &Path, files: &[PathBuf]) -> std::io::Result<PathBuf> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dir = (0..).map(|n| inbox.join(format!("{stamp}-{n}")).join("New manuscript")).find(|d| !d.exists()).expect("unbounded range");
    std::fs::create_dir_all(&dir)?;
    for (i, f) in files.iter().filter(|f| is_image(f)).enumerate() {
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| format!("{i}.jpg"));
        let target = if dir.join(&name).exists() { dir.join(format!("{i}-{name}")) } else { dir.join(&name) };
        std::fs::copy(f, target)?;
    }
    Ok(dir)
}

impl Bg {
    fn run(&self, f: impl FnOnce(&ImportEnv) -> Msg + Send + 'static) {
        let (env, tx, ctx) = (self.env.clone(), self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(f(&env));
            ctx.request_repaint();
        });
    }

    pub fn preview(&self, seq: u64, input: AddInput) {
        let (env, tx, ctx) = (self.env.clone(), self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let msg = preview_input(&env, seq, input);
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }

    pub fn start(&self, plan: ImportPlan, edits: MetadataEdits) {
        self.run(move |env| Msg::Started(ws_import::start(plan, edits, &env.ictx).map_err(|e| e.to_string())));
    }

    pub fn search(&self, seq: u64, text: String) {
        let (disc, tx, ctx) = (self.env.discover.clone(), self.tx.clone(), self.ctx.clone());
        self.env.runtime.handle().spawn(async move {
            let results = disc.search_all(&Query::new(text)).await;
            let _ = tx.send(Msg::Searched { seq, results });
            ctx.request_repaint();
        });
    }

    pub fn import_rows(&self, cat: ws_import::catalogue::Catalogue, rows: Rows) {
        self.run(move |env| {
            let out = ws_import::catalogue::import_rows(&cat, &rows, &env.ictx);
            let mut queued = 0;
            let mut problems = Vec::new();
            for (index, r) in out {
                match r {
                    Ok(_) => queued += 1,
                    Err(e) => problems.push(format!("{}: {e}", cat.rows.iter().find(|r| r.index == index).map_or_else(|| format!("row {}", index + 1), |r| r.label()))),
                }
            }
            Msg::Queued { queued, problems }
        });
    }

    pub fn text_preview(&self, seq: u64, slug: String, path: String) {
        self.run(move |env| {
            let result = (|| {
                let bytes = read_text(&path)?;
                let pages = env.ictx.store.list_pages(&slug).map_err(|e| e.to_string())?;
                let name = Path::new(path.trim()).file_name().and_then(|n| n.to_str());
                ws_texts::preview(&bytes, name, &pages).map_err(|e| e.to_string())
            })();
            Msg::TextPreview { seq, result }
        });
    }

    pub fn text_import(&self, slug: String, path: String, layer: String) {
        self.run(move |env| {
            let result = (|| {
                let bytes = read_text(&path)?;
                let pages = env.ictx.store.list_pages(&slug).map_err(|e| e.to_string())?;
                let name = Path::new(path.trim()).file_name().and_then(|n| n.to_str());
                let format = ws_texts::detect(&bytes, name);
                let parsed = ws_texts::parse(&bytes, format).map_err(|e| e.to_string())?;
                let layers = ws_texts::to_layers(&parsed, &ws_texts::align(&parsed, &pages), &pages, &layer);
                if layers.is_empty() {
                    return Err("nothing to import: no page matches".to_string());
                }
                let counts = ws_texts::import(&env.ictx.store, &slug, &layer, &layers, &env.author).map_err(|e| e.to_string())?;
                Ok((counts, layer))
            })();
            Msg::TextImported(result)
        });
    }

    pub fn remove_info(&self, seq: u64, slug: String) {
        self.run(move |env| {
            let result = (|| {
                let store = &env.ictx.store;
                let pages = store.list_pages(&slug).map_err(|e| e.to_string())?.len() as u64;
                let refs = store.manuscript_refs(&slug).map_err(|e| e.to_string())?;
                let layout = ws_library::provenance::Layout::new(&env.ictx.library_dir, &slug).map_err(|e| e.to_string())?;
                let active_job = ws_import::jobs().iter().any(|j| j.slug == slug && !j.state.is_finished());
                Ok(RemoveInfo { pages, refs, directory: layout.manuscript_dir.is_dir(), active_job })
            })();
            Msg::RemoveInfo { seq, result }
        });
    }

    pub fn remove(&self, slug: String) {
        self.run(move |env| Msg::Removed(ws_import::remove(&slug, &env.ictx).map_err(|e| e.to_string())));
    }

    pub fn pick(&self, what: Pick) {
        self.run(move |_| {
            let dlg = rfd::FileDialog::new();
            let path = match what {
                Pick::SourceFolder => dlg.set_title("Choose a folder of images").pick_folder(),
                Pick::SourceFile => dlg.set_title("Choose a zip, PDF, IIIF manifest or catalogue").pick_file(),
                Pick::TextFile => dlg.set_title("Choose a transcription file").pick_file(),
            };
            Msg::Picked(what, path)
        });
    }
}

fn preview_input(env: &ImportEnv, seq: u64, input: AddInput) -> Msg {
    let text = match input {
        AddInput::Path(p) => p,
        // Remote data: fetched only, never classified as a path or catalogue file.
        AddInput::RemoteUrl(u) => return Msg::Previewed { seq, result: ws_import::preview_remote(&u, &env.pctx).map_err(|e| e.to_string()) },
        AddInput::Images(files) => match stage_images(&env.inbox, &files) {
            Ok(dir) => dir.to_string_lossy().into_owned(),
            Err(e) => return Msg::Previewed { seq, result: Err(format!("could not copy the images: {e}")) },
        },
    };
    let text = text.trim().to_string();
    match ws_import::detect(&text) {
        Ok(ws_import::SourceKind::Catalogue) if !text.to_ascii_lowercase().starts_with("http") => {
            let result = ws_import::catalogue::read(Path::new(&text)).map(|c| CatalogueState::new(PathBuf::from(&text), c)).map_err(|e| e.to_string());
            Msg::Catalogue { seq, result }
        }
        Ok(_) => Msg::Previewed { seq, result: ws_import::preview(&text, &env.pctx).map_err(|e| e.to_string()) },
        Err(e) => Msg::Previewed { seq, result: Err(e.to_string()) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staging_copies_images_only_and_numbers_clashes() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let files = [a.join("p.png"), b.join("p.png"), b.join("notes.txt")];
        for f in &files {
            std::fs::write(f, b"x").unwrap();
        }
        let dir = stage_images(&tmp.path().join("inbox"), &files).unwrap();
        let mut names: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, vec!["1-p.png".to_string(), "p.png".to_string()]);
        let again = stage_images(&tmp.path().join("inbox"), &files).unwrap();
        assert_ne!(dir, again, "every drop gets its own folder");
    }
}
