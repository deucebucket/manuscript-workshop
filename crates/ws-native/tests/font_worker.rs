//! The native app's font-check worker (`ws-native --font-check-worker`): the checks plus a real
//! egui layout of the font, under the worker's limits. The audit's hostile fonts are refused;
//! mutated fonts are refused or pass, and any that pass have survived egui's own layout and
//! rasteriser in the worker, which is what the app then runs.
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use ws_api::fontguard::{FontChecker, WorkerCmd, WorkerLimits};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../ws-api/tests/fixtures/hostile-fonts");
const LIGA: &[u8] = include_bytes!("fixtures/liga-test.ttf");
/// The same limits as the app (`fontpack::NATIVE_LIMITS`).
const LIMITS: WorkerLimits = WorkerLimits { memory_bytes: 1 << 30, cpu_secs: 10, wall: Duration::from_secs(12), budget: Duration::from_secs(6) };

fn worker() -> FontChecker {
    FontChecker::new(WorkerCmd { program: env!("CARGO_BIN_EXE_ws-native").into(), args: vec!["--font-check-worker".into()] }, "native", LIMITS)
}

fn fonts() -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(FIXTURES)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "ttf"))
        .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), std::fs::read(&p).unwrap()))
        .collect();
    v.sort();
    v
}

#[test]
fn the_native_worker_refuses_the_audit_fonts_and_lays_out_the_good_ones() {
    let ck = worker();
    for (name, bytes) in fonts() {
        let t = Instant::now();
        let r = ck.check(&bytes, &AtomicBool::new(false));
        if name.starts_with("control") {
            let c = r.unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(c.glyph_span_em > 0.0);
        } else {
            let e = r.err().unwrap_or_else(|| panic!("{name} passed"));
            assert!(!e.contains("no answer"), "{name}: {e}");
        }
        assert!(t.elapsed() < Duration::from_secs(10), "{name} took {:?}", t.elapsed());
    }
    let c = ck.check(LIGA, &AtomicBool::new(false)).unwrap();
    assert_eq!(c.sfnt.as_deref(), Some(LIGA));
}

/// Mutated fonts through the native worker (checks + egui trial). The long run is
/// `cargo test -p ws-native --test font_worker -- --ignored` (`WS_FONT_FUZZ=N` cases).
#[test]
fn mutated_fonts_never_take_the_native_worker_past_its_limits() {
    fuzz(60);
}

#[test]
#[ignore]
fn mutated_fonts_never_take_the_native_worker_past_its_limits_long() {
    fuzz(std::env::var("WS_FONT_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(3_000));
}

fn fuzz(cases: usize) {
    let ck = worker();
    let mut seeds: Vec<Vec<u8>> = vec![LIGA.to_vec()];
    seeds.extend(fonts().into_iter().map(|(_, b)| b));
    // more seeds (real fonts of up to 4 MB) from a folder: WS_FONT_FUZZ_SEEDS=/usr/share/fonts/...
    if let Ok(dir) = std::env::var("WS_FONT_FUZZ_SEEDS") {
        for e in walk(std::path::Path::new(&dir)) {
            if let Ok(b) = std::fs::read(&e) {
                if b.len() <= 4 << 20 {
                    seeds.push(b);
                }
            }
        }
    }
    let mut x: u64 = 0x2545_f491_4f6c_dd1d;
    let mut r = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let (mut passed, mut refused) = (0, 0);
    for i in 0..cases {
        let mut b = seeds[i % seeds.len()].clone();
        for _ in 0..1 + r() % 8 {
            let j = (r() as usize) % (b.len() - 1);
            if r() % 2 == 0 {
                b[j] = r() as u8;
            } else {
                let v: u16 = [0, 1, 0x7fff, 0x8000, 0xffff, 16, 30000][(r() % 7) as usize];
                b[j..j + 2].copy_from_slice(&v.to_be_bytes());
            }
        }
        let t = Instant::now();
        match ck.check(&b, &AtomicBool::new(false)) {
            Ok(_) => passed += 1,
            Err(e) => {
                assert!(!e.contains("no answer"), "case {i}: {e}");
                refused += 1;
            }
        }
        assert!(t.elapsed() < LIMITS.wall + Duration::from_secs(2), "case {i}: {:?}", t.elapsed());
    }
    eprintln!("{cases} mutated fonts through the native worker: {passed} passed (laid out in egui), {refused} refused");
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else if p.extension().is_some_and(|x| x == "ttf" || x == "otf") {
            out.push(p);
        }
    }
    out.sort();
    out
}
