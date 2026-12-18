//! Tiny logger: in-memory ring (shown in the app with F12), a log file, and stderr.
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Clone)]
pub struct Line {
    pub secs: f64,
    pub level: Level,
    pub text: String,
}

static VERBOSE: AtomicBool = AtomicBool::new(false);
static START: OnceLock<Instant> = OnceLock::new();
static LINES: Mutex<Vec<Line>> = Mutex::new(Vec::new());
static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);

pub fn init(verbose: bool) {
    VERBOSE.store(verbose, Ordering::Relaxed);
    let _ = START.set(Instant::now());
    let mut p = crate::config::path();
    p.set_file_name("client.log");
    if let Ok(f) = std::fs::File::create(&p) {
        *FILE.lock().unwrap() = Some(f);
    }
    log(Level::Info, format!("mpp-native {} starting (verbose={verbose}), log file: {}", env!("CARGO_PKG_VERSION"), p.display()));
}

pub fn verbose() -> bool {
    VERBOSE.load(Ordering::Relaxed)
}

pub fn log(level: Level, text: String) {
    if level == Level::Debug && !verbose() {
        return;
    }
    let secs = START.get().map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
    let tag = match level {
        Level::Debug => "DEBUG",
        Level::Info => "INFO ",
        Level::Warn => "WARN ",
        Level::Error => "ERROR",
    };
    let line = format!("[{secs:9.3}] {tag} {text}");
    if let Some(f) = FILE.lock().unwrap().as_mut() {
        let _ = writeln!(f, "{line}");
    }
    if verbose() || level >= Level::Warn {
        eprintln!("{line}");
    }
    let mut l = LINES.lock().unwrap();
    l.push(Line { secs, level, text });
    if l.len() > 2000 {
        l.drain(0..500);
    }
}

pub fn snapshot() -> Vec<Line> {
    LINES.lock().unwrap().clone()
}

pub fn len() -> usize {
    LINES.lock().unwrap().len()
}

pub fn format_line(l: &Line) -> String {
    let tag = match l.level {
        Level::Debug => "DEBUG",
        Level::Info => "INFO",
        Level::Warn => "WARN",
        Level::Error => "ERROR",
    };
    format!("[{:9.3}] {} {}", l.secs, tag, l.text)
}

#[macro_export]
macro_rules! logd { ($($a:tt)*) => { $crate::log::log($crate::log::Level::Debug, format!($($a)*)) } }
#[macro_export]
macro_rules! logi { ($($a:tt)*) => { $crate::log::log($crate::log::Level::Info, format!($($a)*)) } }
#[macro_export]
macro_rules! logw { ($($a:tt)*) => { $crate::log::log($crate::log::Level::Warn, format!($($a)*)) } }
#[macro_export]
macro_rules! loge { ($($a:tt)*) => { $crate::log::log($crate::log::Level::Error, format!($($a)*)) } }
