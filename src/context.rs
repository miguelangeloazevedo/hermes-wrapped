//! Run context: year window, time zone, home directory and options shared by
//! every reader.

use chrono::{DateTime, Datelike, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike, Utc};
use std::path::{Path, PathBuf};

/// Gaps between consecutive events in one session longer than this are
/// treated as idle and capped. See `Context::idle_cap_secs`.
pub const DEFAULT_IDLE_CAP_SECS: f64 = 600.0;

/// Time zone used to bucket timestamps into days and hours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tz {
    /// The machine's local time zone (default at runtime).
    Local,
    /// UTC (used by tests for determinism).
    Utc,
}

#[derive(Debug, Clone)]
pub struct Context {
    pub year: i32,
    pub tz: Tz,
    /// Inclusive start of the year window, unix seconds.
    pub start_ts: f64,
    /// Exclusive end of the year window, unix seconds.
    pub end_ts: f64,
    /// Home directory, used to shorten paths and to filter project names.
    pub home: PathBuf,
    pub idle_cap_secs: f64,
    pub name: Option<String>,
    pub show_first_prompt: bool,
}

/// Local calendar breakdown of one timestamp.
#[derive(Debug, Clone, Copy)]
pub struct LocalTime {
    pub date: NaiveDate,
    pub hour: u32,
    /// 0 = Monday .. 6 = Sunday.
    pub weekday: u32,
}

impl Context {
    pub fn new(year: i32, tz: Tz, home: PathBuf) -> Self {
        let (start_ts, end_ts) = year_bounds(year, tz);
        Context {
            year,
            tz,
            start_ts,
            end_ts,
            home,
            idle_cap_secs: DEFAULT_IDLE_CAP_SECS,
            name: None,
            show_first_prompt: false,
        }
    }

    /// Unix timestamp of local midnight at the start of `date`.
    pub fn day_start(&self, date: NaiveDate) -> f64 {
        local_midnight(date, self.tz)
    }

    pub fn in_year(&self, ts: f64) -> bool {
        ts >= self.start_ts && ts < self.end_ts
    }

    pub fn local(&self, ts: f64) -> Option<LocalTime> {
        let secs = ts.floor() as i64;
        let nanos = ((ts - ts.floor()) * 1e9) as u32;
        let utc = DateTime::<Utc>::from_timestamp(secs, nanos)?;
        let naive: NaiveDateTime = match self.tz {
            Tz::Utc => utc.naive_utc(),
            Tz::Local => utc.with_timezone(&Local).naive_local(),
        };
        Some(LocalTime {
            date: naive.date(),
            hour: naive.hour(),
            weekday: naive.weekday().num_days_from_monday(),
        })
    }

    /// Shorten a path for display: the home prefix becomes `~`.
    pub fn display_path(&self, p: &Path) -> String {
        match p.strip_prefix(&self.home) {
            Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => p.display().to_string(),
        }
    }

    /// Derive a project name from a repo root or working directory.
    ///
    /// Rule: the last path component, except for directories that are not
    /// projects: the home directory itself, `/`, anything under the home's
    /// dot-directories (`~/.hermes`, `~/.claude*`, `~/.codex`, ...), system
    /// temp folders and any path with a `scratch`, `tmp` or `cache` component.
    pub fn project_name(&self, path: &str) -> Option<String> {
        let path = path.trim().trim_end_matches('/');
        if path.is_empty() {
            return None;
        }
        let p = Path::new(path);
        if p == self.home || p.parent().is_none() {
            return None;
        }
        if let Ok(rest) = p.strip_prefix(&self.home) {
            if let Some(first) = rest.components().next() {
                if first.as_os_str().to_string_lossy().starts_with('.') {
                    return None;
                }
            }
        }
        for prefix in ["/tmp", "/private", "/var", "/dev/shm"] {
            if p.starts_with(prefix) {
                return None;
            }
        }
        for c in p.components() {
            let s = c.as_os_str().to_string_lossy().to_lowercase();
            if s == "scratch" || s == "tmp" || s == "cache" || s == "temp" {
                return None;
            }
        }
        p.file_name().map(|n| n.to_string_lossy().to_string())
    }
}

/// Unix timestamp bounds of a calendar year in the given zone.
pub fn year_bounds(year: i32, tz: Tz) -> (f64, f64) {
    let start = NaiveDate::from_ymd_opt(year, 1, 1).expect("valid year start");
    let end = NaiveDate::from_ymd_opt(year + 1, 1, 1).expect("valid year end");
    (local_midnight(start, tz), local_midnight(end, tz))
}

/// Unix timestamp of midnight at the start of `date` in the given zone.
pub fn local_midnight(date: NaiveDate, tz: Tz) -> f64 {
    let n: NaiveDateTime = date.and_hms_opt(0, 0, 0).expect("valid midnight");
    match tz {
        Tz::Utc => Utc.from_utc_datetime(&n).timestamp() as f64,
        Tz::Local => Local
            .from_local_datetime(&n)
            .earliest()
            .map(|d| d.timestamp() as f64)
            .unwrap_or_else(|| Utc.from_utc_datetime(&n).timestamp() as f64),
    }
}

/// Parse an RFC 3339 timestamp (as written by Claude Code and Codex) into
/// unix seconds.
pub fn parse_rfc3339(s: &str) -> Option<f64> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.timestamp() as f64 + f64::from(d.timestamp_subsec_millis()) / 1000.0)
}

/// Tracks consecutive event timestamps of one session and yields the active
/// time between them, with idle gaps capped at `cap` seconds.
#[derive(Debug, Clone, Copy, Default)]
pub struct GapTracker {
    last: Option<f64>,
    pub total: f64,
}

impl GapTracker {
    /// Feed the next timestamp (must be non-decreasing). Returns the capped
    /// active seconds since the previous event.
    pub fn push(&mut self, ts: f64, cap: f64) -> f64 {
        let gap = match self.last {
            Some(prev) if ts >= prev => (ts - prev).min(cap),
            _ => 0.0,
        };
        self.last = Some(ts);
        self.total += gap;
        gap
    }
}
