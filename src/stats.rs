//! Pure aggregation: `Collected` in, the `Wrapped` JSON document out.
//! Every number the page shows comes from this document. Sections with no
//! data are `null` so the page can skip that slide.

use chrono::{Datelike, Local, NaiveDate, Utc};
use serde::Serialize;
use std::collections::BTreeMap;

use crate::context::{Context, Tz};
use crate::model::{BoardStats, Collected, CostStatus, CronStats, Origin, SourceNote, Tokens};
use crate::personality::{self, Personality, Traits};

pub const SCHEMA_VERSION: u32 = 2;
const TOP_N: usize = 10;
const TOP_TOOLS: usize = 15;
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// Tool names counted as building (writing or editing files).
pub const BUILD_TOOLS: &[&str] = &[
    "write_file",
    "patch",
    "Write",
    "Edit",
    "MultiEdit",
    "NotebookEdit",
    "apply_patch",
];
/// Tool names counted as research (reading, searching, browsing).
pub const RESEARCH_TOOLS: &[&str] = &[
    "web_search",
    "web_extract",
    "browser_exec",
    "read_file",
    "search_files",
    "session_search",
    "WebSearch",
    "WebFetch",
    "Read",
    "Grep",
    "Glob",
];
/// Tool names that spawn delegated work.
pub const DELEGATE_TOOLS: &[&str] = &["delegate_task", "Task", "Agent"];

fn r1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}
fn r2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
fn r3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
fn hours(secs: f64) -> f64 {
    r1(secs / 3600.0)
}
fn share(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        r3(part as f64 / whole as f64)
    }
}

/// A day has at most 24 wall-clock hours.
pub const DAY_CAP_SECS: f64 = 86_400.0;

/// Wall-clock union of active intervals per local day, in seconds.
///
/// Intervals are clipped to the year window, sorted and merged so that
/// overlapping time (parallel sessions, other sources) counts once. Merged
/// intervals are split at local midnight and each day is capped at 24 h.
pub fn union_by_day(ctx: &Context, intervals: &[(f64, f64)]) -> BTreeMap<NaiveDate, f64> {
    let mut iv: Vec<(f64, f64)> = intervals
        .iter()
        .map(|&(a, b)| (a.max(ctx.start_ts), b.min(ctx.end_ts)))
        .filter(|(a, b)| b > a)
        .collect();
    iv.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (a, b) in iv {
        match merged.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    let mut days: BTreeMap<NaiveDate, f64> = BTreeMap::new();
    for (mut a, b) in merged {
        while a < b {
            let Some(lt) = ctx.local(a) else { break };
            let next = lt
                .date
                .succ_opt()
                .map(|d| ctx.day_start(d))
                .filter(|n| *n > a)
                .unwrap_or(b);
            let end = b.min(next);
            *days.entry(lt.date).or_insert(0.0) += end - a;
            a = end;
        }
    }
    for v in days.values_mut() {
        *v = v.min(DAY_CAP_SECS);
    }
    days
}

#[derive(Debug, Serialize)]
pub struct Rules {
    pub idle_cap_minutes: f64,
    pub hours: &'static str,
    pub agent_hours: &'static str,
    pub tokens: &'static str,
    pub cost: &'static str,
    pub projects: &'static str,
    pub clock: &'static str,
    pub top_model: &'static str,
    pub biggest_day: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Meta {
    pub schema_version: u32,
    pub tool_version: &'static str,
    pub year: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub generated_at: String,
    pub timezone: &'static str,
    pub rules: Rules,
}

#[derive(Debug, Serialize)]
pub struct Sources {
    pub total_sessions: u64,
    pub hermes_sessions: u64,
    pub hermes_profiles: u64,
    pub claude_sessions: u64,
    pub codex_sessions: u64,
    pub kanban_cards: u64,
    pub kanban_boards: u64,
    pub scanned: u64,
    pub skipped: u64,
    pub notes: Vec<SourceNote>,
}

#[derive(Debug, Serialize)]
pub struct DayOut {
    pub date: String,
    pub sessions: u64,
    pub messages: u64,
    pub prompts: u64,
    /// Wall-clock union hours (max 24).
    pub hours: f64,
    /// Per-session sum, concurrent sessions each count.
    pub agent_hours: f64,
    pub tokens: u64,
}

#[derive(Debug, Serialize)]
pub struct Streak {
    pub days: u64,
    pub start: String,
    pub end: String,
}

#[derive(Debug, Serialize)]
pub struct ActivityOut {
    pub active_days: u64,
    pub days_in_year: u64,
    pub longest_streak: Streak,
    pub calendar: Vec<DayOut>,
}

#[derive(Debug, Serialize)]
pub struct HoursOut {
    /// Hours with AI: wall-clock union across all sessions and sources.
    pub total: f64,
    pub avg_per_active_day: f64,
    /// Agent-hours: per-session sum, concurrent sessions each count.
    pub agent_hours: f64,
    pub agent_hours_by_origin: BTreeMap<String, f64>,
    pub agent_avg_per_active_day: f64,
    pub longest_session_hours: f64,
}

#[derive(Debug, Serialize)]
pub struct ModelEntry {
    pub model: String,
    pub sessions: u64,
    pub session_share: f64,
    pub tokens: u64,
    pub output_tokens: u64,
    pub token_share: f64,
}

#[derive(Debug, Serialize)]
pub struct ModelsOut {
    pub top: ModelEntry,
    pub distinct: u64,
    pub mix: Vec<ModelEntry>,
}

#[derive(Debug, Serialize)]
pub struct ProviderEntry {
    pub provider: String,
    pub sessions: u64,
    pub session_share: f64,
    pub tokens: u64,
    pub billing_modes: BTreeMap<String, u64>,
}

#[derive(Debug, Serialize)]
pub struct ProvidersOut {
    pub mix: Vec<ProviderEntry>,
    pub subscription_sessions: u64,
    pub metered_sessions: u64,
    pub unknown_sessions: u64,
}

#[derive(Debug, Serialize)]
pub struct TokenTotals {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub reasoning: u64,
    pub total: u64,
}

impl From<&Tokens> for TokenTotals {
    fn from(t: &Tokens) -> Self {
        TokenTotals {
            input: t.input,
            output: t.output,
            cache_read: t.cache_read,
            cache_write: t.cache_write,
            reasoning: t.reasoning,
            total: t.total(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct TokensOut {
    #[serde(flatten)]
    pub totals: TokenTotals,
    pub by_origin: BTreeMap<String, TokenTotals>,
}

#[derive(Debug, Serialize, Default)]
pub struct CostOrigin {
    pub actual_usd: f64,
    pub estimated_usd: f64,
    pub sessions_with_cost: u64,
}

#[derive(Debug, Serialize)]
pub struct CostOut {
    pub actual_usd: f64,
    pub actual_sessions: u64,
    pub estimated_usd: f64,
    pub estimated_sessions: u64,
    pub included_sessions: u64,
    pub unknown_sessions: u64,
    pub notional_api_usd: f64,
    pub by_origin: BTreeMap<String, CostOrigin>,
}

#[derive(Debug, Serialize)]
pub struct ProfileEntry {
    pub profile: String,
    pub sessions: u64,
    pub agent_hours: f64,
    pub tokens: u64,
}

#[derive(Debug, Serialize)]
pub struct Delegation {
    pub child_sessions: u64,
    pub child_share: f64,
    pub subagent_sessions: u64,
    pub delegate_calls: u64,
    pub claude_sidechain_sessions: u64,
}

#[derive(Debug, Serialize)]
pub struct ProfilesOut {
    pub distinct: u64,
    pub top: Vec<ProfileEntry>,
    pub delegation: Delegation,
}

#[derive(Debug, Serialize)]
pub struct NameCount {
    pub name: String,
    pub count: u64,
}

#[derive(Debug, Serialize)]
pub struct SkillsOut {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed: Option<u64>,
    pub loads_total: u64,
    pub distinct_used: u64,
    pub top: Vec<NameCount>,
}

#[derive(Debug, Serialize)]
pub struct ProjectEntry {
    pub name: String,
    pub agent_hours: f64,
    pub sessions: u64,
    pub tokens: u64,
}

#[derive(Debug, Serialize)]
pub struct ProjectsOut {
    pub distinct: u64,
    pub top: Vec<ProjectEntry>,
}

#[derive(Debug, Serialize)]
pub struct ToolsOut {
    pub total_calls: u64,
    pub counted_calls: u64,
    pub distinct: u64,
    pub top: Vec<NameCount>,
}

#[derive(Debug, Serialize)]
pub struct KanbanOut {
    pub boards_count: u64,
    pub cards_total: u64,
    pub created: u64,
    pub done: u64,
    pub blocked: u64,
    pub open: u64,
    pub runs: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub busiest_board: Option<String>,
    pub boards: Vec<BoardStats>,
}

#[derive(Debug, Serialize)]
pub struct ClockOut {
    pub prompts: u64,
    pub hours: [u64; 24],
    pub weekdays: [u64; 7],
    pub weekday_labels: [&'static str; 7],
    pub peak_hour: u32,
    pub peak_weekday: &'static str,
    pub night_owl_score: u32,
    pub early_bird_score: u32,
}

#[derive(Debug, Serialize)]
pub struct BiggestDay {
    pub date: String,
    pub weekday: &'static str,
    pub sessions: u64,
    pub hours: f64,
    pub agent_hours: f64,
    pub tokens: u64,
    pub messages: u64,
    pub prompts: u64,
}

#[derive(Debug, Serialize)]
pub struct PlatformEntry {
    pub platform: String,
    pub sessions: u64,
    pub share: f64,
    pub agent_hours: f64,
}

#[derive(Debug, Serialize)]
pub struct PlatformsOut {
    pub mix: Vec<PlatformEntry>,
}

#[derive(Debug, Serialize)]
pub struct FirstPrompt {
    pub date: String,
    pub text: String,
}

/// The full stats document written as JSON.
#[derive(Debug, Serialize)]
pub struct Wrapped {
    pub meta: Meta,
    pub sources: Sources,
    pub activity: Option<ActivityOut>,
    pub hours: Option<HoursOut>,
    pub models: Option<ModelsOut>,
    pub providers: Option<ProvidersOut>,
    pub tokens: Option<TokensOut>,
    pub cost: Option<CostOut>,
    pub profiles: Option<ProfilesOut>,
    pub skills: Option<SkillsOut>,
    pub projects: Option<ProjectsOut>,
    pub tools: Option<ToolsOut>,
    pub kanban: Option<KanbanOut>,
    pub clock: Option<ClockOut>,
    pub biggest_day: Option<BiggestDay>,
    pub platforms: Option<PlatformsOut>,
    pub personality: Option<Personality>,
    pub cron: Option<CronStats>,
    pub first_prompt: Option<FirstPrompt>,
}

fn rules(ctx: &Context) -> Rules {
    Rules {
        idle_cap_minutes: ctx.idle_cap_secs / 60.0,
        hours: "Hours with AI is wall-clock time. Per session, events (messages, tool calls) are sorted by time and each gap between consecutive events, capped at idle_cap_minutes, credits the interval [event - credited gap, event]. Intervals from all sessions and sources are merged so overlapping time counts once, split at local midnight, and each day is capped at 24 h. total and calendar hours use this union.",
        agent_hours: "Agent-hours is the per-session sum of the same capped gaps, so concurrent sessions (for example parallel subagents or board workers) each count. Profile, project and platform hours are agent-hours.",
        tokens: "input is uncached input; total = input + output + cache_read + cache_write. reasoning is reported by providers as part of output and is not added again. Claude usage is counted once per API message id.",
        cost: "actual_usd only where a provider-reported actual cost exists. estimated_usd sums price-table estimates for metered sessions (Hermes estimated_cost_usd, Claude Code cost-state totals). notional_api_usd sums every recorded estimate regardless of billing, an API-price reference line, not a bill. Codex has no cost data.",
        projects: "Repo root name, else working directory name. Home, dot-folders under home, temp, scratch and cache folders are not projects.",
        clock: "Human prompts bucketed by local hour and weekday. Excluded as machine-written: Hermes cron, subagent, kanban and oneshot sessions and any delegated child session, Claude Code sidechains, and codex exec runs. night_owl_score = percent of prompts 22:00 to 04:59, early_bird_score = percent 05:00 to 08:59.",
        top_model: "Ranked by sessions; tokens shown alongside. Unknown models are excluded from top.",
        biggest_day: "The day with the most wall-clock (union) hours.",
    }
}

fn date_str(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn top_counts(map: &BTreeMap<String, u64>, n: usize) -> Vec<NameCount> {
    let mut v: Vec<NameCount> = map
        .iter()
        .map(|(k, c)| NameCount {
            name: k.clone(),
            count: *c,
        })
        .collect();
    v.sort_by(|a, b| b.count.cmp(&a.count).then(a.name.cmp(&b.name)));
    v.truncate(n);
    v
}

fn peak<const N: usize>(arr: &[u64; N]) -> usize {
    let mut best = 0;
    for (i, v) in arr.iter().enumerate() {
        if *v > arr[best] {
            best = i;
        }
    }
    best
}

pub fn compute(ctx: &Context, c: Collected) -> Wrapped {
    let generated_at = match ctx.tz {
        Tz::Local => Local::now().to_rfc3339(),
        Tz::Utc => Utc::now().to_rfc3339(),
    };
    let meta = Meta {
        schema_version: SCHEMA_VERSION,
        tool_version: env!("CARGO_PKG_VERSION"),
        year: ctx.year,
        name: ctx.name.clone(),
        generated_at,
        timezone: match ctx.tz {
            Tz::Local => "local",
            Tz::Utc => "UTC",
        },
        rules: rules(ctx),
    };

    let count_origin = |o: Origin| c.sessions.iter().filter(|s| s.origin == Some(o)).count() as u64;
    let hermes_sessions = count_origin(Origin::Hermes);
    let claude_sessions = count_origin(Origin::ClaudeCode);
    let codex_sessions = count_origin(Origin::Codex);
    let total_sessions = c.sessions.len() as u64;
    let kanban_cards: u64 = c.boards.iter().map(|b| b.cards_total).sum();
    let skipped = c.notes.iter().filter(|n| n.status == "skipped").count() as u64;
    let sources = Sources {
        total_sessions,
        hermes_sessions,
        hermes_profiles: c.hermes_dbs.len() as u64,
        claude_sessions,
        codex_sessions,
        kanban_cards,
        kanban_boards: c.boards.len() as u64,
        scanned: c.notes.len() as u64 - skipped,
        skipped,
        notes: c.notes.clone(),
    };

    // Activity calendar and streak.
    let union = union_by_day(ctx, &c.activity.intervals);
    let union_secs: f64 = union.values().sum();
    let union_day = |d: &NaiveDate| union.get(d).copied().unwrap_or(0.0);
    let active: Vec<(&NaiveDate, &crate::model::DayAgg)> = c
        .activity
        .days
        .iter()
        .filter(|(d, a)| {
            d.year() == ctx.year && (a.sessions > 0 || a.messages > 0 || a.prompts > 0)
        })
        .collect();
    let activity = if active.is_empty() {
        None
    } else {
        let mut best = (0u64, *active[0].0, *active[0].0);
        let mut run = (0u64, *active[0].0);
        let mut prev: Option<NaiveDate> = None;
        for (d, _) in &active {
            let d = **d;
            match prev {
                Some(p) if p.succ_opt() == Some(d) => run.0 += 1,
                _ => run = (1, d),
            }
            if run.0 > best.0 {
                best = (run.0, run.1, d);
            }
            prev = Some(d);
        }
        let days_in_year = if NaiveDate::from_ymd_opt(ctx.year, 2, 29).is_some() {
            366
        } else {
            365
        };
        Some(ActivityOut {
            active_days: active.len() as u64,
            days_in_year,
            longest_streak: Streak {
                days: best.0,
                start: date_str(best.1),
                end: date_str(best.2),
            },
            calendar: active
                .iter()
                .map(|(d, a)| DayOut {
                    date: date_str(**d),
                    sessions: a.sessions,
                    messages: a.messages,
                    prompts: a.prompts,
                    hours: hours(union_day(d)),
                    agent_hours: hours(a.active_secs),
                    tokens: a.tokens,
                })
                .collect(),
        })
    };
    let active_days = activity.as_ref().map(|a| a.active_days).unwrap_or(0);
    let longest_streak = activity
        .as_ref()
        .map(|a| a.longest_streak.days)
        .unwrap_or(0);

    // Hours: wall-clock union headline plus per-session agent-hours.
    let total_secs: f64 = c.sessions.iter().map(|s| s.active_secs).sum();
    let per_day = |secs: f64| {
        if active_days > 0 {
            r1(secs / 3600.0 / active_days as f64)
        } else {
            0.0
        }
    };
    let hours_out = if total_secs <= 0.0 && union_secs <= 0.0 {
        None
    } else {
        let mut by_origin: BTreeMap<String, f64> = BTreeMap::new();
        for s in &c.sessions {
            if let Some(o) = s.origin {
                *by_origin.entry(o.key().into()).or_default() += s.active_secs;
            }
        }
        let longest = c.sessions.iter().map(|s| s.active_secs).fold(0.0, f64::max);
        Some(HoursOut {
            total: hours(union_secs),
            avg_per_active_day: per_day(union_secs),
            agent_hours: hours(total_secs),
            agent_hours_by_origin: by_origin.into_iter().map(|(k, v)| (k, hours(v))).collect(),
            agent_avg_per_active_day: per_day(total_secs),
            longest_session_hours: hours(longest),
        })
    };

    // Models.
    let total_model_tokens: u64 = c.model_usage.values().map(|m| m.tokens.total()).sum();
    let total_model_sessions: u64 = c.model_usage.values().map(|m| m.sessions).sum();
    let mut mix: Vec<ModelEntry> = c
        .model_usage
        .iter()
        .map(|(m, a)| ModelEntry {
            model: m.clone(),
            sessions: a.sessions,
            session_share: share(a.sessions, total_model_sessions),
            tokens: a.tokens.total(),
            output_tokens: a.tokens.output,
            token_share: share(a.tokens.total(), total_model_tokens),
        })
        .collect();
    mix.sort_by(|a, b| {
        b.sessions
            .cmp(&a.sessions)
            .then(b.tokens.cmp(&a.tokens))
            .then(a.model.cmp(&b.model))
    });
    let distinct_models = mix.iter().filter(|m| m.model != "unknown").count() as u64;
    let models = mix
        .iter()
        .position(|m| m.model != "unknown")
        .map(|i| ModelsOut {
            top: ModelEntry {
                model: mix[i].model.clone(),
                ..mix[i]
            },
            distinct: distinct_models,
            mix: Vec::new(),
        })
        .map(|mut m| {
            m.mix = mix;
            m
        });

    // Providers.
    let mut prov: BTreeMap<String, ProviderEntry> = BTreeMap::new();
    let (mut sub, mut metered, mut unknown) = (0u64, 0u64, 0u64);
    for s in &c.sessions {
        let name = s.provider.clone().unwrap_or_else(|| "unknown".into());
        let mode = match (s.origin, s.billing_mode.as_deref(), s.cost_status) {
            (_, Some(m), _) => m.to_string(),
            (_, None, CostStatus::Included) => "subscription_included".into(),
            (Some(Origin::ClaudeCode), None, _) => "claude_code".into(),
            (Some(Origin::Codex), None, _) => "codex".into(),
            (_, None, CostStatus::Estimated) | (_, None, CostStatus::Actual) => "metered".into(),
            _ => "unspecified".into(),
        };
        if mode.contains("subscription") || s.cost_status == CostStatus::Included {
            sub += 1;
        } else if matches!(s.cost_status, CostStatus::Estimated | CostStatus::Actual) {
            metered += 1;
        } else {
            unknown += 1;
        }
        let e = prov.entry(name.clone()).or_insert_with(|| ProviderEntry {
            provider: name,
            sessions: 0,
            session_share: 0.0,
            tokens: 0,
            billing_modes: BTreeMap::new(),
        });
        e.sessions += 1;
        e.tokens += s.tokens.total();
        *e.billing_modes.entry(mode).or_default() += 1;
    }
    let providers = if prov.is_empty() {
        None
    } else {
        let mut v: Vec<ProviderEntry> = prov.into_values().collect();
        for e in &mut v {
            e.session_share = share(e.sessions, total_sessions);
        }
        v.sort_by(|a, b| {
            b.sessions
                .cmp(&a.sessions)
                .then(a.provider.cmp(&b.provider))
        });
        Some(ProvidersOut {
            mix: v,
            subscription_sessions: sub,
            metered_sessions: metered,
            unknown_sessions: unknown,
        })
    };

    // Tokens.
    let mut all_tokens = Tokens::default();
    let mut tok_origin: BTreeMap<String, Tokens> = BTreeMap::new();
    for s in &c.sessions {
        all_tokens.add(&s.tokens);
        if let Some(o) = s.origin {
            tok_origin.entry(o.key().into()).or_default().add(&s.tokens);
        }
    }
    let tokens = (all_tokens.total() > 0).then(|| TokensOut {
        totals: TokenTotals::from(&all_tokens),
        by_origin: tok_origin
            .iter()
            .map(|(k, v)| (k.clone(), TokenTotals::from(v)))
            .collect(),
    });

    // Cost.
    let mut cost = CostOut {
        actual_usd: 0.0,
        actual_sessions: 0,
        estimated_usd: 0.0,
        estimated_sessions: 0,
        included_sessions: 0,
        unknown_sessions: 0,
        notional_api_usd: 0.0,
        by_origin: BTreeMap::new(),
    };
    for s in &c.sessions {
        let o = cost
            .by_origin
            .entry(s.origin.map(|o| o.key()).unwrap_or("unknown").into())
            .or_default();
        match s.cost_status {
            CostStatus::Actual => {
                let a = s.actual_usd.unwrap_or(0.0);
                cost.actual_usd += a;
                cost.actual_sessions += 1;
                o.actual_usd += a;
                o.sessions_with_cost += 1;
            }
            CostStatus::Estimated => {
                let e = s.estimated_usd.unwrap_or(0.0);
                cost.estimated_usd += e;
                cost.estimated_sessions += 1;
                o.estimated_usd += e;
                o.sessions_with_cost += 1;
            }
            CostStatus::Included => cost.included_sessions += 1,
            CostStatus::Unknown => cost.unknown_sessions += 1,
        }
        cost.notional_api_usd += s.estimated_usd.unwrap_or(0.0).max(0.0);
    }
    let has_cost = cost.actual_sessions + cost.estimated_sessions + cost.included_sessions > 0
        || cost.notional_api_usd > 0.0;
    cost.actual_usd = r2(cost.actual_usd);
    cost.estimated_usd = r2(cost.estimated_usd);
    cost.notional_api_usd = r2(cost.notional_api_usd);
    for v in cost.by_origin.values_mut() {
        v.actual_usd = r2(v.actual_usd);
        v.estimated_usd = r2(v.estimated_usd);
    }
    let cost = has_cost.then_some(cost);

    // Profiles and delegation.
    let mut profs: BTreeMap<String, ProfileEntry> = BTreeMap::new();
    let mut child_sessions = 0u64;
    let mut subagent_sessions = 0u64;
    let mut sidechains = 0u64;
    for s in &c.sessions {
        if s.is_child {
            child_sessions += 1;
        }
        if s.origin == Some(Origin::ClaudeCode) && s.is_child {
            sidechains += 1;
        }
        if s.origin != Some(Origin::Hermes) {
            continue;
        }
        if s.platform == "subagent" {
            subagent_sessions += 1;
        }
        let p = s.profile.clone().unwrap_or_else(|| "default".into());
        let e = profs.entry(p.clone()).or_insert_with(|| ProfileEntry {
            profile: p,
            sessions: 0,
            agent_hours: 0.0,
            tokens: 0,
        });
        e.sessions += 1;
        e.agent_hours += s.active_secs;
        e.tokens += s.tokens.total();
    }
    let delegate_calls: u64 = DELEGATE_TOOLS
        .iter()
        .map(|t| c.tools.get(*t).copied().unwrap_or(0))
        .sum();
    let distinct_profiles = profs.len() as u64;
    let profiles = if profs.is_empty() {
        None
    } else {
        let mut v: Vec<ProfileEntry> = profs.into_values().collect();
        for e in &mut v {
            e.agent_hours = hours(e.agent_hours);
        }
        v.sort_by(|a, b| b.sessions.cmp(&a.sessions).then(a.profile.cmp(&b.profile)));
        v.truncate(TOP_N);
        Some(ProfilesOut {
            distinct: distinct_profiles,
            top: v,
            delegation: Delegation {
                child_sessions,
                child_share: share(child_sessions, total_sessions),
                subagent_sessions,
                delegate_calls,
                claude_sidechain_sessions: sidechains,
            },
        })
    };

    // Skills.
    let loads_total: u64 = c.skills.values().sum();
    let skills = (loads_total > 0 || c.skills_installed.is_some()).then(|| SkillsOut {
        installed: c.skills_installed,
        loads_total,
        distinct_used: c.skills.len() as u64,
        top: top_counts(&c.skills, TOP_N),
    });

    // Projects.
    let mut projs: BTreeMap<String, ProjectEntry> = BTreeMap::new();
    for s in &c.sessions {
        let Some(p) = &s.project else { continue };
        let e = projs.entry(p.clone()).or_insert_with(|| ProjectEntry {
            name: p.clone(),
            agent_hours: 0.0,
            sessions: 0,
            tokens: 0,
        });
        e.agent_hours += s.active_secs;
        e.sessions += 1;
        e.tokens += s.tokens.total();
    }
    let projects = if projs.is_empty() {
        None
    } else {
        let distinct = projs.len() as u64;
        let mut v: Vec<ProjectEntry> = projs.into_values().collect();
        v.sort_by(|a, b| {
            b.agent_hours
                .partial_cmp(&a.agent_hours)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.name.cmp(&b.name))
        });
        v.truncate(TOP_N);
        for e in &mut v {
            e.agent_hours = hours(e.agent_hours);
        }
        Some(ProjectsOut { distinct, top: v })
    };

    // Tools.
    let total_calls: u64 = c.sessions.iter().map(|s| s.tool_calls).sum();
    let counted_calls: u64 = c.tools.values().sum();
    let tools = (total_calls > 0 || counted_calls > 0).then(|| ToolsOut {
        total_calls,
        counted_calls,
        distinct: c.tools.len() as u64,
        top: top_counts(&c.tools, TOP_TOOLS),
    });

    // Kanban.
    let kanban = if c.boards.is_empty() {
        None
    } else {
        let mut boards = c.boards.clone();
        boards.sort_by(|a, b| {
            b.created
                .cmp(&a.created)
                .then(b.cards_total.cmp(&a.cards_total))
                .then(a.board.cmp(&b.board))
        });
        let busiest = boards
            .first()
            .filter(|b| b.created > 0)
            .map(|b| b.board.clone());
        Some(KanbanOut {
            boards_count: boards.len() as u64,
            cards_total: boards.iter().map(|b| b.cards_total).sum(),
            created: boards.iter().map(|b| b.created).sum(),
            done: boards.iter().map(|b| b.done).sum(),
            blocked: boards.iter().map(|b| b.blocked).sum(),
            open: boards.iter().map(|b| b.open).sum(),
            runs: boards.iter().map(|b| b.runs).sum(),
            busiest_board: busiest,
            boards,
        })
    };
    let kanban_created = kanban.as_ref().map(|k| k.created).unwrap_or(0);

    // Clock.
    let ph = c.activity.prompt_hours;
    let pw = c.activity.prompt_weekdays;
    let prompts: u64 = ph.iter().sum();
    let night: u64 = ph[22] + ph[23] + ph[0..5].iter().sum::<u64>();
    let early: u64 = ph[5..9].iter().sum();
    let pct = |n: u64| -> u32 {
        if prompts == 0 {
            0
        } else {
            ((n as f64 / prompts as f64) * 100.0).round() as u32
        }
    };
    let clock = (prompts > 0).then(|| ClockOut {
        prompts,
        hours: ph,
        weekdays: pw,
        weekday_labels: WEEKDAYS,
        peak_hour: peak(&ph) as u32,
        peak_weekday: WEEKDAYS[peak(&pw)],
        night_owl_score: pct(night),
        early_bird_score: pct(early),
    });

    // Biggest day, by wall-clock union hours.
    let biggest_day = c
        .activity
        .days
        .iter()
        .filter(|(d, _)| d.year() == ctx.year && union_day(d) > 0.0)
        .max_by(|a, b| {
            union_day(a.0)
                .partial_cmp(&union_day(b.0))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.0.cmp(a.0))
        })
        .map(|(d, a)| BiggestDay {
            date: date_str(*d),
            weekday: WEEKDAYS[d.weekday().num_days_from_monday() as usize],
            sessions: a.sessions,
            hours: hours(union_day(d)),
            agent_hours: hours(a.active_secs),
            tokens: a.tokens,
            messages: a.messages,
            prompts: a.prompts,
        });

    // Platforms.
    let mut plats: BTreeMap<String, (u64, f64)> = BTreeMap::new();
    for s in &c.sessions {
        let e = plats.entry(s.platform.clone()).or_default();
        e.0 += 1;
        e.1 += s.active_secs;
    }
    let platforms = if plats.is_empty() {
        None
    } else {
        let mut v: Vec<PlatformEntry> = plats
            .into_iter()
            .map(|(p, (n, secs))| PlatformEntry {
                platform: p,
                sessions: n,
                share: share(n, total_sessions),
                agent_hours: hours(secs),
            })
            .collect();
        v.sort_by(|a, b| {
            b.sessions
                .cmp(&a.sessions)
                .then(a.platform.cmp(&b.platform))
        });
        Some(PlatformsOut { mix: v })
    };

    // Personality.
    let tool_sum = |names: &[&str]| -> u64 {
        names
            .iter()
            .map(|t| c.tools.get(*t).copied().unwrap_or(0))
            .sum()
    };
    let personality = (total_sessions > 0).then(|| {
        personality::classify(&Traits {
            night_share: if prompts > 0 {
                night as f64 / prompts as f64
            } else {
                0.0
            },
            child_share: if total_sessions > 0 {
                child_sessions as f64 / total_sessions as f64
            } else {
                0.0
            },
            kanban_created,
            profiles_used: distinct_profiles,
            build_share: if counted_calls > 0 {
                tool_sum(BUILD_TOOLS) as f64 / counted_calls as f64
            } else {
                0.0
            },
            research_share: if counted_calls > 0 {
                tool_sum(RESEARCH_TOOLS) as f64 / counted_calls as f64
            } else {
                0.0
            },
            distinct_models,
            longest_streak,
            avg_hours_per_active_day: hours_out
                .as_ref()
                .map(|h| h.avg_per_active_day)
                .unwrap_or(0.0),
        })
    });

    let first_prompt = if ctx.show_first_prompt {
        c.first_prompt.as_ref().and_then(|(ts, text)| {
            ctx.local(*ts).map(|lt| FirstPrompt {
                date: date_str(lt.date),
                text: text.clone(),
            })
        })
    } else {
        None
    };

    Wrapped {
        meta,
        sources,
        activity,
        hours: hours_out,
        models,
        providers,
        tokens,
        cost,
        profiles,
        skills,
        projects,
        tools,
        kanban,
        clock,
        biggest_day,
        platforms,
        personality,
        cron: c.cron,
        first_prompt,
    }
}
