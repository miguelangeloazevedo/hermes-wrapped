//! Hermes readers: every `state.db` (main home and each profile), cron job
//! files and installed skills.
//!
//! The main state.db can be many gigabytes, so this reader never loads
//! message rows wholesale. It runs three kinds of query:
//! 1. one aggregate-friendly pass over `sessions` for the year,
//! 2. a covering-index scan of `messages(session_id, timestamp)` for active
//!    time and per-day activity,
//! 3. a parallel, id-chunked scan of `messages` that reads only `role`,
//!    `tool_name`, `timestamp` and (for `skill_view` calls only) the
//!    `tool_calls` JSON, never `content`.

use anyhow::Result;
use rayon::prelude::*;
use rusqlite::types::ValueRef;
use rusqlite::{params, Connection, Row};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

use super::{has_index, is_sensitive, open_ro, table_columns, Reader};
use crate::context::{Context, GapTracker};
use crate::model::{
    bump, Collected, CostStatus, CronStats, Origin, SessionRec, SourceNote, Tokens,
};

/// Ids per chunk in the parallel message scan.
const CHUNK_IDS: i64 = 100_000;
/// Max characters kept from the first prompt (only with --show-first-prompt).
const FIRST_PROMPT_CHARS: usize = 160;

/// One Hermes `state.db`.
#[derive(Debug, Clone)]
pub struct HermesDb {
    pub path: PathBuf,
    /// Profile label: `default` for the main home, else the profile dir name.
    pub profile: String,
}

/// The main `state.db` plus `profiles/*/state.db`, sorted by profile name.
pub fn discover_state_dbs(hermes_home: &Path) -> Vec<HermesDb> {
    let mut out = vec![HermesDb {
        path: hermes_home.join("state.db"),
        profile: "default".into(),
    }];
    let mut profiles = Vec::new();
    if let Ok(rd) = std::fs::read_dir(hermes_home.join("profiles")) {
        for e in rd.flatten() {
            let p = e.path().join("state.db");
            if p.is_file() {
                profiles.push(HermesDb {
                    path: p,
                    profile: e.file_name().to_string_lossy().to_string(),
                });
            }
        }
    }
    profiles.sort_by(|a, b| a.profile.cmp(&b.profile));
    out.extend(profiles);
    out
}

fn num_u64(r: &Row, i: usize) -> u64 {
    match r.get_ref(i) {
        Ok(ValueRef::Integer(v)) => v.max(0) as u64,
        Ok(ValueRef::Real(v)) => v.max(0.0) as u64,
        _ => 0,
    }
}

fn num_f64(r: &Row, i: usize) -> Option<f64> {
    match r.get_ref(i) {
        Ok(ValueRef::Integer(v)) => Some(v as f64),
        Ok(ValueRef::Real(v)) => Some(v),
        _ => None,
    }
}

fn text(r: &Row, i: usize) -> Option<String> {
    match r.get_ref(i) {
        Ok(ValueRef::Text(t)) => {
            let s = String::from_utf8_lossy(t).trim().to_string();
            (!s.is_empty()).then_some(s)
        }
        _ => None,
    }
}

const SESSION_COLS: &[&str] = &[
    "id",
    "source",
    "model",
    "started_at",
    "ended_at",
    "message_count",
    "tool_call_count",
    "input_tokens",
    "output_tokens",
    "cache_read_tokens",
    "cache_write_tokens",
    "reasoning_tokens",
    "cwd",
    "git_repo_root",
    "billing_provider",
    "billing_mode",
    "estimated_cost_usd",
    "actual_cost_usd",
    "cost_status",
    "parent_session_id",
    "profile_name",
];

/// Session sources whose user turns are machine-written (scheduled jobs,
/// delegated tasks, board workers, one-shot calls), not human prompts.
pub const AUTOMATED_SOURCES: &[&str] = &["cron", "subagent", "kanban", "oneshot"];

/// Ids of every session (any year) whose user turns are not human prompts:
/// an automated source or a delegated child.
fn automated_sessions(conn: &Connection, cols: &[String]) -> Result<HashSet<String>> {
    let has = |c: &str| cols.iter().any(|x| x == c);
    let mut conds = Vec::new();
    if has("source") {
        let list: Vec<String> = AUTOMATED_SOURCES.iter().map(|s| format!("'{s}'")).collect();
        conds.push(format!("source IN ({})", list.join(", ")));
    }
    if has("parent_session_id") {
        conds.push("(parent_session_id IS NOT NULL AND parent_session_id != '')".into());
    }
    if conds.is_empty() {
        return Ok(HashSet::new());
    }
    let sql = format!("SELECT id FROM sessions WHERE {}", conds.join(" OR "));
    let mut stmt = conn.prepare(&sql)?;
    let ids = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    Ok(ids)
}

#[derive(Default)]
struct ScanPart {
    tools: BTreeMap<String, u64>,
    skills: BTreeMap<String, u64>,
    prompts: Vec<f64>,
}

#[derive(Deserialize)]
struct ToolCall {
    function: Option<ToolFn>,
}

#[derive(Deserialize)]
struct ToolFn {
    name: Option<String>,
    arguments: Option<serde_json::Value>,
}

/// Extract skill names from an assistant `tool_calls` JSON array.
pub fn skill_names_from_tool_calls(json: &str) -> Vec<String> {
    let Ok(calls) = serde_json::from_str::<Vec<ToolCall>>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for c in calls {
        let Some(f) = c.function else { continue };
        if f.name.as_deref() != Some("skill_view") {
            continue;
        }
        let args = match f.arguments {
            Some(serde_json::Value::String(s)) => serde_json::from_str(&s).ok(),
            Some(v @ serde_json::Value::Object(_)) => Some(v),
            _ => None,
        };
        if let Some(name) = args
            .as_ref()
            .and_then(|a| a.get("name"))
            .and_then(|n| n.as_str())
        {
            let n = name.trim();
            if !n.is_empty() {
                out.push(n.to_string());
            }
        }
    }
    out
}

impl HermesDb {
    fn read_sessions(
        &self,
        conn: &Connection,
        ctx: &Context,
        cols: &[String],
    ) -> Result<(Vec<SessionRec>, Vec<String>, Vec<bool>)> {
        let have: HashSet<&str> = cols.iter().map(|s| s.as_str()).collect();
        let select: Vec<String> = SESSION_COLS
            .iter()
            .map(|c| {
                if have.contains(c) {
                    format!("\"{c}\"")
                } else {
                    "NULL".to_string()
                }
            })
            .collect();
        let sql = format!(
            "SELECT {} FROM sessions WHERE started_at >= ?1 AND started_at < ?2 ORDER BY started_at",
            select.join(", ")
        );
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query(params![ctx.start_ts, ctx.end_ts])?;
        let mut recs = Vec::new();
        let mut ids = Vec::new();
        let mut human = Vec::new();
        while let Some(r) = rows.next()? {
            let id = text(r, 0).unwrap_or_default();
            let platform = text(r, 1).unwrap_or_else(|| "unknown".into());
            let actual = num_f64(r, 17).filter(|v| *v > 0.0);
            let estimated = num_f64(r, 16);
            let cost_status = if actual.is_some() {
                CostStatus::Actual
            } else {
                match text(r, 18).as_deref() {
                    Some("included") => CostStatus::Included,
                    Some("estimated") => CostStatus::Estimated,
                    _ => CostStatus::Unknown,
                }
            };
            let project = text(r, 13)
                .and_then(|p| ctx.project_name(&p))
                .or_else(|| text(r, 12).and_then(|p| ctx.project_name(&p)));
            human.push(!AUTOMATED_SOURCES.contains(&platform.as_str()) && text(r, 19).is_none());
            recs.push(SessionRec {
                origin: Some(Origin::Hermes),
                platform,
                profile: Some(text(r, 20).unwrap_or_else(|| self.profile.clone())),
                model: text(r, 2),
                provider: text(r, 14),
                billing_mode: text(r, 15),
                started_at: num_f64(r, 3).unwrap_or(0.0),
                ended_at: num_f64(r, 4),
                active_secs: 0.0,
                messages: num_u64(r, 5),
                tool_calls: num_u64(r, 6),
                tokens: Tokens {
                    input: num_u64(r, 7),
                    output: num_u64(r, 8),
                    cache_read: num_u64(r, 9),
                    cache_write: num_u64(r, 10),
                    reasoning: num_u64(r, 11),
                },
                cost_status,
                estimated_usd: estimated,
                actual_usd: actual,
                project,
                is_child: text(r, 19).is_some(),
            });
            ids.push(id);
        }
        Ok((recs, ids, human))
    }

    /// Covering-index pass: active time per session and per day.
    fn scan_timestamps(
        &self,
        conn: &Connection,
        ctx: &Context,
        index: &HashMap<String, usize>,
        recs: &mut [SessionRec],
        out: &mut Collected,
    ) -> Result<u64> {
        let sql = if has_index(conn, "idx_messages_session") {
            "SELECT session_id, timestamp FROM messages INDEXED BY idx_messages_session \
             WHERE timestamp >= ?1 AND timestamp < ?2 ORDER BY session_id, timestamp"
        } else {
            "SELECT session_id, timestamp FROM messages \
             WHERE timestamp >= ?1 AND timestamp < ?2 ORDER BY session_id, timestamp"
        };
        let mut stmt = conn.prepare(sql)?;
        let mut rows = stmt.query(params![ctx.start_ts, ctx.end_ts])?;
        let mut current: Option<String> = None;
        let mut slot: Option<usize> = None;
        let mut gap = GapTracker::default();
        let mut n = 0u64;
        while let Some(r) = rows.next()? {
            let sid = match r.get_ref(0)? {
                ValueRef::Text(t) => std::str::from_utf8(t).unwrap_or(""),
                _ => "",
            };
            if current.as_deref() != Some(sid) {
                current = Some(sid.to_string());
                slot = index.get(sid).copied();
                gap = GapTracker::default();
            }
            let Some(ts) = num_f64(r, 1) else { continue };
            let secs = gap.push(ts, ctx.idle_cap_secs);
            out.activity.add_message(ctx, ts, secs);
            if let Some(i) = slot {
                recs[i].active_secs += secs;
            }
            n += 1;
        }
        Ok(n)
    }

    /// Parallel id-chunked pass over messages for tools, skills and prompts.
    fn scan_messages(
        &self,
        conn: &Connection,
        ctx: &Context,
        automated: &HashSet<String>,
    ) -> Result<ScanPart> {
        let cols = table_columns(conn, "messages")?;
        let tool_name = if cols.iter().any(|c| c == "tool_name") {
            "tool_name"
        } else {
            "NULL"
        };
        let tool_calls = cols.iter().any(|c| c == "tool_calls");
        let (min_id, max_id): (Option<i64>, Option<i64>) =
            conn.query_row("SELECT min(id), max(id) FROM messages", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        let (Some(min_id), Some(max_id)) = (min_id, max_id) else {
            return Ok(ScanPart::default());
        };
        let assistant = if tool_calls {
            " OR (role = 'assistant' AND tool_calls IS NOT NULL AND instr(tool_calls, 'skill_view') > 0)"
        } else {
            ""
        };
        let calls_col = if tool_calls {
            "CASE WHEN role = 'assistant' THEN tool_calls END"
        } else {
            "NULL"
        };
        let sql = format!(
            "SELECT role, {tool_name}, timestamp, {calls_col}, session_id FROM messages \
             WHERE id >= ?1 AND id < ?2 AND timestamp >= ?3 AND timestamp < ?4 \
             AND (role IN ('tool', 'user'){assistant})"
        );
        let mut chunks = Vec::new();
        let mut lo = min_id;
        while lo <= max_id {
            chunks.push((lo, lo + CHUNK_IDS));
            lo += CHUNK_IDS;
        }
        let parts: Vec<Result<ScanPart>> = chunks
            .par_iter()
            .map(|(lo, hi)| {
                let c = open_ro(&self.path)?;
                let mut stmt = c.prepare(&sql)?;
                let mut rows = stmt.query(params![lo, hi, ctx.start_ts, ctx.end_ts])?;
                let mut part = ScanPart::default();
                while let Some(r) = rows.next()? {
                    let role = match r.get_ref(0)? {
                        ValueRef::Text(t) => t,
                        _ => continue,
                    };
                    match role {
                        b"tool" => {
                            let name = text(r, 1).unwrap_or_else(|| "unknown".into());
                            bump(&mut part.tools, &name, 1);
                        }
                        b"user" => {
                            let sid = match r.get_ref(4)? {
                                ValueRef::Text(t) => std::str::from_utf8(t).unwrap_or(""),
                                _ => "",
                            };
                            if automated.contains(sid) {
                                continue;
                            }
                            if let Some(ts) = num_f64(r, 2) {
                                part.prompts.push(ts);
                            }
                        }
                        b"assistant" => {
                            if let Some(js) = text(r, 3) {
                                for s in skill_names_from_tool_calls(&js) {
                                    bump(&mut part.skills, &s, 1);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Ok(part)
            })
            .collect();
        let mut all = ScanPart::default();
        for p in parts {
            let p = p?;
            for (k, v) in p.tools {
                bump(&mut all.tools, &k, v);
            }
            for (k, v) in p.skills {
                bump(&mut all.skills, &k, v);
            }
            all.prompts.extend(p.prompts);
        }
        Ok(all)
    }

    fn first_prompt(
        &self,
        conn: &Connection,
        ids: &[String],
        recs: &[SessionRec],
        human: &[bool],
    ) -> Option<(f64, String)> {
        let mut stmt = conn
            .prepare(
                "SELECT content, timestamp FROM messages WHERE session_id = ?1 AND role = 'user' \
                 ORDER BY timestamp LIMIT 1",
            )
            .ok()?;
        for (i, id) in ids.iter().enumerate().filter(|(i, _)| human[*i]).take(20) {
            let row: Option<(Option<String>, f64)> = stmt
                .query_row([id], |r| Ok((r.get(0).ok(), num_f64(r, 1).unwrap_or(0.0))))
                .ok();
            if let Some((Some(content), ts)) = row {
                let one_line: String = content.split_whitespace().collect::<Vec<_>>().join(" ");
                if !one_line.is_empty() {
                    let short: String = one_line.chars().take(FIRST_PROMPT_CHARS).collect();
                    let ts = if ts > 0.0 { ts } else { recs[i].started_at };
                    return Some((ts, short));
                }
            }
        }
        None
    }
}

impl Reader for HermesDb {
    fn kind(&self) -> &'static str {
        "hermes"
    }
    fn label(&self) -> String {
        self.profile.clone()
    }
    fn path(&self) -> PathBuf {
        self.path.clone()
    }

    fn read(&self, ctx: &Context) -> Result<Collected> {
        let mut out = Collected::default();
        let shown = ctx.display_path(&self.path);
        if !self.path.is_file() {
            out.notes.push(SourceNote::skipped(
                "hermes",
                &self.profile,
                &shown,
                "not found",
            ));
            return Ok(out);
        }
        let conn = open_ro(&self.path)?;
        let cols = table_columns(&conn, "sessions")?;
        if cols.is_empty() {
            out.notes.push(SourceNote::skipped(
                "hermes",
                &self.profile,
                &shown,
                "no sessions table",
            ));
            return Ok(out);
        }
        let (mut recs, ids, human) = self.read_sessions(&conn, ctx, &cols)?;
        let index: HashMap<String, usize> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| (id.clone(), i))
            .collect();

        let has_messages = !table_columns(&conn, "messages")?.is_empty();
        let mut messages = 0;
        let mut note = None;
        if has_messages {
            messages = self.scan_timestamps(&conn, ctx, &index, &mut recs, &mut out)?;
            let automated = automated_sessions(&conn, &cols)?;
            let part = self.scan_messages(&conn, ctx, &automated)?;
            for ts in &part.prompts {
                out.activity.add_prompt(ctx, *ts);
            }
            out.tools = part.tools;
            out.skills = part.skills;
            if ctx.show_first_prompt {
                out.first_prompt = self.first_prompt(&conn, &ids, &recs, &human);
            }
        } else {
            note = Some("no messages table: hours, tools and clock unavailable".to_string());
        }

        for r in &recs {
            out.activity
                .add_session(ctx, r.started_at, r.tokens.total());
            out.add_model(r.model.as_deref().unwrap_or("unknown"), &r.tokens, 1);
        }
        let mut n = SourceNote::ok("hermes", &self.profile, &shown, recs.len() as u64, messages);
        if note.is_some() {
            n.status = "partial".into();
            n.note = note;
        }
        out.notes.push(n);
        out.hermes_dbs.push(self.profile.clone());
        out.sessions = recs;
        Ok(out)
    }
}

/// Cron job definitions: `cron/jobs.json` in the home and every profile.
/// Only the `enabled` flag is read; prompts are never parsed out.
pub struct CronReader {
    pub hermes_home: PathBuf,
}

#[derive(Deserialize)]
struct CronJob {
    #[serde(default)]
    enabled: Option<bool>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CronFile {
    Wrapped { jobs: Vec<CronJob> },
    List(Vec<CronJob>),
}

pub fn cron_files(hermes_home: &Path) -> Vec<PathBuf> {
    let mut files = vec![hermes_home.join("cron").join("jobs.json")];
    if let Ok(rd) = std::fs::read_dir(hermes_home.join("profiles")) {
        let mut v: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path().join("cron").join("jobs.json"))
            .collect();
        v.sort();
        files.extend(v);
    }
    files.into_iter().filter(|p| p.is_file()).collect()
}

impl Reader for CronReader {
    fn kind(&self) -> &'static str {
        "cron"
    }
    fn label(&self) -> String {
        "cron jobs".into()
    }
    fn path(&self) -> PathBuf {
        self.hermes_home.join("cron")
    }
    fn read(&self, ctx: &Context) -> Result<Collected> {
        let mut out = Collected::default();
        let files = cron_files(&self.hermes_home);
        let shown = ctx.display_path(&self.path());
        if files.is_empty() {
            out.notes.push(SourceNote::skipped(
                "cron",
                "cron jobs",
                &shown,
                "no cron/jobs.json found",
            ));
            return Ok(out);
        }
        let mut stats = CronStats::default();
        let mut bad = 0;
        for f in &files {
            let parsed = std::fs::read_to_string(f)
                .ok()
                .and_then(|s| serde_json::from_str::<CronFile>(&s).ok());
            let jobs = match parsed {
                Some(CronFile::Wrapped { jobs }) | Some(CronFile::List(jobs)) => jobs,
                None => {
                    bad += 1;
                    continue;
                }
            };
            stats.jobs += jobs.len() as u64;
            stats.enabled += jobs.iter().filter(|j| j.enabled.unwrap_or(true)).count() as u64;
        }
        let mut n = SourceNote::ok("cron", "cron jobs", &shown, 0, stats.jobs);
        if bad > 0 {
            n.status = "partial".into();
            n.note = Some(format!("{bad} jobs.json file(s) unreadable"));
        }
        out.notes.push(n);
        out.cron = Some(stats);
        Ok(out)
    }
}

/// Installed skills: distinct skill names (folders holding a SKILL.md) under
/// `skills/` in the home and every profile.
pub struct SkillsReader {
    pub hermes_home: PathBuf,
}

impl Reader for SkillsReader {
    fn kind(&self) -> &'static str {
        "skills"
    }
    fn label(&self) -> String {
        "installed skills".into()
    }
    fn path(&self) -> PathBuf {
        self.hermes_home.join("skills")
    }
    fn read(&self, ctx: &Context) -> Result<Collected> {
        let mut out = Collected::default();
        let mut roots = vec![self.hermes_home.join("skills")];
        if let Ok(rd) = std::fs::read_dir(self.hermes_home.join("profiles")) {
            roots.extend(rd.flatten().map(|e| e.path().join("skills")));
        }
        let mut names = HashSet::new();
        for root in roots.iter().filter(|r| r.is_dir()) {
            let walker = WalkDir::new(root)
                .max_depth(6)
                .into_iter()
                .filter_entry(|e| {
                    let n = e.file_name().to_string_lossy();
                    e.depth() == 0 || (!n.starts_with('.') && !is_sensitive(e.path()))
                });
            for e in walker.flatten() {
                if e.file_type().is_file() && e.file_name() == "SKILL.md" {
                    if let Some(parent) = e.path().parent().and_then(|p| p.file_name()) {
                        names.insert(parent.to_string_lossy().to_string());
                    }
                }
            }
        }
        let shown = ctx.display_path(&self.path());
        if names.is_empty() {
            out.notes.push(SourceNote::skipped(
                "skills",
                "installed skills",
                &shown,
                "no SKILL.md found",
            ));
            return Ok(out);
        }
        out.notes.push(SourceNote::ok(
            "skills",
            "installed skills",
            &shown,
            0,
            names.len() as u64,
        ));
        out.skills_installed = Some(names.len() as u64);
        Ok(out)
    }
}
