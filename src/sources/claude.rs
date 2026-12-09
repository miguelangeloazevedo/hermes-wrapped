//! Claude Code reader: `<dir>/projects/**/*.jsonl` for each configured
//! Claude dir. Each JSONL file is one session (sidechain files under
//! `subagents/` count as delegated child sessions). Only metadata fields are
//! deserialised: timestamps, model, usage, tool names and skill names.

use anyhow::Result;
use rayon::prelude::*;
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

use super::{is_sensitive, Reader};
use crate::context::{parse_rfc3339, Context, GapTracker};
use crate::model::{bump, Collected, CostStatus, Origin, SessionRec, SourceNote, Tokens};

pub struct ClaudeReader {
    pub dir: PathBuf,
}

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "type")]
    kind: Option<String>,
    timestamp: Option<String>,
    cwd: Option<String>,
    #[serde(rename = "isSidechain")]
    is_sidechain: Option<bool>,
    #[serde(rename = "isMeta")]
    is_meta: Option<bool>,
    message: Option<Msg>,
    #[serde(rename = "totalCostUSD")]
    total_cost_usd: Option<f64>,
}

#[derive(Deserialize)]
struct Msg {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
    content: Option<Content>,
}

#[derive(Deserialize, Default)]
struct Usage {
    #[serde(default)]
    input_tokens: Option<u64>,
    #[serde(default)]
    output_tokens: Option<u64>,
    #[serde(default)]
    cache_read_input_tokens: Option<u64>,
    #[serde(default)]
    cache_creation_input_tokens: Option<u64>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Blocks(Vec<Block>),
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: Option<String>,
    name: Option<String>,
    input: Option<SkillInput>,
}

#[derive(Deserialize)]
struct SkillInput {
    skill: Option<String>,
}

/// Aggregate of one session file.
#[derive(Default)]
pub struct FileAgg {
    pub timestamps: Vec<f64>,
    pub prompts: Vec<f64>,
    pub tokens: Tokens,
    pub model_tokens: BTreeMap<String, Tokens>,
    pub tools: BTreeMap<String, u64>,
    pub skills: BTreeMap<String, u64>,
    pub tool_calls: u64,
    pub messages: u64,
    pub cwd: Option<String>,
    pub sidechain: bool,
    pub cost_usd: Option<f64>,
    pub bad_lines: u64,
}

/// Parse one Claude Code session file, keeping only in-year events.
pub fn parse_file(path: &Path, ctx: &Context) -> Result<FileAgg> {
    let f = std::fs::File::open(path)?;
    let reader = BufReader::with_capacity(1 << 16, f);
    let mut agg = FileAgg::default();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let in_subagents = path.components().any(|c| c.as_os_str() == "subagents");
    agg.sidechain = in_subagents;
    for line in reader.lines() {
        let Ok(line) = line else {
            agg.bad_lines += 1;
            continue;
        };
        // Cheap prefilter: only user, assistant and cost-state records matter.
        if !(line.contains("\"user\"")
            || line.contains("\"assistant\"")
            || line.contains("\"cost-state\""))
        {
            continue;
        }
        let Ok(l) = serde_json::from_str::<Line>(&line) else {
            agg.bad_lines += 1;
            continue;
        };
        let kind = l.kind.as_deref().unwrap_or("");
        if kind == "cost-state" {
            if let Some(c) = l.total_cost_usd {
                agg.cost_usd = Some(c);
            }
            continue;
        }
        if kind != "user" && kind != "assistant" {
            continue;
        }
        let Some(ts) = l.timestamp.as_deref().and_then(parse_rfc3339) else {
            continue;
        };
        if !ctx.in_year(ts) {
            continue;
        }
        if l.is_sidechain == Some(true) {
            agg.sidechain = true;
        }
        if agg.cwd.is_none() {
            agg.cwd = l.cwd.clone();
        }
        agg.timestamps.push(ts);
        let Some(msg) = l.message else { continue };
        if kind == "user" {
            let is_prompt = l.is_meta != Some(true)
                && match &msg.content {
                    Some(Content::Text(t)) => !t.trim().is_empty(),
                    Some(Content::Blocks(b)) => {
                        b.iter().any(|x| x.kind.as_deref() == Some("text"))
                            && !b.iter().any(|x| x.kind.as_deref() == Some("tool_result"))
                    }
                    None => false,
                };
            if is_prompt {
                agg.prompts.push(ts);
            }
            agg.messages += 1;
            continue;
        }
        // Assistant: one API message can be split over several lines that
        // repeat the same usage. Count usage and the message once per id.
        let first = match &msg.id {
            Some(id) => seen_ids.insert(id.clone()),
            None => true,
        };
        if let Some(Content::Blocks(blocks)) = &msg.content {
            for b in blocks {
                if b.kind.as_deref() != Some("tool_use") {
                    continue;
                }
                let name = b.name.clone().unwrap_or_else(|| "unknown".into());
                if name == "Skill" {
                    if let Some(s) = b.input.as_ref().and_then(|i| i.skill.as_deref()) {
                        bump(&mut agg.skills, s.trim(), 1);
                    }
                }
                bump(&mut agg.tools, &name, 1);
                agg.tool_calls += 1;
            }
        }
        if !first {
            continue;
        }
        agg.messages += 1;
        let model = msg.model.unwrap_or_default();
        if model.is_empty() || model.starts_with('<') {
            continue;
        }
        let u = msg.usage.unwrap_or_default();
        let t = Tokens {
            input: u.input_tokens.unwrap_or(0),
            output: u.output_tokens.unwrap_or(0),
            cache_read: u.cache_read_input_tokens.unwrap_or(0),
            cache_write: u.cache_creation_input_tokens.unwrap_or(0),
            reasoning: 0,
        };
        agg.tokens.add(&t);
        agg.model_tokens.entry(model).or_default().add(&t);
    }
    agg.timestamps
        .sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    Ok(agg)
}

pub fn session_files(projects: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = WalkDir::new(projects)
        .into_iter()
        .filter_entry(|e| !is_sensitive(e.path()) || e.depth() == 0)
        .flatten()
        .filter(|e| e.file_type().is_file() && e.path().extension().is_some_and(|x| x == "jsonl"))
        .map(|e| e.into_path())
        .collect();
    files.sort();
    files
}

impl Reader for ClaudeReader {
    fn kind(&self) -> &'static str {
        "claude"
    }
    fn label(&self) -> String {
        self.dir
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "claude".into())
    }
    fn path(&self) -> PathBuf {
        self.dir.clone()
    }

    fn read(&self, ctx: &Context) -> Result<Collected> {
        let mut out = Collected::default();
        let label = self.label();
        let projects = self.dir.join("projects");
        let shown = ctx.display_path(&projects);
        if !projects.is_dir() {
            out.notes.push(SourceNote::skipped(
                "claude",
                &label,
                &shown,
                "no projects folder",
            ));
            return Ok(out);
        }
        let files = session_files(&projects);
        let parsed: Vec<(PathBuf, Result<FileAgg>)> = files
            .par_iter()
            .map(|p| (p.clone(), parse_file(p, ctx)))
            .collect();
        let mut unreadable = 0u64;
        let mut bad_lines = 0u64;
        for (_path, res) in parsed {
            let agg = match res {
                Ok(a) => a,
                Err(_) => {
                    unreadable += 1;
                    continue;
                }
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
            if !agg.sidechain {
                for ts in &agg.prompts {
                    out.activity.add_prompt(ctx, *ts);
                }
            }
            let started = agg.timestamps[0];
            let ended = *agg.timestamps.last().unwrap_or(&started);
            let primary = agg
                .model_tokens
                .iter()
                .max_by_key(|(_, t)| t.output)
                .map(|(m, _)| m.clone());
            for (m, t) in &agg.model_tokens {
                out.add_model(m, t, 1);
            }
            for (k, v) in &agg.tools {
                bump(&mut out.tools, k, *v);
            }
            for (k, v) in &agg.skills {
                bump(&mut out.skills, k, *v);
            }
            out.activity.add_session(ctx, started, agg.tokens.total());
            out.sessions.push(SessionRec {
                origin: Some(Origin::ClaudeCode),
                platform: "claude-code".into(),
                profile: None,
                model: primary,
                provider: Some("anthropic".into()),
                billing_mode: None,
                started_at: started,
                ended_at: Some(ended),
                active_secs: gap.total,
                messages: agg.messages,
                tool_calls: agg.tool_calls,
                tokens: agg.tokens,
                cost_status: if agg.cost_usd.is_some() {
                    CostStatus::Estimated
                } else {
                    CostStatus::Unknown
                },
                estimated_usd: agg.cost_usd,
                actual_usd: None,
                project: agg.cwd.as_deref().and_then(|c| ctx.project_name(c)),
                is_child: agg.sidechain,
            });
        }
        let mut n = SourceNote::ok(
            "claude",
            &label,
            &shown,
            out.sessions.len() as u64,
            files.len() as u64,
        );
        if unreadable > 0 || bad_lines > 0 {
            n.status = "partial".into();
            n.note = Some(format!(
                "{unreadable} unreadable file(s), {bad_lines} malformed line(s) skipped"
            ));
        }
        out.notes.push(n);
        Ok(out)
    }
}
