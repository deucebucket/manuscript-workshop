//! The listing cache re-reads an add-on only when its manifest or wasm changed.
use ws_addon::CandidateCache;

const TOML: &str = "id = \"tally\"\nname = \"Tally\"\nversion = \"1\"\napi = 0\nentry = \"a.wasm\"\n";

#[test]
fn listing_hashes_again_only_after_a_change() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("tally");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("addon.toml"), TOML).unwrap();
    std::fs::write(dir.join("a.wasm"), b"\0asm one").unwrap();
    let cache = CandidateCache::new();
    let first = cache.scan(root.path());
    let sha1 = first[0].1.as_ref().unwrap().sha256.clone();
    for _ in 0..5 {
        assert_eq!(cache.scan(root.path())[0].1.as_ref().unwrap().sha256, sha1);
    }
    assert_eq!(cache.full_reads(), 1, "unchanged files are not hashed again");

    // A different wasm (other size) is noticed.
    std::fs::write(dir.join("a.wasm"), b"\0asm two, longer").unwrap();
    let sha2 = cache.scan(root.path())[0].1.as_ref().unwrap().sha256.clone();
    assert_ne!(sha1, sha2);
    assert_eq!(cache.full_reads(), 2);

    // A manifest that becomes invalid is reported, and a removed add-on disappears.
    std::fs::write(dir.join("addon.toml"), "id = 3").unwrap();
    assert!(cache.scan(root.path())[0].1.is_err());
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(cache.scan(root.path()).is_empty());
}
