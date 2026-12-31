//! Minimal stderr logger. Off unless `WARDENFILL_LOG` is set (to `info` or
//! `debug`). The engine and adapters never log secrets, usernames or URLs;
//! hosts appear hashed.

struct Stderr;

static TIMING_ONLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl log::Log for Stderr {
    fn enabled(&self, m: &log::Metadata) -> bool {
        !TIMING_ONLY.load(std::sync::atomic::Ordering::Relaxed)
            || m.target() == wardenfill_core::engine::TIMING
    }
    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        if r.target() == wardenfill_core::engine::TIMING {
            eprintln!("{}", r.args());
        } else {
            eprintln!("[{}] {}", r.level(), r.args());
        }
    }
    fn flush(&self) {}
}

/// `--timing`: print only how long each step of a fill took.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn timing_only() {
    if log::max_level() == log::LevelFilter::Off {
        TIMING_ONLY.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = log::set_logger(&Stderr);
        log::set_max_level(log::LevelFilter::Info);
    }
}

pub fn init() {
    let level = match std::env::var("WARDENFILL_LOG").as_deref() {
        Ok("debug") => log::LevelFilter::Debug,
        Ok("info") => log::LevelFilter::Info,
        Ok("warn") | Ok("1") => log::LevelFilter::Warn,
        _ => return,
    };
    let _ = log::set_logger(&Stderr);
    log::set_max_level(level);
}
