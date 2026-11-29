//! The app log: lines from any thread, kept in memory for the Log panel (and echoed to stderr).
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const KEEP: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Warn,
    Error,
}

#[derive(Debug, Clone)]
pub struct Line {
    /// Seconds since midnight, UTC.
    pub at: u64,
    pub level: Level,
    pub text: String,
}

impl Line {
    pub fn clock(&self) -> String {
        format!("{:02}:{:02}:{:02}", self.at / 3600 % 24, self.at / 60 % 60, self.at % 60)
    }
}

static LOG: Mutex<(VecDeque<Line>, u64)> = Mutex::new((VecDeque::new(), 0));

pub fn push(level: Level, text: impl Into<String>) {
    let text = text.into();
    eprintln!("ws-native: {text}");
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() % 86_400);
    let mut g = LOG.lock().unwrap_or_else(|e| e.into_inner());
    if g.0.len() >= KEEP {
        g.0.pop_front();
    }
    g.0.push_back(Line { at, level, text });
    g.1 += 1;
}

pub fn info(text: impl Into<String>) {
    push(Level::Info, text);
}

pub fn warn(text: impl Into<String>) {
    push(Level::Warn, text);
}

pub fn error(text: impl Into<String>) {
    push(Level::Error, text);
}

/// A copy of the lines and a counter that changes whenever a line is added.
pub fn snapshot() -> (Vec<Line>, u64) {
    let g = LOG.lock().unwrap_or_else(|e| e.into_inner());
    (g.0.iter().cloned().collect(), g.1)
}

/// The number of lines added so far (cheap; to know whether to take a new snapshot).
pub fn generation() -> u64 {
    LOG.lock().map(|g| g.1).unwrap_or(0)
}

pub fn len() -> usize {
    LOG.lock().map(|g| g.0.len()).unwrap_or(0)
}

pub fn clear() {
    let mut g = LOG.lock().unwrap_or_else(|e| e.into_inner());
    g.0.clear();
    g.1 += 1;
}
