//! `ws font`: a manuscript's fonts (the font pack the text pane and the overlay draw text in).
//! `check` tests a file the way an upload is tested (in a font-check worker process with hard
//! limits, see `ws_api::fontguard`), without storing it; `remove` takes a font out (for example
//! one that does not load).
use crate::Ctx;
use clap::{Args as ClapArgs, Subcommand};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use ws_api::fontguard::FontChecker;
use ws_api::{fontcheck, fontpack};
use ws_core::Author;

#[derive(Subcommand)]
pub enum Command {
    /// List a manuscript's fonts.
    List(MsArgs),
    /// Check a font file (TTF, OTF, WOFF, WOFF2) as an upload would be checked; nothing is stored.
    Check {
        file: PathBuf,
    },
    /// Add a font file to a manuscript (the default font, or a named variant).
    Add(AddArgs),
    /// Remove a font from a manuscript (the default font, or a named variant).
    Remove(RemoveArgs),
}

#[derive(ClapArgs)]
pub struct MsArgs {
    manuscript: String,
}

#[derive(ClapArgs)]
pub struct AddArgs {
    manuscript: String,
    file: PathBuf,
    /// Variant name (1-40 of A-Z a-z 0-9 _ -); default: the default font.
    #[arg(long, default_value = "default")]
    variant: String,
    /// The name people see.
    #[arg(long)]
    label: Option<String>,
}

#[derive(ClapArgs)]
pub struct RemoveArgs {
    manuscript: String,
    /// Variant name; default: the default font.
    #[arg(long, default_value = "default")]
    variant: String,
}

/// The worker-backed checker, with the verdict cache the server uses.
fn checker(ctx: &Ctx) -> FontChecker {
    FontChecker::core().with_cache_dir(ctx.cfg.cache_dir().join("font-verdicts"))
}

fn author() -> Author {
    Author::Agent("cli".into())
}

pub fn run(ctx: &Ctx, c: Command) -> Result<(), Box<dyn std::error::Error>> {
    match c {
        Command::List(a) => {
            let store = ctx.open_store()?;
            let ck = checker(ctx);
            let fonts = fontpack::list(&store, &a.manuscript)?;
            if fonts.is_empty() {
                println!("{} has no fonts", a.manuscript);
            }
            for f in fonts {
                let path = f.path(&ctx.cfg.library_dir, &a.manuscript);
                let state = match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| ck.check(&b, &AtomicBool::new(false)).map(|_| ())) {
                    Ok(()) => "ok".to_string(),
                    Err(e) => format!("DOES NOT LOAD: {e}"),
                };
                println!("{}\t{}\t{}\t{state}", f.variant, f.name(), f.media_type);
            }
            Ok(())
        }
        Command::Check { file } => {
            let len = std::fs::metadata(&file)?.len();
            if len > fontpack::MAX_FONT_BYTES as u64 {
                return Err(format!("{}: larger than the {} MB upload limit", file.display(), fontpack::MAX_FONT_BYTES >> 20).into());
            }
            let c = checker(ctx).check(&std::fs::read(&file)?, &AtomicBool::new(false)).map_err(|e| format!("{}: not a usable font: {e}", file.display()))?;
            match c.kind {
                fontcheck::Kind::Woff2 => println!("{}: WOFF2, header ok (the browser checks the rest; the native app needs TTF, OTF or WOFF)", file.display()),
                k => println!("{}: {} ok, {} glyphs, {} characters mapped", file.display(), k.ext().to_uppercase(), c.glyphs, c.mapped_chars),
            }
            Ok(())
        }
        Command::Add(a) => {
            let store = ctx.open_store()?;
            if !store.list_manuscripts()?.iter().any(|m| m.slug == a.manuscript) {
                return Err(format!("no manuscript {}", a.manuscript).into());
            }
            let len = std::fs::metadata(&a.file)?.len();
            if len > fontpack::MAX_FONT_BYTES as u64 {
                return Err(format!("a font is at most {} MB", fontpack::MAX_FONT_BYTES >> 20).into());
            }
            let e = fontpack::save(&store, &ctx.cfg.library_dir, &a.manuscript, &a.variant, a.label.as_deref(), &std::fs::read(&a.file)?, &author(), &checker(ctx), &AtomicBool::new(false))?;
            println!("added {} to {} as {}", e.name(), a.manuscript, e.variant);
            Ok(())
        }
        Command::Remove(a) => {
            let store = ctx.open_store()?;
            if fontpack::remove(&store, &ctx.cfg.library_dir, &a.manuscript, &a.variant, &author())? {
                println!("removed font {} from {}", a.variant, a.manuscript);
                Ok(())
            } else {
                Err(format!("{} has no font {}", a.manuscript, a.variant).into())
            }
        }
    }
}
