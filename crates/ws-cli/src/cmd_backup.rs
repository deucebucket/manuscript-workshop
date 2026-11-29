//! `ws backup` and `ws restore`: the database and chosen paths to and from an rclone remote.
use crate::Ctx;
use clap::Args;
use std::path::PathBuf;
use ws_backup::{Plan, Rclone};

/// Snapshots kept (locally, and so on the remote).
const KEEP_SNAPSHOTS: usize = 14;

#[derive(Args)]
pub struct BackupArgs {
    /// rclone destination, `remote:directory`. Defaults to `[backup] remote` in the config.
    #[arg(long)]
    remote: Option<String>,
}

#[derive(Args)]
pub struct RestoreArgs {
    /// rclone source, `remote:directory`. Defaults to `[backup] remote` in the config.
    #[arg(long)]
    from: Option<String>,
    /// Directory to restore into; it must not exist or be empty.
    #[arg(long)]
    to: PathBuf,
}

fn remote_or_default(given: Option<String>, ctx: &Ctx) -> Result<String, Box<dyn std::error::Error>> {
    given
        .or_else(|| ctx.cfg.backup.remote.clone())
        .ok_or_else(|| "no remote: pass it on the command line or set `remote` in the config's [backup] table".into())
}

pub fn backup(ctx: &Ctx, args: BackupArgs) -> Result<(), Box<dyn std::error::Error>> {
    let remote = remote_or_default(args.remote, ctx)?;
    let cfg = ctx.cfg.backup.clone();
    let plan = Plan {
        root: cfg.root,
        snapshots_dir: ctx.cfg.data_dir.join("snapshots"),
        // The library is always backed up, wherever it is.
        extra_dirs: vec![ctx.cfg.library_dir.clone()],
        remote: remote.clone(),
        paths: cfg.paths,
        keep: KEEP_SNAPSHOTS,
    };
    let store = ctx.open_store()?;
    let report = ws_backup::backup(&store, &plan, &Rclone::default())?;
    for path in &report.skipped {
        eprintln!("ws: skipped {path}: nothing there to back up");
    }
    eprintln!("ws: backed up {} sources to {remote}: {}", report.uploaded.len(), report.uploaded.join(", "));
    Ok(())
}

pub fn restore(ctx: &Ctx, args: RestoreArgs) -> Result<(), Box<dyn std::error::Error>> {
    let from = remote_or_default(args.from, ctx)?;
    match ws_backup::restore(&Rclone::default(), &from, &args.to)? {
        Some(db) => eprintln!("ws: restored {from} into {}; newest database snapshot: {}", args.to.display(), db.display()),
        None => eprintln!("ws: restored {from} into {}; no database snapshot found", args.to.display()),
    }
    Ok(())
}
