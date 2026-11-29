//! `ws addon`: list sandboxed add-ons and decide which may run. The approval
//! list lives beside the config file (`approvals.toml`); this command and the
//! native app's approval card are the only ways to change it.
use crate::Ctx;
use clap::Subcommand;
use std::path::{Path, PathBuf};
use ws_addon::{addons_dir, approvals_path, describe_permission, resolve, Approvals, Candidate};

#[derive(Subcommand)]
pub enum Command {
    /// List add-ons with their approval state and what they request.
    List,
    /// Approve an add-on as it is on disk now (this exact wasm hash).
    Approve {
        id: String,
        /// Approve only these permissions (comma separated, e.g. `read:pages,ui:panel`).
        #[arg(long, value_delimiter = ',')]
        only: Option<Vec<String>>,
    },
    /// Withdraw the approval of an add-on.
    Revoke { id: String },
}

fn scan(dir: &Path) -> Vec<Candidate> {
    Candidate::scan(dir)
        .into_iter()
        .filter_map(|(path, r)| match r {
            Ok(c) => Some(c),
            Err(e) => {
                eprintln!("ws: {}: {e}", path.display());
                None
            }
        })
        .collect()
}

pub fn run(ctx: &Ctx, cmd: Command) -> Result<(), Box<dyn std::error::Error>> {
    let dir: PathBuf = addons_dir(&ctx.config_path, &ctx.cfg.data_dir);
    let file = approvals_path(&ctx.config_path);
    let mut approvals = Approvals::load(&file)?;
    match cmd {
        Command::List => {
            let found = scan(&dir);
            if found.is_empty() {
                println!("no add-ons in {}", dir.display());
            }
            for c in &found {
                let r = resolve(&c.manifest, &c.sha256, &approvals);
                let state = match (r.approved, approvals.get(&c.manifest.id)) {
                    (true, _) if r.missing.is_empty() => "approved",
                    (true, _) => "approved (asks for more)",
                    (false, Some(_)) => "pending (changed since approval)",
                    (false, None) => "pending approval",
                };
                println!("{} {} - {state}", c.manifest.id, c.manifest.version);
                let (title, perms) = if r.approved { ("asks for more", &r.missing) } else { ("requests", &c.manifest.granted()) };
                if !perms.is_empty() {
                    println!("  {title}:");
                    for p in perms {
                        println!("    {p}: {}", describe_permission(p));
                    }
                }
            }
        }
        Command::Approve { id, only } => {
            let c = scan(&dir).into_iter().find(|c| c.manifest.id == id).ok_or_else(|| format!("no add-on {id:?} in {}", dir.display()))?;
            let a = approvals.approve(&c.manifest, &c.sha256, only.as_deref(), ws_core::now_ms())?;
            println!("approved {id}:");
            for p in &a.permissions {
                println!("  {p}: {}", describe_permission(p));
            }
            approvals.save(&file)?;
        }
        Command::Revoke { id } => {
            if !approvals.revoke(&id) {
                return Err(format!("{id:?} is not approved").into());
            }
            approvals.save(&file)?;
            println!("revoked {id}");
        }
    }
    Ok(())
}
