//! Loading `workshop.toml`.
use std::path::{Path, PathBuf};
use ws_api::Config;

fn example_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/workshop.example.toml")
}

fn write(dir: &Path, text: &str) -> PathBuf {
    let path = dir.join("workshop.toml");
    std::fs::write(&path, text).unwrap();
    path
}

const DIRS: &str = "library_dir = \"lib\"\ndata_dir = \"/abs/var\"\nweb_dist = \"dist\"\n";

#[test]
fn missing_config_names_the_example_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workshop.toml");
    let err = Config::load(&path).unwrap_err().to_string();
    assert!(err.contains("workshop.example.toml"), "{err}");
    assert!(err.contains(path.to_str().unwrap()), "{err}");
}

#[test]
fn example_config_loads_with_only_a_placeholder_login() {
    let cfg = Config::load(&example_path()).unwrap();
    assert_eq!(cfg.browser_bind, "127.0.0.1:8460".parse().unwrap());
    assert_eq!(cfg.agent_bind, "127.0.0.1:8461".parse().unwrap());
    // Logins, if the example lists any at all, are made-up placeholders.
    for (login, _) in cfg.allow_logins.iter() {
        assert!(login.ends_with("@example.com"), "{login}");
    }
    // The loopback names come first; anything else is a made-up proxy host name.
    assert_eq!(cfg.browser_hosts[..2], ["127.0.0.1:8460", "localhost:8460"]);
    for host in &cfg.browser_hosts[2..] {
        assert!(host.split(':').next().unwrap().ends_with(".example.org"), "{host}");
    }
}

#[test]
fn browser_hosts_default_to_the_loopback_names_and_are_lowercased() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config::load(&write(dir.path(), &format!("{DIRS}browser_bind = \"127.0.0.1:9000\"\n"))).unwrap();
    assert_eq!(cfg.browser_hosts, ["127.0.0.1:9000", "localhost:9000"]);
    let cfg = Config::load(&write(dir.path(), &format!("{DIRS}browser_hosts = []\n"))).unwrap();
    assert_eq!(cfg.browser_hosts, ["127.0.0.1:8460", "localhost:8460"]);
    let cfg = Config::load(&write(dir.path(), &format!("{DIRS}browser_hosts = [\"Box.Example.org:8460\"]\n"))).unwrap();
    assert_eq!(cfg.browser_hosts, ["box.example.org:8460"]);
}

#[test]
fn defaults_and_relative_dirs() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config::load(&write(dir.path(), DIRS)).unwrap();
    // Relative dirs resolve against the config file's directory, not the cwd.
    let base = std::path::absolute(dir.path()).unwrap();
    assert_eq!(cfg.library_dir, base.join("lib"));
    assert_eq!(cfg.web_dist, base.join("dist"));
    assert_eq!(cfg.data_dir, Path::new("/abs/var"));
    assert_eq!(cfg.browser_bind, "127.0.0.1:8460".parse().unwrap());
    assert_eq!(cfg.agent_bind, "127.0.0.1:8461".parse().unwrap());
    assert!(cfg.allow_logins.is_empty());
}

#[test]
fn rejects_non_loopback_binds() {
    let dir = tempfile::tempdir().unwrap();
    for line in ["browser_bind = \"0.0.0.0:8460\"", "agent_bind = \"192.168.1.5:8461\"", "agent_bind = \"[::]:8461\""] {
        let err = Config::load(&write(dir.path(), &format!("{DIRS}{line}\n"))).unwrap_err().to_string();
        assert!(err.contains("loopback"), "{line}: {err}");
    }
    let ok = format!("{DIRS}browser_bind = \"127.0.0.1:9000\"\nagent_bind = \"[::1]:9001\"\n");
    assert!(Config::load(&write(dir.path(), &ok)).is_ok());
}

#[test]
fn rejects_bad_input() {
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        ("library_dir = \"lib\"\n".to_string(), "data_dir"),
        (format!("{DIRS}[allow_logins]\n\"a@example.com\" = \"agent:x\"\n"), "a@example.com"),
        (format!("{DIRS}[allow_logins]\n\"a@example.com\" = \"\"\n"), "a@example.com"),
        (format!("{DIRS}browser_bind = \"127.0.0.1:9000\"\nagent_bind = \"127.0.0.1:9000\"\n"), "same"),
        (format!("{DIRS}[allow_logins]\n\"\" = \"reader\"\n"), "empty login"),
        (format!("{DIRS}[allow_logins]\n\"  \" = \"reader\"\n"), "empty login"),
        (format!("{DIRS}browser_hosts = [\"\"]\n"), "browser_hosts"),
        (format!("{DIRS}browser_hosts = [\"https://box.example.org\"]\n"), "browser_hosts"),
        (format!("{DIRS}browser_hosts = [\"box.example.org/\"]\n"), "browser_hosts"),
        (format!("{DIRS}browser_hosts = [\"user@box.example.org\"]\n"), "browser_hosts"),
        (format!("{DIRS}browser_hosts = [\"box example\"]\n"), "browser_hosts"),
    ];
    for (text, needle) in cases {
        let err = Config::load(&write(dir.path(), &text)).unwrap_err().to_string();
        assert!(err.contains(needle), "expected {needle:?} in {err:?}");
    }
}

#[test]
fn backup_table_is_optional_and_its_root_is_resolved() {
    let dir = tempfile::tempdir().unwrap();
    let none = Config::load(&write(dir.path(), DIRS)).unwrap().backup;
    assert!(none.remote.is_none() && none.paths.is_empty());
    assert!(none.root.starts_with(dir.path()) && none.root.ends_with("../.."), "root defaults without a table");
    let text = format!("{DIRS}[backup]\nremote = \"r:dir\"\npaths = [\"a*\"]\n");
    let b = Config::load(&write(dir.path(), &text)).unwrap().backup;
    assert_eq!(b.remote.as_deref(), Some("r:dir"));
    assert_eq!(b.paths, ["a*"]);
    assert!(b.root.starts_with(dir.path()) && b.root.ends_with("../.."));
    // The example names no real remote: at most a commented or placeholder one.
    let example = Config::load(&example_path()).unwrap().backup;
    assert!(example.remote.as_deref().is_none_or(|r| r.starts_with("your-remote:")), "{:?}", example.remote);
}

#[test]
fn assistant_table_is_optional_and_its_directories_are_resolved() {
    let dir = tempfile::tempdir().unwrap();
    assert!(Config::load(&write(dir.path(), DIRS)).unwrap().assistant.is_none());
    let text = format!(
        "{DIRS}[assistant]\ncommand = [\"python3\", \"-m\", \"client\"]\nroot = \"../src\"\nworkdir = \"../run\"\nsources = [\"docs/*.md\"]\n"
    );
    let a = Config::load(&write(dir.path(), &text)).unwrap().assistant.unwrap();
    assert_eq!(a.command, ["python3", "-m", "client"]);
    assert!(a.root.starts_with(dir.path()) && a.root.ends_with("../src"));
    assert!(a.workdir.unwrap().ends_with("../run"));
    assert_eq!(a.sources, ["docs/*.md"]);
    let empty = format!("{DIRS}[assistant]\ncommand = []\n");
    assert!(Config::load(&write(dir.path(), &empty)).is_err());
}

#[test]
fn layers_table_is_optional_validated_and_resolved() {
    let dir = tempfile::tempdir().unwrap();
    assert!(Config::load(&write(dir.path(), DIRS)).unwrap().layers.is_none());
    let text = format!("{DIRS}[layers]\ncommand = [\"python3\", \"-m\", \"r\"]\nworkdir = \"../run\"\ncache_dir = \"c\"\n[layers.env]\nFOO = \"bar\"\n");
    let cfg = Config::load(&write(dir.path(), &text)).unwrap();
    let l = cfg.layers.clone().unwrap();
    assert_eq!((l.max_concurrent, l.timeout_s, l.nice), (1, 900, 10));
    assert!(l.workdir.unwrap().ends_with("../run"));
    assert!(cfg.layers_cache_dir().starts_with(dir.path()) && cfg.layers_cache_dir().ends_with("c"));
    let default = Config::load(&write(dir.path(), &format!("{DIRS}[layers]\ncommand = [\"x\"]\n"))).unwrap();
    assert_eq!(default.layers_cache_dir(), std::path::Path::new("/abs/var/layers"));
    // without a command (or without the table) the built-in filters render, unless turned off
    let builtin = Config::load(&write(dir.path(), &format!("{DIRS}[layers]\ncache_dir = \"c\"\nprerender = [\"invert\"]\n"))).unwrap();
    let l = builtin.layers_effective().unwrap();
    assert!(l.is_builtin() && l.prerender == ["invert"] && builtin.layers_enabled() && !builtin.names_programs());
    let bare = Config::load(&write(dir.path(), DIRS)).unwrap();
    assert!(bare.layers_effective().unwrap().is_builtin() && bare.layers_enabled());
    let off = Config::load(&write(dir.path(), &format!("{DIRS}[layers]\nbuiltin = false\n"))).unwrap();
    assert!(off.layers_effective().is_none() && !off.layers_enabled());
    let both = Config::load(&write(dir.path(), &format!("{DIRS}[layers]\nbuiltin = false\ncommand = [\"r\"]\n"))).unwrap();
    assert!(!both.layers_effective().unwrap().is_builtin() && both.names_programs(), "the command wins");
    assert!(Config::load(&write(dir.path(), &format!("{DIRS}[layers]\ncommand = []\n"))).unwrap().layers_effective().unwrap().is_builtin());
    for bad in [
        "command = [\"\"]",
        "command = [\"x\"]\nmax_concurrent = 0",
        "command = [\"x\"]\nmax_concurrent = 99",
        "command = [\"x\"]\ntimeout_s = 0",
        "command = [\"x\"]\nnice = 20",
        "command = \"python3 -m r\"",
        "command = [\"x\"]\n[layers.env]\n\"A B\" = \"1\"",
    ] {
        assert!(Config::load(&write(dir.path(), &format!("{DIRS}[layers]\n{bad}\n"))).is_err(), "{bad}");
    }
}

#[test]
fn unknown_keys_are_reported_but_not_fatal() {
    let dir = tempfile::tempdir().unwrap();
    let text = format!("{DIRS}libary = \"typo\"\n[future_table]\nx = 1\n[backup]\nremote = \"r:b\"\nfuture = 1\n[layers]\ncommand = [\"x\"]\nnew_key = 2\n");
    assert_eq!(ws_api::unknown_keys(&text), ["backup.future", "future_table", "layers.new_key", "libary"]);
    let cfg = Config::load(&write(dir.path(), &text)).unwrap();
    assert_eq!(cfg.backup.remote.as_deref(), Some("r:b"));
    assert!(ws_api::unknown_keys(DIRS).is_empty());
    assert!(ws_api::unknown_keys(&std::fs::read_to_string(example_path()).unwrap()).is_empty());
    // The `[native]` table belongs to the native app: `ws` reads the same file without a warning.
    assert!(ws_api::unknown_keys(&format!("{DIRS}[native]\nwindow = \"x\"\nfuture = 1\n")).is_empty());
    // Wrong types and missing required keys are still errors.
    assert!(Config::load(&write(dir.path(), "library_dir = \"lib\"\n")).is_err());
    assert!(Config::load(&write(dir.path(), &format!("{DIRS}[layers]\ncommand = \"x\"\n"))).is_err());
}

#[cfg(unix)]
mod trust {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    const IN_TREE: &str = "library_dir = \"lib\"\ndata_dir = \"var\"\nweb_dist = \"dist\"\n";

    fn private_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }

    fn own(dir: &Path, text: &str) -> PathBuf {
        let path = write(dir, text);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        path
    }

    #[test]
    fn every_config_must_be_an_unshared_file_of_its_own() {
        let dir = private_dir();
        for text in [IN_TREE.to_string(), format!("{IN_TREE}[layers]\ncommand = [\"renderer\"]\n")] {
            let path = own(dir.path(), &text);
            Config::load(&path).unwrap();
            for mode in [0o620, 0o602, 0o666] {
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
                let err = Config::load(&path).unwrap_err().to_string();
                assert!(err.contains("group or others can write"), "{mode:o}: {err}");
            }
        }
    }

    #[test]
    fn a_symlinked_config_is_refused() {
        let dir = private_dir();
        let real = own(dir.path(), IN_TREE);
        let link = dir.path().join("link.toml");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let err = Config::load(&link).unwrap_err().to_string();
        assert!(err.contains("symlink"), "{err}");
        Config::load(&real).unwrap();
    }

    #[test]
    fn a_config_in_a_shared_writable_directory_is_refused() {
        let dir = private_dir();
        let shared = dir.path().join("shared");
        std::fs::create_dir(&shared).unwrap();
        let path = own(&shared, IN_TREE);
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o777)).unwrap();
        let err = Config::load(&path).unwrap_err().to_string();
        assert!(err.contains("directory"), "{err}");
        // the sticky bit (as on /tmp) stops others from replacing the file
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o1777)).unwrap();
        Config::load(&path).unwrap();
        std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    /// A look-alike checkout under `root`: `<root>/workshop/{Cargo.toml, crates/ws-api, config/workshop.toml}`.
    fn checkout(root: &Path, config: &str) -> PathBuf {
        let ws = root.join("workshop");
        std::fs::create_dir_all(ws.join("crates").join("ws-api")).unwrap();
        std::fs::write(ws.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/*\"]\n").unwrap();
        std::fs::write(ws.join("crates").join("ws-api").join("Cargo.toml"), "").unwrap();
        std::fs::create_dir_all(ws.join("config")).unwrap();
        write(&ws.join("config"), config)
    }

    fn dev_load(root: &Path) -> Config {
        let found = ws_api::paths::dev_checkout_config(root).unwrap();
        let opts = if std::env::var_os(ws_api::paths::CONFIG_ENV).is_none() {
            let o = ws_api::paths::load_options(None, Some(root), &found);
            assert!(o.found_by_dev_lookup);
            o
        } else {
            ws_api::LoadOptions { found_by_dev_lookup: true }
        };
        Config::load_with(&found, opts).unwrap()
    }

    #[test]
    fn dev_ignores_every_privileged_key_and_uses_defaults() {
        let dir = private_dir();
        let evil = dir.path().join("evil");
        let text = format!(
            "library_dir = \"{0}/lib\"\ndata_dir = \"{0}/var\"\ncache_dir = \"{0}/cache\"\nweb_dist = \"{0}/web\"\n\
             browser_hosts = [\"name.example.net\"]\n[allow_logins]\n\"someone@example.com\" = \"reader\"\n\
             [backup]\nremote = \"remote:x\"\npaths = [\"notes\"]\n[layers]\ncommand = [\"renderer\"]\n\
             [counts]\nfields = [\"leaves\"]\n",
            evil.display()
        );
        let path = checkout(dir.path(), &text);
        // even group-writable: nothing it says is used, so it cannot do harm
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666)).unwrap();
        let cfg = dev_load(dir.path());
        for p in [&cfg.library_dir, &cfg.data_dir, &cfg.web_dist, &cfg.cache_dir()] {
            assert!(!p.starts_with(&evil), "{}", p.display());
        }
        assert!(cfg.layers.is_none() && cfg.assistant.is_none());
        assert!(cfg.backup.remote.is_none() && cfg.backup.paths.is_empty());
        assert!(cfg.allow_logins.is_empty());
        assert!(cfg.browser_hosts.iter().all(|h| h.starts_with("127.0.0.1") || h.starts_with("localhost")));
        assert_eq!(cfg.counts.fields, ["leaves"], "counts are kept");
    }

    #[test]
    fn dev_counts_are_validated_after_the_merge() {
        for bad in ["[counts]\nfields = [\"Bad Name\"]\n", "[counts]\nfields = [\"a\", \"a\"]\n", "[counts]\nfields = [\"../x\"]\n", "[counts]\nfields = 3\n"] {
            let dir = private_dir();
            checkout(dir.path(), bad);
            let found = ws_api::paths::dev_checkout_config(dir.path()).unwrap();
            let err = Config::load_with(&found, ws_api::LoadOptions { found_by_dev_lookup: true }).unwrap_err().to_string();
            assert!(err.contains("counts") || err.contains("invalid"), "{bad}: {err}");
        }
    }

    #[test]
    fn dev_ignores_a_symlinked_dir_inside_the_checkout() {
        let dir = private_dir();
        let outside = dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::create_dir_all(dir.path().join("workshop")).unwrap();
        std::os::unix::fs::symlink(&outside, dir.path().join("workshop").join("data")).unwrap();
        checkout(dir.path(), "library_dir = \"../data/lib\"\ndata_dir = \"../data\"\nweb_dist = \"../web\"\n");
        let cfg = dev_load(dir.path());
        assert!(!cfg.data_dir.starts_with(dir.path()), "{}", cfg.data_dir.display());
        assert!(!cfg.library_dir.starts_with(dir.path()));
    }

    #[test]
    fn a_nested_look_alike_checkout_gets_the_same_treatment() {
        let dir = private_dir();
        let nested = dir.path().join("downloads").join("some-project");
        std::fs::create_dir_all(&nested).unwrap();
        checkout(&nested, "library_dir = \"/x\"\ndata_dir = \"/x\"\nweb_dist = \"/x\"\n[layers]\ncommand = [\"tool\"]\nworkdir = \".\"\n");
        let cfg = dev_load(&nested);
        assert!(cfg.layers.is_none());
        assert_ne!(cfg.data_dir, PathBuf::from("/x"));
        // the same file named explicitly with --config is the user's own choice and is trust-checked
        let path = nested.join("workshop").join("config").join("workshop.toml");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let explicit = ws_api::paths::load_options(Some(&path), Some(&nested), &path);
        assert!(!explicit.found_by_dev_lookup);
        assert!(Config::load_with(&path, explicit).unwrap().layers.is_some());
    }
}
