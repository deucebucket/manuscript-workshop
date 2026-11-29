//! Property tests of the font check (proptest): for any mutation of a real font, the check
//! never panics, ends within its time budget, and what it passes is within the limits the native
//! app relies on; through the worker process, every mutation gets an answer within the
//! wall-clock limit. More cases: `PROPTEST_CASES=5000 cargo test -p ws-api --test font_proptest`.
use proptest::prelude::*;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use ws_api::fontcheck::{check_here, Budget, MAX_EXTENT_EM};
use ws_api::fontguard::{FontChecker, WorkerCmd, WorkerLimits};

const LIGA: &[u8] = include_bytes!("../../ws-native/tests/fixtures/liga-test.ttf");
const CONTROL: &[u8] = include_bytes!("fixtures/hostile-fonts/control.ttf");
const FREEZE: &[u8] = include_bytes!("fixtures/hostile-fonts/m2_freeze.ttf");
const WIDE: &[u8] = include_bytes!("fixtures/hostile-fonts/wide_gsub_only.ttf");

/// `PROPTEST_CASES` when set, else `n`.
fn cases(n: u32) -> u32 {
    std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(n)
}

/// A seed font and a list of edits: (position, byte) overwrites, 16-bit extremes, and a cut.
fn mutated() -> impl Strategy<Value = Vec<u8>> {
    (0usize..4, prop::collection::vec((any::<u32>(), any::<u8>(), any::<bool>()), 1..24), prop::option::of(any::<u32>())).prop_map(|(seed, edits, cut)| {
        let mut b = [LIGA, CONTROL, FREEZE, WIDE][seed].to_vec();
        for (pos, v, wide) in edits {
            let i = pos as usize % (b.len() - 1);
            if wide {
                let x = [0u16, 1, 16, 0x7fff, 0x8000, 0xffff][v as usize % 6];
                b[i..i + 2].copy_from_slice(&x.to_be_bytes());
            } else {
                b[i] = v;
            }
        }
        if let Some(c) = cut {
            b.truncate((c as usize % b.len()).max(4));
        }
        b
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(256), ..ProptestConfig::default() })]

    #[test]
    fn the_check_never_panics_and_keeps_its_budget(b in mutated()) {
        let t = Instant::now();
        let r = check_here(&b, Budget::new(Duration::from_secs(2)));
        // the budget is tested while drawing, so it is kept to within one glyph's work
        prop_assert!(t.elapsed() < Duration::from_secs(4), "took {:?}", t.elapsed());
        if let Ok(c) = r {
            prop_assert!(c.glyph_span_em <= 2.0 * MAX_EXTENT_EM, "span {}", c.glyph_span_em);
            prop_assert!(c.glyph_span_em.is_finite());
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(48), ..ProptestConfig::default() })]

    #[test]
    fn the_worker_always_answers_in_time(b in mutated()) {
        let ck = FontChecker::new(WorkerCmd { program: env!("CARGO_BIN_EXE_ws-font-worker").into(), args: vec![] }, "core", WorkerLimits::CORE);
        let t = Instant::now();
        if let Err(e) = ck.check(&b, &AtomicBool::new(false)) {
            prop_assert!(!e.contains("no answer"), "{}", e);
        }
        prop_assert!(t.elapsed() < WorkerLimits::CORE.wall + Duration::from_secs(2));
    }
}
