//! Font checks in a separate process. A font is checked by a worker process (the same program
//! started as `ws font-check-worker`, or `ws-native --font-check-worker`) that runs the checks of
//! [`crate::fontcheck`] under hard operating-system limits and writes one verdict line:
//!
//! * memory: the address space and data segment are capped ([`WorkerLimits::memory_bytes`]), so
//!   a font that makes a parser or rasteriser ask for gigabytes ends the worker, not the app;
//! * CPU time ([`WorkerLimits::cpu_secs`], `RLIMIT_CPU`) and wall-clock time
//!   ([`WorkerLimits::wall`]): the parent kills a worker that has not answered in time;
//! * no core dumps and no file writes (`RLIMIT_CORE`, `RLIMIT_FSIZE` 0); an empty environment.
//!
//! The parent only reads the verdict (at most 64 kB of output); a worker that crashed, ran out of
//! memory or time, or wrote nonsense means the font is refused. A check can be cancelled (the
//! server cancels when the client goes away; the native app has a Cancel button): the worker is
//! killed at once. Verdicts are cached by the font's SHA-256 and [`fontcheck::CHECK_VERSION`], in
//! memory and on disk, so each font is checked once.
//!
//! Outside Unix the memory and CPU limits are not set; the wall-clock limit and the checker's own
//! budgets still apply.
use crate::fontcheck::{self, Budget, Checked, Kind};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The `ws` subcommand that runs a worker (hidden from `ws --help`).
pub const CORE_WORKER_ARG: &str = "font-check-worker";
/// The environment variable that passes the limits to a worker.
const LIMITS_ENV: &str = "WS_FONT_WORKER_LIMITS";
/// The most a worker may write.
const MAX_OUTPUT: u64 = 64 * 1024;

/// The limits a worker runs under.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkerLimits {
    /// Address space and data segment (`RLIMIT_AS`, `RLIMIT_DATA`).
    pub memory_bytes: u64,
    /// CPU seconds (`RLIMIT_CPU`; the hard limit is one second more).
    pub cpu_secs: u64,
    /// How long the parent waits before it kills the worker.
    pub wall: Duration,
    /// The checker's own time budget inside the worker.
    pub budget: Duration,
}

impl WorkerLimits {
    /// The server's and the CLI's worker: the checks of [`crate::fontcheck`].
    pub const CORE: WorkerLimits = WorkerLimits { memory_bytes: 512 << 20, cpu_secs: 6, wall: Duration::from_secs(8), budget: fontcheck::DEFAULT_BUDGET };

    fn to_env(self) -> String {
        format!("{} {} {}", self.memory_bytes, self.cpu_secs, self.budget.as_millis())
    }
    fn from_env() -> WorkerLimits {
        let v: Vec<u64> = std::env::var(LIMITS_ENV).unwrap_or_default().split_whitespace().filter_map(|x| x.parse().ok()).collect();
        let d = WorkerLimits::CORE;
        match v[..] {
            // never looser than twice the defaults, whatever the variable says
            [m, c, b] => WorkerLimits {
                memory_bytes: m.clamp(64 << 20, 2 * (1 << 30)),
                cpu_secs: c.clamp(1, 30),
                wall: d.wall,
                budget: Duration::from_millis(b.clamp(100, 30_000)),
            },
            _ => d,
        }
    }
}

/// A worker's answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    /// [`fontcheck::CHECK_VERSION`] of the worker that answered.
    pub version: u32,
    pub ok: bool,
    /// Why the font was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    #[serde(default)]
    pub glyphs: u16,
    #[serde(default)]
    pub mapped_chars: usize,
    #[serde(default)]
    pub glyph_span_em: f32,
}

impl Verdict {
    fn refused(reason: impl Into<String>) -> Verdict {
        Verdict { version: fontcheck::CHECK_VERSION, ok: false, reason: Some(reason.into()), kind: None, glyphs: 0, mapped_chars: 0, glyph_span_em: 0.0 }
    }
    fn of(r: &Result<Checked, String>) -> Verdict {
        match r {
            Ok(c) => Verdict { version: fontcheck::CHECK_VERSION, ok: true, reason: None, kind: Some(c.kind), glyphs: c.glyphs, mapped_chars: c.mapped_chars, glyph_span_em: c.glyph_span_em },
            Err(e) => Verdict::refused(e.clone()),
        }
    }
}

/// The program started as a worker, and its arguments.
#[derive(Debug, Clone)]
pub struct WorkerCmd {
    pub program: PathBuf,
    pub args: Vec<String>,
}

impl WorkerCmd {
    /// The running program itself with these arguments (`ws font-check-worker`).
    pub fn this_program(args: &[&str]) -> WorkerCmd {
        let program = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("ws"));
        WorkerCmd { program, args: args.iter().map(|s| s.to_string()).collect() }
    }
}

/// Runs font checks in workers and caches their verdicts.
pub struct FontChecker {
    worker: WorkerCmd,
    /// Names the kind of worker in cache entries (`core`, `native`): their checks differ.
    flavor: &'static str,
    limits: WorkerLimits,
    cache_dir: Option<PathBuf>,
    memory: Mutex<HashMap<String, Verdict>>,
}

impl std::fmt::Debug for FontChecker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FontChecker").field("worker", &self.worker).field("flavor", &self.flavor).field("limits", &self.limits).finish()
    }
}

impl FontChecker {
    pub fn new(worker: WorkerCmd, flavor: &'static str, limits: WorkerLimits) -> FontChecker {
        FontChecker { worker, flavor, limits, cache_dir: None, memory: Mutex::new(HashMap::new()) }
    }

    /// The `ws` program's own worker (`ws font-check-worker`), as the server and the CLI use it.
    pub fn core() -> FontChecker {
        FontChecker::new(WorkerCmd::this_program(&[CORE_WORKER_ARG]), "core", WorkerLimits::CORE)
    }

    /// Keep verdicts in `dir` as well as in memory.
    pub fn with_cache_dir(mut self, dir: PathBuf) -> FontChecker {
        self.cache_dir = Some(dir);
        self
    }

    pub fn limits(&self) -> WorkerLimits {
        self.limits
    }

    /// Check a font in a worker, or take the cached verdict. Blocks until the worker answered, was
    /// killed at its time limit, or `cancel` was set (then the worker is killed at once). The
    /// plain TTF/OTF bytes of a font that passed are returned (WOFF unpacked by the bounded
    /// unpacker of [`fontcheck::woff_to_sfnt`]; no font engine runs in this process).
    pub fn check(&self, bytes: &[u8], cancel: &AtomicBool) -> Result<Checked, String> {
        if bytes.len() > fontcheck::MAX_SFNT_BYTES {
            return Err(format!("the font is larger than {} MB", fontcheck::MAX_SFNT_BYTES >> 20));
        }
        Kind::sniff(bytes).ok_or("not a TTF, OTF, WOFF or WOFF2 font")?;
        let sha = sha256_hex(bytes);
        let v = match self.cached(&sha) {
            Some(v) => v,
            None => {
                let v = self.run(bytes, cancel)?;
                self.remember(&sha, &v);
                v
            }
        };
        checked_from(&v, bytes)
    }

    /// The cached verdict of a font, if there is one (no worker is started).
    pub fn cached_verdict(&self, bytes: &[u8]) -> Option<Verdict> {
        self.cached(&sha256_hex(bytes))
    }

    fn cache_file(&self, sha: &str) -> Option<PathBuf> {
        self.cache_dir.as_ref().map(|d| d.join(format!("{sha}-{}-v{}.json", self.flavor, fontcheck::CHECK_VERSION)))
    }

    fn cached(&self, sha: &str) -> Option<Verdict> {
        if let Some(v) = self.memory.lock().ok()?.get(sha) {
            return Some(v.clone());
        }
        let path = self.cache_file(sha)?;
        let mut text = String::new();
        std::fs::File::open(path).ok()?.take(4096).read_to_string(&mut text).ok()?;
        let v: Verdict = serde_json::from_str(&text).ok()?;
        (v.version == fontcheck::CHECK_VERSION).then(|| {
            if let Ok(mut m) = self.memory.lock() {
                m.insert(sha.to_string(), v.clone());
            }
            v
        })
    }

    fn remember(&self, sha: &str, v: &Verdict) {
        if let Ok(mut m) = self.memory.lock() {
            if m.len() > 4096 {
                m.clear();
            }
            m.insert(sha.to_string(), v.clone());
        }
        if let (Some(path), Ok(text)) = (self.cache_file(sha), serde_json::to_string(v)) {
            let _ = write_atomic(&path, text.as_bytes());
        }
    }

    /// Run one worker. A verdict (also a refusal for a worker that crashed or hit its memory or
    /// CPU limit) is cached; a wall-clock timeout, a cancel or a worker that could not run is an
    /// error and is not.
    fn run(&self, bytes: &[u8], cancel: &AtomicBool) -> Result<Verdict, String> {
        let mut cmd = Command::new(&self.worker.program);
        cmd.args(&self.worker.args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(unix)]
        cmd.env_clear();
        cmd.env(LIMITS_ENV, self.limits.to_env());
        let mut child = cmd.spawn().map_err(|e| format!("cannot start the font check: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("cannot start the font check (no input)")?;
        let stdout = child.stdout.take().ok_or("cannot start the font check (no output)")?;
        let data = bytes.to_vec();
        let writer = std::thread::spawn(move || {
            let _ = stdin.write_all(&data);
        });
        let reader = std::thread::spawn(move || {
            let mut out = Vec::new();
            let _ = stdout.take(MAX_OUTPUT).read_to_end(&mut out);
            out
        });
        let started = Instant::now();
        let mut stopped: Option<&str> = None;
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break Some(s),
                Ok(None) => {}
                Err(_) => break None,
            }
            if cancel.load(Ordering::Relaxed) {
                stopped = Some("cancel");
            } else if started.elapsed() > self.limits.wall {
                stopped = Some("time");
            }
            if stopped.is_some() {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(if started.elapsed() < Duration::from_millis(50) { 1 } else { 5 }));
        };
        let _ = writer.join();
        let out = reader.join().unwrap_or_default();
        match stopped {
            Some("cancel") => return Err("the font check was cancelled".into()),
            Some(_) => return Err(format!("the font took longer than {} s to check, so it is refused", self.limits.wall.as_secs())),
            None => {}
        }
        let answer = std::str::from_utf8(&out).ok().and_then(|t| t.lines().rev().find(|l| l.starts_with('{'))).and_then(|l| serde_json::from_str::<Verdict>(l).ok());
        match (answer, status) {
            (Some(v), Some(s)) if s.success() && v.version == fontcheck::CHECK_VERSION => Ok(v),
            (_, Some(s)) if stopped_by_limit(&s) => Ok(Verdict::refused(format!("the font check {}; the font is refused", describe(&s)))),
            (_, s) => Err(format!("the font check gave no answer ({}); the font is refused", s.map(|s| describe(&s)).unwrap_or_else(|| "it could not be waited for".into()))),
        }
    }
}

/// A font check that runs on a blocking thread and is cancelled when it is dropped (the server
/// drops it when the client goes away).
pub struct CancelOnDrop(pub Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Check on a blocking thread from async code; dropping the returned future kills the worker.
pub async fn check_async(checker: Arc<FontChecker>, bytes: Vec<u8>) -> Result<Checked, String> {
    let cancel = Arc::new(AtomicBool::new(false));
    let _guard = CancelOnDrop(cancel.clone());
    tokio::task::spawn_blocking(move || checker.check(&bytes, &cancel)).await.map_err(|e| format!("the font check failed: {e}"))?
}

fn checked_from(v: &Verdict, bytes: &[u8]) -> Result<Checked, String> {
    if !v.ok {
        return Err(v.reason.clone().unwrap_or_else(|| "the font is refused".into()));
    }
    let kind = Kind::sniff(bytes).ok_or("not a font")?;
    if v.kind != Some(kind) {
        return Err("the font check answered for another kind of file".into());
    }
    let sfnt = match kind {
        Kind::Ttf | Kind::Otf => Some(bytes.to_vec()),
        Kind::Woff => Some(fontcheck::woff_to_sfnt(bytes)?),
        Kind::Woff2 => None,
    };
    Ok(Checked { kind, sfnt, glyphs: v.glyphs, mapped_chars: v.mapped_chars, glyph_span_em: v.glyph_span_em, sample: Vec::new() })
}

#[cfg(unix)]
fn stopped_by_limit(s: &std::process::ExitStatus) -> bool {
    use std::os::unix::process::ExitStatusExt;
    // killed by a signal: out of CPU time (SIGXCPU, SIGKILL at the hard limit), an allocation
    // past the memory limit (SIGABRT), or a crash
    s.signal().is_some()
}
#[cfg(not(unix))]
fn stopped_by_limit(s: &std::process::ExitStatus) -> bool {
    // a Rust abort (failed allocation) or an access violation
    matches!(s.code(), Some(c) if c == 3 || c < 0)
}

fn describe(s: &std::process::ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = s.signal() {
            return match sig {
                libc::SIGXCPU | libc::SIGKILL => "ran out of time or memory".into(),
                libc::SIGABRT => "ran out of memory".into(),
                libc::SIGSEGV | libc::SIGBUS => "crashed".into(),
                n => format!("was stopped by signal {n}"),
            };
        }
    }
    match s.code() {
        Some(c) => format!("ended with status {c}"),
        None => "ended abnormally".into(),
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().ok_or_else(|| std::io::Error::other("no parent"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.tmp{}", path.file_name().and_then(|n| n.to_str()).unwrap_or("v"), std::process::id()));
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

/// Set the worker's own limits (Unix), before it reads the font.
#[cfg(unix)]
fn apply_limits(l: &WorkerLimits) {
    fn set(res: libc::__rlimit_resource_t, soft: u64, hard: u64) {
        let mut cur = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        // SAFETY: getrlimit/setrlimit only read and write the struct passed to them.
        unsafe {
            if libc::getrlimit(res, &mut cur) == 0 {
                // never ask for more than the hard limit already allows
                #[allow(clippy::unnecessary_cast)] // rlim_t is not u64 everywhere
                let hard = hard.min(cur.rlim_max as u64);
                let lim = libc::rlimit { rlim_cur: soft.min(hard) as libc::rlim_t, rlim_max: hard as libc::rlim_t };
                libc::setrlimit(res, &lim);
            }
        }
    }
    set(libc::RLIMIT_AS, l.memory_bytes, l.memory_bytes);
    set(libc::RLIMIT_DATA, l.memory_bytes, l.memory_bytes);
    set(libc::RLIMIT_CPU, l.cpu_secs, l.cpu_secs + 1);
    set(libc::RLIMIT_CORE, 0, 0);
    set(libc::RLIMIT_FSIZE, 0, 0);
}
#[cfg(not(unix))]
fn apply_limits(_: &WorkerLimits) {}

/// A check run after [`fontcheck::check_here`] passed, inside the worker.
pub type Trial = dyn Fn(&Checked, Budget) -> Result<(), String>;

/// A worker's main: set the limits, read the font from stdin, check it, then run `trial` (the
/// native app lays the font out in egui itself), and print the verdict as one JSON line. The exit
/// status is 0 whenever a verdict was written.
pub fn worker_main(trial: Option<&Trial>) -> i32 {
    let limits = WorkerLimits::from_env();
    apply_limits(&limits);
    let mut bytes = Vec::new();
    if std::io::stdin().take(fontcheck::MAX_SFNT_BYTES as u64 + 1).read_to_end(&mut bytes).is_err() {
        return 2;
    }
    let budget = Budget::new(limits.budget);
    let r = fontcheck::check_here(&bytes, budget).and_then(|c| {
        if let (Some(t), Some(_)) = (trial, c.sfnt.as_ref()) {
            t(&c, budget)?;
        }
        Ok(c)
    });
    let line = serde_json::to_string(&Verdict::of(&r)).unwrap_or_default();
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{line}").and_then(|_| out.flush()).is_err() {
        return 2;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verdicts_round_trip_and_refusals_carry_the_reason() {
        let v = Verdict::refused("bad glyph");
        let back: Verdict = serde_json::from_str(&serde_json::to_string(&v).unwrap()).unwrap();
        assert_eq!(back, v);
        assert_eq!(checked_from(&v, b"OTTO").unwrap_err(), "bad glyph");
        // an answer for another kind of file is not taken
        let ok = Verdict { ok: true, reason: None, kind: Some(Kind::Otf), ..Verdict::refused("") };
        assert!(checked_from(&ok, &[0, 1, 0, 0]).is_err());
        assert_eq!(checked_from(&ok, b"OTTO....").unwrap().sfnt.unwrap(), b"OTTO....");
    }

    #[test]
    fn limits_pass_through_the_environment_within_bounds() {
        let l = WorkerLimits { memory_bytes: 100 << 20, cpu_secs: 3, wall: Duration::from_secs(1), budget: Duration::from_millis(1500) };
        assert_eq!(l.to_env(), format!("{} 3 1500", 100u64 << 20));
    }

    #[test]
    fn a_program_that_is_not_a_worker_gets_no_cached_verdict() {
        // `true` answers nothing: the font is refused, and nothing is cached
        let dir = tempfile::tempdir().unwrap();
        let c = FontChecker::new(WorkerCmd { program: "true".into(), args: vec![] }, "test", WorkerLimits::CORE).with_cache_dir(dir.path().to_path_buf());
        let e = c.check(b"OTTO", &AtomicBool::new(false)).unwrap_err();
        assert!(e.contains("no answer"), "{e}");
        assert!(c.cached_verdict(b"OTTO").is_none());
        assert_eq!(std::fs::read_dir(dir.path()).map(|d| d.count()).unwrap_or(0), 0);
        // not a font at all: refused before any worker starts
        assert!(c.check(b"GIF89a", &AtomicBool::new(false)).unwrap_err().contains("not a TTF"));
    }

    #[cfg(unix)]
    #[test]
    fn a_worker_that_hangs_is_killed_at_the_wall_clock_limit_or_on_cancel() {
        let limits = WorkerLimits { wall: Duration::from_millis(300), ..WorkerLimits::CORE };
        let c = FontChecker::new(WorkerCmd { program: "sleep".into(), args: vec!["30".into()] }, "test", limits);
        let t = Instant::now();
        let e = c.check(b"OTTO", &AtomicBool::new(false)).unwrap_err();
        assert!(e.contains("longer than"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = Arc::new(FontChecker::new(WorkerCmd { program: "sleep".into(), args: vec!["30".into()] }, "test", WorkerLimits::CORE));
        let (cc, k) = (c2.clone(), cancel.clone());
        let h = std::thread::spawn(move || cc.check(b"OTTO", &k));
        std::thread::sleep(Duration::from_millis(100));
        let t = Instant::now();
        cancel.store(true, Ordering::Relaxed);
        assert!(h.join().unwrap().unwrap_err().contains("cancelled"));
        assert!(t.elapsed() < Duration::from_secs(1));
    }
}
