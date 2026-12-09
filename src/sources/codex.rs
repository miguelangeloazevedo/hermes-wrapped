//! Codex reader: `<codex>/sessions/**/*.jsonl` and
//! `<codex>/archived_sessions/**/*.jsonl`. Each rollout file is one session.
//! Only metadata is deserialised: timestamps, cwd, model, token totals, tool
//! names and user-message markers (never their text).

use anyhow::Result;
use rayon::prelude::*;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

use super::{is_sensitive, Reader};
use crate::context::{parse_rfc3339, Context, GapTracker};
use crate::model::{bump, Collected, CostStatus, Origin, SessionRec, SourceNote, Tokens};

pub struct CodexReader {
    pub dir: PathBuf,
}

#[derive(Deserialize)]
struct Line {
    timestamp: Option<String>,
    #[serde(rename = "type")]
    kind: Option<String>,
    payload: Option<Payload>,
}

#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "type")]
    kind: Option<String>,
    cwd: Option<String>,
    model: Option<String>,
    model_provider: Option<String>,
    originator: Option<String>,
    name: Option<String>,
    info: Option<TokenInfo>,
    item: Option<Item>,
}

#[derive(Deserialize)]
struct Item {
    #[serde(rename = "type")]
    kind: Option<String>,
}

#[derive(Deserialize)]
struct TokenInfo {
    total_token_usage: Option<Usage>,
}

#[derive(Deserialize, Clone, Copy, Default)]
struct Usage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    cached_input_tokens: u64,
    #[serde(default)]
    cache_write_input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    reasoning_output_tokens: u64,
}

#[derive(Default)]
pub struct RolloutAgg {
    pub timestamps: Vec<f64>,
    pub prompts: Vec<f64>,
    pub tokens: Tokens,
    pub model: Option<String>,
    pub provider: Option<String>,
    pub cwd: Option<String>,
    pub tools: BTreeMap<String, u64>,
    pub tool_calls: u64,
    pub messages: u64,
    pub bad_lines: u64,
    /// Started by `codex exec` (non-interactive): its user turns are written
    /// by a calling agent, so they do not count towards the prompt clock.
    pub automated: bool,
}

/// Parse one Codex rollout file, keeping only in-year events. Token totals
/// come from the last cumulative `token_count` event; Codex reports input
/// including cached tokens, so cached tokens are subtracted to get uncached
/// input.
pub fn parse_file(path: &Path, ctx: &Context) -> Result<RolloutAgg> {
    let f = std::fs::File::open(path)?;
    let reader = BufReader::with_capacity(1 << 16, f);
    let mut agg = RolloutAgg::default();
    let mut last_usage: Option<Usage> = None;
    for line in reader.lines() {
        let Ok(line) = line else {
            agg.bad_lines += 1;
            continue;
        };
        if line.trim().is_empty() {
            continue;
        }
        let Ok(l) = serde_json::from_str::<Line>(&line) else {
            agg.bad_lines += 1;
            continue;
        };
        let Some(p) = l.payload else { continue };
        let kind = l.kind.as_deref().unwrap_or("");
        let pkind = p.kind.as_deref().unwrap_or("");
        match kind {
            "session_meta" => {
                if agg.cwd.is_none() {
                    agg.cwd = p.cwd.clone();
                }
                if agg.provider.is_none() {
                    agg.provider = p.model_provider.clone();
                }
                if p.originator.as_deref() == Some("codex_exec") {
                    agg.automated = true;
                }
            }
            "turn_context" => {
                if let Some(m) = p.model.clone().filter(|m| !m.is_empty()) {
                    agg.model = Some(m);
                }
                if agg.cwd.is_none() {
                    agg.cwd = p.cwd.clone();
                }
            }
            _ => {}
        }
        let Some(ts) = l.timestamp.as_deref().and_then(parse_rfc3339) else {
            continue;
        };
        if !ctx.in_year(ts) {
            continue;
        }
        match (kind, pkind) {
            ("event_msg", "token_count") => {
                if let Some(u) = p.info.and_then(|i| i.total_token_usage) {
                    last_usage = Some(u);
                }
            }
            ("event_msg", "item_completed") => {
                if p.item.and_then(|i| i.kind).as_deref() == Some("UserMessage") {
                    agg.prompts.push(ts);
                }
            }
            ("event_msg", "user_message") => agg.prompts.push(ts),
            ("response_item", "function_call") | ("response_item", "custom_tool_call") => {
                let name = p.name.unwrap_or_else(|| "unknown".into());
                bump(&mut agg.tools, &name, 1);
                agg.tool_calls += 1;
                agg.timestamps.push(ts);
            }
            ("response_item", "message") => {
                agg.messages += 1;
                agg.timestamps.push(ts);
            }
            ("response_item", _) => agg.timestamps.push(ts),
            _ => {}
        }
    }
    if let Some(u) = last_usage {
        agg.tokens = Tokens {
            input: u.input_tokens.saturating_sub(u.cached_input_tokens),
            output: u.output_tokens,
            cache_read: u.cached_input_tokens,
            cache_write: u.cache_write_input_tokens,
            reasoning: u.reasoning_output_tokens,
        };
    }
    // A user message seen only as an item still marks a prompt time.
    agg.timestamps.extend(agg.prompts.iter().copied());
    agg.timestamps
        .sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    agg.timestamps.dedup();
    Ok(agg)
}

pub fn rollout_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for sub in ["sessions", "archived_sessions"] {
        let root = dir.join(sub);
        if !root.is_dir() {
            continue;
        }
        files.extend(
            WalkDir::new(&root)
                .into_iter()
                .filter_entry(|e| e.depth() == 0 || !is_sensitive(e.path()))
                .flatten()
                .filter(|e| {
                    e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "jsonl")
                })
                .map(|e| e.into_path()),
        );
    }
    files.sort();
    files
}

impl Reader for CodexReader {
    fn kind(&self) -> &'static str {
        "codex"
    }
    fn label(&self) -> String {
        "codex".into()
    }
    fn path(&self) -> PathBuf {
        self.dir.clone()
    }

    fn read(&self, ctx: &Context) -> Result<Collected> {
        let mut out = Collected::default();
        let shown = ctx.display_path(&self.dir);
        let files = rollout_files(&self.dir);
        if files.is_empty() {
            out.notes.push(SourceNote::skipped(
                "codex",
                "codex",
                &shown,
                "no sessions or archived_sessions rollouts",
            ));
            return Ok(out);
        }
        let parsed: Vec<Result<RolloutAgg>> =
            files.par_iter().map(|p| parse_file(p, ctx)).collect();
        let mut unreadable = 0u64;
        let mut bad_lines = 0u64;
        for res in parsed {
            let Ok(agg) = res else {
                unreadable += 1;
                continue;
            };
            bad_lines += agg.bad_lines;
            if agg.timestamps.is_empty() {
                continue;
            }
            let mut gap = GapTracker::default();
            for ts in &agg.timestamps {
                let secs = gap.push(*ts, ctx.idle_cap_secs);
                out.activity.add_message(ctx, *ts, secs);
            }
            if !agg.automated {
                for ts in &agg.prompts {
                    out.activity.add_prompt(ctx, *ts);
                }
            }
            for (k, v) in &agg.tools {
                bump(&mut out.tools, k, *v);
            }
            let started = agg.timestamps[0];
            let model = agg.model.clone().unwrap_or_else(|| "unknown".into());
            out.add_model(&model, &agg.tokens, 1);
            out.activity.add_session(ctx, started, agg.tokens.total());
            out.sessions.push(SessionRec {
                origin: Some(Origin::Codex),
                platform: "codex".into(),
                profile: None,
                model: agg.model.clone(),
                provider: agg.provider.clone(),
                billing_mode: None,
                started_at: started,
                ended_at: agg.timestamps.last().copied(),
                active_secs: gap.total,
                messages: agg.messages,
                tool_calls: agg.tool_calls,
                tokens: agg.tokens,
                cost_status: CostStatus::Unknown,
                estimated_usd: None,
                actual_usd: None,
                project: agg.cwd.as_deref().and_then(|c| ctx.project_name(c)),
                is_child: false,
            });
        }
        let mut n = SourceNote::ok(
            "codex",
            "codex",
            &shown,
            out.sessions.len() as u64,
            files.len() as u64,
        );
        let mut parts = vec!["no cost data in Codex rollouts".to_string()];
        if unreadable > 0 || bad_lines > 0 {
            n.status = "partial".into();
            parts.push(format!(
                "{unreadable} unreadable file(s), {bad_lines} malformed line(s) skipped"
            ));
        }
        n.note = Some(parts.join("; "));
        out.notes.push(n);
        Ok(out)
    }
}
