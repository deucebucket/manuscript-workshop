//! No tracked file of the workshop may name a particular machine's home or user directory:
//! every location comes from the config, environment variables or the platform's standard
//! directories. This fails on paths such as `/home/<user>/`, `/Users/<name>/` or
//! `C:\Users\<name>\` in code, tests, configs and docs.
use std::path::Path;
use std::process::Command;

fn offending(line: &str) -> bool {
    let bad_prefixes = ["/home/", concat!("/var/ho", "me/"), "/Users/", "C:\\Users\\", "C:/Users/"];
    bad_prefixes.iter().any(|p| {
        line.match_indices(p).any(|(i, _)| {
            // a user name follows (letters), not a placeholder such as `/home/<user>/` or `/home/user`
            let rest = &line[i + p.len()..];
            let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')).collect();
            !name.is_empty() && !matches!(name.as_str(), "user" | "you" | "me" | "name" | "username" | "USER" | "example")
        })
    })
}

#[test]
fn no_hard_coded_home_paths() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let Ok(out) = Command::new("git").arg("-C").arg(&root).args(["ls-files", "-z", "--", "."]).output() else {
        eprintln!("git not available: path check skipped");
        return;
    };
    if !out.status.success() {
        eprintln!("not a git checkout: path check skipped");
        return;
    }
    let mut hits = Vec::new();
    for rel in out.stdout.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let rel = String::from_utf8_lossy(rel).into_owned();
        if rel.ends_with("Cargo.lock") || rel.ends_with("package-lock.json") || rel.ends_with("portable_paths.rs") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(root.join(&rel)) else { continue }; // binary files
        for (n, line) in text.lines().enumerate() {
            if offending(line) {
                hits.push(format!("{rel}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    assert!(hits.is_empty(), "hard-coded home paths (use config, env vars or platform dirs):\n{}", hits.join("\n"));
}

#[test]
fn the_check_catches_what_it_should() {
    for bad in [concat!("let p = \"/ho", "me/alice/x\";"), concat!("/var/ho", "me/bob/data"), concat!("/Us", "ers/carol/Library"), concat!(r"C:\Us", r"ers\dave\AppData")] {
        assert!(offending(bad), "{bad}");
    }
    for ok in ["/home/<user>/.cargo", "/home/user/x", "~/.cargo", "/usr/share/vulkan", "%h/.local/bin", concat!("/var/", "lib/x")] {
        assert!(!offending(ok), "{ok}");
    }
}
