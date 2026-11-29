//! `ws agent add <name>`
use crate::Ctx;
use clap::Subcommand;

#[derive(Subcommand)]
pub enum Command {
    /// Create an agent token. The token is printed once, alone, on stdout.
    Add { name: String },
}

fn valid_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

pub fn run(ctx: &Ctx, cmd: Command) -> Result<(), Box<dyn std::error::Error>> {
    let Command::Add { name } = cmd;
    if !valid_name(&name) {
        return Err(format!("invalid agent name {name:?}: use 1-64 letters, digits, '-', '_' or '.'").into());
    }
    let token = ctx.open_store()?.add_agent_token(&name)?;
    println!("{token}");
    eprintln!("ws: token for agent:{name} created; it cannot be shown again");
    Ok(())
}
