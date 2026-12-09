//! Fully synthetic dataset for `--demo`: screenshots and docs never touch
//! real data. Deterministic for a given year (fixed seed, no clock reads).
//!
//! Every name here (profiles, projects, boards, skills) is invented.

use chrono::{Datelike, NaiveDate};

use crate::context::{local_midnight, Context, GapTracker};
use crate::model::{
    bump, BoardStats, Collected, CostStatus, CronStats, Origin, SessionRec, SourceNote, Tokens,
};

/// Small xorshift generator, enough for plausible synthetic data.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    /// Uniform in [0, 1).
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Uniform integer in [lo, hi].
    fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next() % (hi - lo + 1)
    }
    fn pick<'a, T>(&mut self, items: &'a [(T, u32)]) -> &'a T {
        let total: u32 = items.iter().map(|(_, w)| *w).sum();
        let mut r = (self.next() % u64::from(total)) as u32;
        for (v, w) in items {
            if r < *w {
                return v;
            }
            r -= w;
        }
        &items[items.len() - 1].0
    }
}

pub const PROFILES: &[(&str, u32)] = &[
    ("default", 30),
    ("builder", 25),
    ("architect", 12),
    ("reviewer", 12),
    ("researcher", 10),
    ("scribe", 6),
    ("tester", 5),
];
pub const PROJECTS: &[(&str, u32)] = &[
    ("aurora-api", 22),
    ("paper-lantern", 16),
    ("orbit-cli", 14),
    ("tidepool", 12),
    ("nimbus-web", 10),
    ("glasshouse", 8),
    ("quiet-river", 6),
    ("kite-sdk", 5),
    ("ember-docs", 4),
    ("moss-bot", 3),
];
const HERMES_MODELS: &[(&str, u32)] = &[
    ("claude-opus-4-5", 40),
    ("claude-sonnet-4-5", 25),
    ("gpt-5.1", 14),
    ("gemini-3-pro", 9),
    ("kimi-k2", 6),
    ("claude-haiku-4-5", 6),
];
const PLATFORMS: &[(&str, u32)] = &[
    ("desktop", 40),
    ("cli", 18),
    ("telegram", 12),
    ("kanban", 16),
    ("cron", 6),
    ("subagent", 8),
];
const TOOLS: &[(&str, u32)] = &[
    ("terminal", 26),
    ("read_file", 20),
    ("patch", 12),
    ("search_files", 10),
    ("write_file", 7),
    ("web_search", 5),
    ("web_extract", 4),
    ("browser_exec", 3),
    ("todo_list", 3),
    ("delegate_task", 3),
    ("skill_view", 3),
    ("kanban_complete", 2),
    ("session_search", 1),
    ("vision_analyze", 1),
];
const CLAUDE_TOOLS: &[(&str, u32)] = &[
    ("Bash", 30),
    ("Read", 25),
    ("Edit", 18),
    ("Grep", 10),
    ("Write", 6),
    ("Task", 3),
];
const SKILLS: &[(&str, u32)] = &[
    ("code-review", 20),
    ("test-first", 15),
    ("release-notes", 10),
    ("diagram-kit", 8),
    ("spreadsheet", 6),
    ("pdf-tools", 5),
    ("git-hygiene", 5),
    ("debugging", 4),
    ("slide-maker", 2),
    ("translation", 1),
];

/// Prompt start hour weights, local time.
const HOUR_WEIGHTS: [u32; 24] = [
    3, 2, 1, 0, 0, 0, 1, 3, 6, 10, 12, 11, 6, 8, 11, 12, 10, 8, 5, 4, 6, 7, 6, 4,
];

pub fn collect(ctx: &Context) -> Collected {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (ctx.year as u64).wrapping_mul(2_654_435_761));
    let mut c = Collected::default();
    let hours: Vec<(u32, u32)> = HOUR_WEIGHTS
        .iter()
        .enumerate()
        .map(|(h, w)| (h as u32, *w))
        .collect();
    let mut day = NaiveDate::from_ymd_opt(ctx.year, 1, 1).expect("valid year");
    // Two quiet weeks in summer, one at the year end.
    let quiet = |d: NaiveDate| (d.ordinal() >= 213 && d.ordinal() < 227) || d.ordinal() > 358;
    let mut sessions_total = [0u64; 3];
    while day.year() == ctx.year {
        let wd = day.weekday().num_days_from_monday();
        let p_active = if quiet(day) {
            0.15
        } else if wd >= 5 {
            0.45
        } else {
            0.93
        };
        if rng.f() < p_active {
            // The year ramps up: more agents, more sessions.
            let ramp = 1.0 + 2.0 * f64::from(day.ordinal()) / 365.0;
            let spike = if rng.f() < 0.04 { 3.0 } else { 1.0 };
            let base = if wd >= 5 { 2.0 } else { 5.0 };
            let n = (base * ramp * spike * (0.6 + rng.f())).round() as u64;
            for _ in 0..n.max(1) {
                let origin = *rng.pick(&[
                    (Origin::Hermes, 82),
                    (Origin::ClaudeCode, 14),
                    (Origin::Codex, 4),
                ]);
                let i = match origin {
                    Origin::Hermes => 0,
                    Origin::ClaudeCode => 1,
                    Origin::Codex => 2,
                };
                sessions_total[i] += 1;
                session(ctx, &mut rng, &mut c, day, origin, &hours);
            }
        }
        day = match day.succ_opt() {
            Some(d) => d,
            None => break,
        };
    }

    // Kanban boards, counts only.
    for (board, cards) in [
        ("default", 820u64),
        ("aurora", 410),
        ("lantern", 260),
        ("orbit", 140),
    ] {
        let done = cards * 83 / 100;
        let blocked = cards * 3 / 100;
        let mut status_counts = std::collections::BTreeMap::new();
        status_counts.insert("done".to_string(), done);
        status_counts.insert("blocked".to_string(), blocked);
        status_counts.insert("todo".to_string(), cards - done - blocked);
        c.boards.push(BoardStats {
            board: board.into(),
            cards_total: cards,
            created: cards,
            done,
            blocked,
            open: cards - done - blocked,
            runs: cards * 13 / 10,
            status_counts,
        });
        c.notes
            .push(SourceNote::ok("kanban", board, "demo", 0, cards));
    }
    c.cron = Some(CronStats {
        jobs: 7,
        enabled: 5,
    });
    c.skills_installed = Some(48);
    c.hermes_dbs = PROFILES.iter().map(|(p, _)| p.to_string()).collect();
    for (p, _) in PROFILES {
        c.notes.push(SourceNote::ok("hermes", p, "demo", 0, 0));
    }
    c.notes.push(SourceNote::ok(
        "claude",
        "claude",
        "demo",
        sessions_total[1],
        0,
    ));
    c.notes.push(SourceNote::ok(
        "codex",
        "codex",
        "demo",
        sessions_total[2],
        0,
    ));
    c.notes.push(SourceNote::ok("cron", "cron", "demo", 0, 7));
    c.notes
        .push(SourceNote::ok("skills", "skills", "demo", 0, 48));
    c
}

fn session(
    ctx: &Context,
    rng: &mut Rng,
    c: &mut Collected,
    day: NaiveDate,
    origin: Origin,
    hours: &[(u32, u32)],
) {
    let hour = *rng.pick(hours);
    let start = local_midnight(day, ctx.tz) + f64::from(hour) * 3600.0 + rng.range(0, 3599) as f64;
    let (platform, profile, model, provider, billing) = match origin {
        Origin::Hermes => {
            let platform = *rng.pick(PLATFORMS);
            let model = *rng.pick(HERMES_MODELS);
            let provider = if model.starts_with("claude") {
                "anthropic"
            } else if model.starts_with("gpt") {
                "openai"
            } else if model.starts_with("gemini") {
                "google"
            } else {
                "openrouter"
            };
            let billing = if provider == "anthropic" || provider == "openai" {
                "subscription"
            } else {
                "metered"
            };
            (
                platform,
                Some(*rng.pick(PROFILES)),
                model,
                provider,
                Some(billing),
            )
        }
        Origin::ClaudeCode => (
            "claude-code",
            None,
            *rng.pick(&[("claude-opus-4-5", 3), ("claude-sonnet-4-5", 2)]),
            "anthropic",
            None,
        ),
        Origin::Codex => ("codex", None, "gpt-5.1-codex", "openai", None),
    };
    let is_child = platform == "subagent" || (origin == Origin::ClaudeCode && rng.f() < 0.2);
    let human = !is_child && !matches!(platform, "cron" | "kanban") && origin != Origin::Codex;

    // Events: a burst every 1 to 6 minutes, occasionally an idle break.
    let n_events = rng.range(4, 60);
    let mut gap = GapTracker::default();
    let mut ts = start;
    let mut active = 0.0;
    let mut tool_calls = 0u64;
    for e in 0..n_events {
        let secs = gap.push(ts, ctx.idle_cap_secs);
        c.activity.add_message(ctx, ts, secs);
        active += secs;
        if human && (e == 0 || rng.f() < 0.12) {
            c.activity.add_prompt(ctx, ts);
        }
        if rng.f() < 0.55 {
            tool_calls += 1;
            let name = match origin {
                Origin::ClaudeCode => *rng.pick(CLAUDE_TOOLS),
                Origin::Codex => "shell",
                Origin::Hermes => *rng.pick(TOOLS),
            };
            bump(&mut c.tools, name, 1);
            if origin == Origin::Hermes && name == "skill_view" {
                bump(&mut c.skills, rng.pick(SKILLS), 1);
            }
        }
        ts += if rng.f() < 0.04 {
            rng.range(900, 5400) as f64
        } else {
            rng.range(40, 360) as f64
        };
    }

    let scale = n_events;
    let tokens = Tokens {
        input: scale * rng.range(300, 1500),
        output: scale * rng.range(150, 900),
        cache_read: scale * rng.range(4_000, 18_000),
        cache_write: scale * rng.range(300, 1_500),
        reasoning: scale * rng.range(20, 300),
    };
    let est = tokens.input as f64 * 3e-6
        + tokens.output as f64 * 15e-6
        + tokens.cache_read as f64 * 0.3e-6
        + tokens.cache_write as f64 * 3.75e-6;
    let cost_status = match billing {
        Some("subscription") => CostStatus::Included,
        Some(_) => CostStatus::Estimated,
        None if origin == Origin::ClaudeCode => CostStatus::Estimated,
        None => CostStatus::Unknown,
    };
    let estimated_usd = (origin != Origin::Codex).then_some(est);
    let project = if matches!(platform, "cron" | "telegram") {
        None
    } else {
        Some(rng.pick(PROJECTS).to_string())
    };
    c.activity.add_session(ctx, start, tokens.total());
    c.add_model(model, &tokens, 1);
    c.sessions.push(SessionRec {
        origin: Some(origin),
        platform: platform.into(),
        profile: profile.map(String::from),
        model: Some(model.into()),
        provider: Some(provider.into()),
        billing_mode: billing.map(String::from),
        started_at: start,
        ended_at: Some(ts),
        active_secs: active,
        messages: n_events,
        tool_calls,
        tokens,
        cost_status,
        estimated_usd,
        actual_usd: None,
        project,
        is_child,
    });
}
