//! Intermediate data produced by the source readers and merged before the
//! stats step. Nothing here holds message text.

use serde::Serialize;
use std::collections::BTreeMap;

use crate::context::Context;
use chrono::NaiveDate;

/// Which tool produced a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Hermes,
    ClaudeCode,
    Codex,
}

impl Origin {
    pub fn key(self) -> &'static str {
        match self {
            Origin::Hermes => "hermes",
            Origin::ClaudeCode => "claude_code",
            Origin::Codex => "codex",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Tokens {
    /// Uncached input tokens.
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// Reported separately by providers; treated as part of `output` and not
    /// added again to totals.
    pub reasoning: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write
    }
    pub fn add(&mut self, o: &Tokens) {
        self.input += o.input;
        self.output += o.output;
        self.cache_read += o.cache_read;
        self.cache_write += o.cache_write;
        self.reasoning += o.reasoning;
    }
}

/// How the cost of a session is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CostStatus {
    /// A provider-reported actual cost exists.
    Actual,
    /// Only an estimate from a price table exists.
    Estimated,
    /// Covered by a subscription.
    Included,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Default)]
pub struct SessionRec {
    pub origin: Option<Origin>,
    /// Platform or channel, e.g. desktop, telegram, cron, claude-code.
    pub platform: String,
    /// Hermes profile (agent) name.
    pub profile: Option<String>,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub billing_mode: Option<String>,
    pub started_at: f64,
    pub ended_at: Option<f64>,
    /// Active seconds from in-year events with idle gaps capped.
    pub active_secs: f64,
    pub messages: u64,
    pub tool_calls: u64,
    pub tokens: Tokens,
    pub cost_status: CostStatus,
    pub estimated_usd: Option<f64>,
    pub actual_usd: Option<f64>,
    pub project: Option<String>,
    /// A delegated child session (Hermes child session or Claude sidechain).
    pub is_child: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct DayAgg {
    pub sessions: u64,
    pub messages: u64,
    pub prompts: u64,
    pub active_secs: f64,
    pub tokens: u64,
}

/// Time-bucketed activity across all sources.
#[derive(Debug, Clone, Default)]
pub struct Activity {
    pub days: BTreeMap<NaiveDate, DayAgg>,
    /// Prompts per local hour of day.
    pub prompt_hours: [u64; 24],
    /// Prompts per weekday, Monday first.
    pub prompt_weekdays: [u64; 7],
    /// Active wall-clock intervals `(start, end)` in unix seconds, one per
    /// credited gap (`[ts - active_secs, ts]`), coalesced while contiguous.
    /// Merged across all sessions and sources for the union hours metric.
    pub intervals: Vec<(f64, f64)>,
}

impl Activity {
    pub fn add_message(&mut self, ctx: &Context, ts: f64, active_secs: f64) {
        if let Some(lt) = ctx.local(ts) {
            let d = self.days.entry(lt.date).or_default();
            d.messages += 1;
            d.active_secs += active_secs;
        }
        if active_secs > 0.0 {
            let start = ts - active_secs;
            match self.intervals.last_mut() {
                Some(last) if last.0 <= start && start <= last.1 => last.1 = last.1.max(ts),
                _ => self.intervals.push((start, ts)),
            }
        }
    }
    pub fn add_prompt(&mut self, ctx: &Context, ts: f64) {
        if let Some(lt) = ctx.local(ts) {
            self.days.entry(lt.date).or_default().prompts += 1;
            self.prompt_hours[lt.hour as usize] += 1;
            self.prompt_weekdays[lt.weekday as usize] += 1;
        }
    }
    pub fn add_session(&mut self, ctx: &Context, started_at: f64, tokens: u64) {
        if let Some(lt) = ctx.local(started_at) {
            let d = self.days.entry(lt.date).or_default();
            d.sessions += 1;
            d.tokens += tokens;
        }
    }
    pub fn merge(&mut self, o: Activity) {
        for (k, v) in o.days {
            let d = self.days.entry(k).or_default();
            d.sessions += v.sessions;
            d.messages += v.messages;
            d.prompts += v.prompts;
            d.active_secs += v.active_secs;
            d.tokens += v.tokens;
        }
        for (a, b) in self.prompt_hours.iter_mut().zip(o.prompt_hours) {
            *a += b;
        }
        for (a, b) in self.prompt_weekdays.iter_mut().zip(o.prompt_weekdays) {
            *a += b;
        }
        self.intervals.extend(o.intervals);
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ModelAgg {
    pub sessions: u64,
    pub tokens: Tokens,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct BoardStats {
    pub board: String,
    pub cards_total: u64,
    pub created: u64,
    pub done: u64,
    pub blocked: u64,
    pub open: u64,
    pub runs: u64,
    pub status_counts: BTreeMap<String, u64>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct CronStats {
    pub jobs: u64,
    pub enabled: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SourceNote {
    /// hermes, kanban, claude, codex, cron, skills.
    pub kind: String,
    pub source: String,
    pub path: String,
    /// ok, partial or skipped.
    pub status: String,
    pub sessions: u64,
    pub items: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl SourceNote {
    pub fn ok(kind: &str, source: &str, path: &str, sessions: u64, items: u64) -> Self {
        SourceNote {
            kind: kind.into(),
            source: source.into(),
            path: path.into(),
            status: "ok".into(),
            sessions,
            items,
            note: None,
        }
    }
    pub fn skipped(kind: &str, source: &str, path: &str, note: &str) -> Self {
        SourceNote {
            kind: kind.into(),
            source: source.into(),
            path: path.into(),
            status: "skipped".into(),
            sessions: 0,
            items: 0,
            note: Some(note.into()),
        }
    }
}

/// Everything the readers produce, merged across sources.
#[derive(Debug, Clone, Default)]
pub struct Collected {
    pub sessions: Vec<SessionRec>,
    pub activity: Activity,
    pub model_usage: BTreeMap<String, ModelAgg>,
    pub tools: BTreeMap<String, u64>,
    pub skills: BTreeMap<String, u64>,
    pub boards: Vec<BoardStats>,
    pub cron: Option<CronStats>,
    pub skills_installed: Option<u64>,
    /// Hermes profiles whose state.db was scanned.
    pub hermes_dbs: Vec<String>,
    pub notes: Vec<SourceNote>,
    /// Earliest in-year prompt (only collected with --show-first-prompt).
    pub first_prompt: Option<(f64, String)>,
}

pub fn bump(map: &mut BTreeMap<String, u64>, key: &str, n: u64) {
    if let Some(v) = map.get_mut(key) {
        *v += n;
    } else {
        map.insert(key.to_string(), n);
    }
}

impl Collected {
    pub fn merge(&mut self, o: Collected) {
        self.sessions.extend(o.sessions);
        self.activity.merge(o.activity);
        for (k, v) in o.model_usage {
            let m = self.model_usage.entry(k).or_default();
            m.sessions += v.sessions;
            m.tokens.add(&v.tokens);
        }
        for (k, v) in o.tools {
            bump(&mut self.tools, &k, v);
        }
        for (k, v) in o.skills {
            bump(&mut self.skills, &k, v);
        }
        self.boards.extend(o.boards);
        if let Some(c) = o.cron {
            let cur = self.cron.get_or_insert_with(CronStats::default);
            cur.jobs += c.jobs;
            cur.enabled += c.enabled;
        }
        if let Some(s) = o.skills_installed {
            *self.skills_installed.get_or_insert(0) += s;
        }
        self.hermes_dbs.extend(o.hermes_dbs);
        self.notes.extend(o.notes);
        self.first_prompt = match (self.first_prompt.take(), o.first_prompt) {
            (Some(a), Some(b)) => Some(if b.0 < a.0 { b } else { a }),
            (a, b) => a.or(b),
        };
    }

    /// Record a session's model usage.
    pub fn add_model(&mut self, model: &str, tokens: &Tokens, sessions: u64) {
        let m = self.model_usage.entry(model.to_string()).or_default();
        m.sessions += sessions;
        m.tokens.add(tokens);
    }
}
