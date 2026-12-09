//! Wall-clock union hours: overlapping intervals merge, days cap at 24 h.

use chrono::NaiveDate;
use hermes_wrapped::context::{Context, GapTracker, Tz};
use hermes_wrapped::model::{Collected, Origin, SessionRec};
use hermes_wrapped::stats::{self, union_by_day, DAY_CAP_SECS};
use std::path::PathBuf;

/// 2026-03-01 00:00:00 UTC.
const MAR1: f64 = 1_772_323_200.0;
const H: f64 = 3600.0;

fn ctx() -> Context {
    Context::new(2026, Tz::Utc, PathBuf::from("/home/test"))
}

fn d(m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, m, day).unwrap()
}

#[test]
fn overlapping_intervals_merge() {
    let c = ctx();
    // 10:00-12:00 and 11:00-13:00 overlap: 3 h, not 4 h. 15:00-16:00 is separate.
    let iv = [
        (MAR1 + 10.0 * H, MAR1 + 12.0 * H),
        (MAR1 + 11.0 * H, MAR1 + 13.0 * H),
        (MAR1 + 15.0 * H, MAR1 + 16.0 * H),
        // Fully contained, adds nothing.
        (MAR1 + 10.5 * H, MAR1 + 11.5 * H),
    ];
    let days = union_by_day(&c, &iv);
    assert_eq!(days.len(), 1);
    assert!((days[&d(3, 1)] - 4.0 * H).abs() < 1e-6, "{:?}", days);
}

#[test]
fn intervals_split_at_midnight_and_clip_to_year() {
    let c = ctx();
    // 22:00 on Mar 1 to 02:00 on Mar 2.
    let iv = [(MAR1 + 22.0 * H, MAR1 + 26.0 * H)];
    let days = union_by_day(&c, &iv);
    assert!((days[&d(3, 1)] - 2.0 * H).abs() < 1e-6);
    assert!((days[&d(3, 2)] - 2.0 * H).abs() < 1e-6);
    // An interval straddling New Year only counts its in-year part.
    let iv = [(c.start_ts - H, c.start_ts + H)];
    let days = union_by_day(&c, &iv);
    assert_eq!(days.len(), 1);
    assert!((days[&d(1, 1)] - H).abs() < 1e-6);
}

#[test]
fn a_day_never_exceeds_24_hours() {
    let c = ctx();
    // 50 parallel all-day intervals on one day, plus spill into the next.
    let mut iv = Vec::new();
    for i in 0..50 {
        iv.push((MAR1 - 0.0, MAR1 + 24.0 * H));
        iv.push((MAR1 + f64::from(i) * 60.0, MAR1 + 30.0 * H));
    }
    let days = union_by_day(&c, &iv);
    assert!((days[&d(3, 1)] - DAY_CAP_SECS).abs() < 1e-6);
    assert!((days[&d(3, 2)] - 6.0 * H).abs() < 1e-6);
    assert!(days.values().all(|v| *v <= DAY_CAP_SECS));
}

/// Simulate `n` parallel sessions with an event every 5 minutes for `hours`.
fn parallel_sessions(c: &Context, n: usize, start: f64, hours: f64) -> Collected {
    let mut out = Collected::default();
    for _ in 0..n {
        let mut gap = GapTracker::default();
        let mut ts = start;
        let mut active = 0.0;
        while ts <= start + hours * H + 1e-9 {
            let secs = gap.push(ts, c.idle_cap_secs);
            out.activity.add_message(c, ts, secs);
            active += secs;
            ts += 300.0;
        }
        out.activity.add_session(c, start, 0);
        out.sessions.push(SessionRec {
            origin: Some(Origin::Hermes),
            platform: "cli".into(),
            started_at: start,
            active_secs: active,
            ..Default::default()
        });
    }
    out
}

#[test]
fn union_is_headline_hours_and_agent_hours_sum_sessions() {
    let c = ctx();
    // 48 sessions running in parallel for a full day: 24 h of wall clock,
    // 1,152 agent-hours.
    let col = parallel_sessions(&c, 48, MAR1, 24.0);
    // Contiguous gaps of one session coalesce into one interval each.
    assert!(col.activity.intervals.len() <= 48 * 2);
    let w = stats::compute(&c, col);
    let h = w.hours.as_ref().unwrap();
    assert_eq!(h.total, 24.0);
    assert_eq!(h.agent_hours, 1152.0);
    let bd = w.biggest_day.as_ref().unwrap();
    assert_eq!(bd.date, "2026-03-01");
    assert_eq!(bd.hours, 24.0);
    // The 00:00 event on Mar 2 credits its 5 minutes to Mar 2.
    assert_eq!(bd.agent_hours, 48.0 * (24.0 - 5.0 / 60.0));
    let cal = &w.activity.as_ref().unwrap().calendar;
    assert!(cal.iter().all(|day| day.hours <= 24.0));
}

#[test]
fn union_matches_direct_recomputation() {
    let c = ctx();
    // Two overlapping sessions: 09:00-11:00 and 10:00-12:00, events every
    // 5 minutes, plus one after a long idle gap (capped at 10 minutes).
    let mut col = parallel_sessions(&c, 1, MAR1 + 9.0 * H, 2.0);
    col.merge(parallel_sessions(&c, 1, MAR1 + 10.0 * H, 2.0));
    let mut gap = GapTracker::default();
    for ts in [MAR1 + 14.0 * H, MAR1 + 15.0 * H] {
        let secs = gap.push(ts, c.idle_cap_secs);
        col.activity.add_message(&c, ts, secs);
    }
    // Direct: 09:00-12:00 merged (3 h) plus the capped 10 minutes before
    // 15:00 (14:50-15:00).
    let expected: f64 = 3.0 + 10.0 / 60.0;
    let w = stats::compute(&c, col);
    let h = w.hours.unwrap();
    assert!((h.total - (expected * 10.0).round() / 10.0).abs() < 1e-9);
    // Agent-hours count the overlapping hour twice.
    assert_eq!(h.agent_hours, 4.0);
}
