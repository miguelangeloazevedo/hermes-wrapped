//! hermes-wrapped CLI.

use anyhow::{Context as _, Result};
use clap::Parser;
use std::path::PathBuf;
use std::time::Instant;

use hermes_wrapped::context::{Context, Tz};
use hermes_wrapped::sources::{self, expand_home, SourceOptions};
use hermes_wrapped::{demo, render, stats};

#[derive(Parser, Debug)]
#[command(
    name = "hermes-wrapped",
    version,
    about = "Your year with AI agents, wrapped."
)]
struct Cli {
    /// Calendar year to wrap (local time).
    #[arg(long, default_value_t = default_year())]
    year: i32,
    /// Name shown on the cover.
    #[arg(long)]
    name: Option<String>,
    /// Output directory (default ~/hermes-wrapped).
    #[arg(long)]
    out: Option<PathBuf>,
    /// Hermes home (default ~/.hermes).
    #[arg(long)]
    hermes_home: Option<PathBuf>,
    /// Claude Code dir, repeatable (default ~/.claude plus every ~/.claude-* dir with a projects folder).
    #[arg(long = "claude-dir")]
    claude_dirs: Vec<PathBuf>,
    /// Codex dir (default ~/.codex).
    #[arg(long)]
    codex_dir: Option<PathBuf>,
    /// Skip Claude Code sources.
    #[arg(long)]
    no_claude: bool,
    /// Skip Codex sources.
    #[arg(long)]
    no_codex: bool,
    /// Do not open the page when done.
    #[arg(long)]
    no_open: bool,
    /// Write only the JSON stats, no HTML.
    #[arg(long)]
    json_only: bool,
    /// Include a short first-prompt slide (off by default).
    #[arg(long)]
    show_first_prompt: bool,
    /// Render a fully synthetic dataset; reads no sources.
    #[arg(long)]
    demo: bool,
    /// Publishable output: drop project, profile, skill and board names,
    /// source paths and the first prompt; keep every count.
    #[arg(long)]
    public: bool,
}

fn default_year() -> i32 {
    use chrono::Datelike;
    chrono::Local::now().year()
}

/// `~/.claude` plus every `~/.claude-*` folder that holds a `projects` dir
/// (people who keep several Claude Code accounts via CLAUDE_CONFIG_DIR).
fn default_claude_dirs(home: &std::path::Path) -> Vec<PathBuf> {
    let mut dirs = vec![home.join(".claude")];
    if let Ok(rd) = std::fs::read_dir(home) {
        let mut extra: Vec<PathBuf> = rd
            .flatten()
            .filter(|e| {
                let n = e.file_name();
                let n = n.to_string_lossy();
                n.starts_with(".claude-") && e.path().join("projects").is_dir()
            })
            .map(|e| e.path())
            .collect();
        extra.sort();
        dirs.extend(extra);
    }
    dirs
}

fn home_dir() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is not set")
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let started = Instant::now();
    let home = home_dir()?;
    let fix = |p: &PathBuf| expand_home(p, &home);

    let hermes_home = cli
        .hermes_home
        .as_ref()
        .map(fix)
        .unwrap_or_else(|| home.join(".hermes"));
    let claude_dirs = if cli.no_claude {
        Vec::new()
    } else if cli.claude_dirs.is_empty() {
        default_claude_dirs(&home)
    } else {
        cli.claude_dirs.iter().map(fix).collect()
    };
    let codex_dir = if cli.no_codex {
        None
    } else {
        Some(
            cli.codex_dir
                .as_ref()
                .map(fix)
                .unwrap_or_else(|| home.join(".codex")),
        )
    };
    let out_dir = cli
        .out
        .as_ref()
        .map(fix)
        .unwrap_or_else(|| home.join("hermes-wrapped"));

    let mut ctx = Context::new(cli.year, Tz::Local, home.clone());
    ctx.name = cli.name.clone();
    ctx.show_first_prompt = cli.show_first_prompt;

    let wrapped = if cli.demo {
        // Synthetic data never carries a first prompt.
        ctx.show_first_prompt = false;
        stats::compute(&ctx, demo::collect(&ctx))
    } else {
        let readers = sources::discover(&SourceOptions {
            hermes_home,
            claude_dirs,
            codex_dir,
        });
        hermes_wrapped::build(&ctx, &readers)?
    };
    // Demo output gets its own file names so it never replaces a real run.
    let stem = if cli.demo {
        format!("hermes-wrapped-demo-{}", cli.year)
    } else if cli.public {
        format!("hermes-wrapped-public-{}", cli.year)
    } else {
        format!("hermes-wrapped-{}", cli.year)
    };

    std::fs::create_dir_all(&out_dir).with_context(|| format!("create {}", out_dir.display()))?;
    let json_path = out_dir.join(format!("{stem}.json"));
    let mut doc = serde_json::to_value(&wrapped)?;
    if cli.public {
        hermes_wrapped::public::redact(&mut doc);
    }
    let json = serde_json::to_string_pretty(&doc)?;
    std::fs::write(&json_path, json).with_context(|| format!("write {}", json_path.display()))?;

    let s = &wrapped.sources;
    let hours = wrapped.hours.as_ref().map(|h| h.total).unwrap_or(0.0);
    let tokens = wrapped.tokens.as_ref().map(|t| t.totals.total).unwrap_or(0);
    let persona = wrapped
        .personality
        .as_ref()
        .map(|p| p.primary.name)
        .unwrap_or("-");
    println!(
        "hermes-wrapped {}: {} sessions ({} hermes, {} claude, {} codex), {:.1} h, {} tokens, {} | {} sources, {} skipped | {:.1}s",
        cli.year,
        s.total_sessions,
        s.hermes_sessions,
        s.claude_sessions,
        s.codex_sessions,
        hours,
        tokens,
        persona,
        s.scanned,
        s.skipped,
        started.elapsed().as_secs_f64()
    );
    println!("json: {}", json_path.display());
    if !cli.json_only {
        let html_path = out_dir.join(format!("{stem}.html"));
        let html = render::render_json(&doc)?;
        std::fs::write(&html_path, html)
            .with_context(|| format!("write {}", html_path.display()))?;
        println!("html: {}", html_path.display());
        if !cli.no_open {
            open_page(&html_path);
        }
    }
    Ok(())
}

/// Hand the page to the system browser. Failure is not an error: the path is
/// already printed.
fn open_page(path: &std::path::Path) {
    let cmd = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    if let Err(e) = std::process::Command::new(cmd).arg(path).spawn() {
        eprintln!("open: {e}");
    }
}
