use ws_addon::Manifest;

fn base(extra: &str) -> String {
    format!("id = \"a-1\"\nname = \"A\"\nversion = \"0.1.0\"\napi = 0\n{extra}")
}

#[test]
fn good_manifest() {
    let m = Manifest::parse(&base("entry = \"a.wasm\"\n[permissions]\nread = [\"pages\", \"records:addon.a-1\"]\nwrite = [\"counts\"]\nui = [\"panel\"]\n[settings]\nfields = [\"x\"]\n")).unwrap();
    assert_eq!(m.granted(), vec!["read:pages", "read:records:addon.a-1", "write:counts", "ui:panel"]);
    assert_eq!(m.settings_json(Some(&serde_json::json!({"fields": ["y"]})))["fields"][0], "y");
    assert_eq!(m.settings_json(None)["fields"][0], "x");
}

#[test]
fn refused() {
    for (extra, why) in [
        ("[permissions]\nread = [\"secrets\"]\n", "unknown permission"),
        ("[permissions]\nread = [\"records:addon.other\"]\n", "other add-on's records"),
        ("[permissions]\nui = [\"records:addon.a-1\"]\n", "records are not ui"),
        ("entry = \"sub/a.wasm\"\n", "slash"),
        ("entry = \"..\"\n", "dotfile"),
    ] {
        assert!(Manifest::parse(&base(extra)).is_err(), "{why}");
    }
    assert!(Manifest::parse(&base("").replace("api = 0", "api = 1")).is_err(), "wrong api");
    for id in ["", "Bad", "has_underscore", &"a".repeat(41)] {
        assert!(Manifest::parse(&base("").replace("a-1", id)).is_err(), "id {id:?}");
    }
    assert!(Manifest::parse("not toml [").is_err());
}
