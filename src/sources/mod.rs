//! Pluggable source readers. Every reader is read-only: SQLite databases are
//! opened with `mode=ro` (falling back to `immutable=1`) and `query_only`.

pub mod claude;
pub mod codex;
pub mod hermes;
pub mod kanban;

use anyhow::{Context as _, Result};
use rusqlite::{Connection, OpenFlags};
use std::path::{Path, PathBuf};

use crate::context::Context;
use crate::model::Collected;

/// One data source. A reader whose source is missing returns a `Collected`
/// holding a single "skipped" note instead of an error.
pub trait Reader: Send + Sync {
    /// Source family: hermes, kanban, claude, codex, cron, skills.
    fn kind(&self) -> &'static str;
    /// Human label, e.g. the profile or board name.
    fn label(&self) -> String;
    fn path(&self) -> PathBuf;
    fn read(&self, ctx: &Context) -> Result<Collected>;
}

/// Options that decide which readers are built.
#[derive(Debug, Clone)]
pub struct SourceOptions {
    pub hermes_home: PathBuf,
    pub claude_dirs: Vec<PathBuf>,
    pub codex_dir: Option<PathBuf>,
}

/// Build the full reader list for a Hermes home plus Claude and Codex dirs.
pub fn discover(opts: &SourceOptions) -> Vec<Box<dyn Reader>> {
    let mut readers: Vec<Box<dyn Reader>> = Vec::new();
    for db in hermes::discover_state_dbs(&opts.hermes_home) {
        readers.push(Box::new(db));
    }
    for b in kanban::discover_boards(&opts.hermes_home) {
        readers.push(Box::new(b));
    }
    readers.push(Box::new(hermes::CronReader {
        hermes_home: opts.hermes_home.clone(),
    }));
    readers.push(Box::new(hermes::SkillsReader {
        hermes_home: opts.hermes_home.clone(),
    }));
    for d in &opts.claude_dirs {
        readers.push(Box::new(claude::ClaudeReader { dir: d.clone() }));
    }
    if let Some(d) = &opts.codex_dir {
        readers.push(Box::new(codex::CodexReader { dir: d.clone() }));
    }
    readers
}

fn uri_escape(p: &Path) -> String {
    let s = p.to_string_lossy();
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '%' => out.push_str("%25"),
            '?' => out.push_str("%3f"),
            '#' => out.push_str("%23"),
            _ => out.push(ch),
        }
    }
    out
}

/// Open a SQLite database strictly read-only. Tries `mode=ro` first and falls
/// back to `immutable=1` when the WAL cannot be read (for example locked).
pub fn open_ro(path: &Path) -> Result<Connection> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let base = uri_escape(path);
    let try_open = |uri: String| -> Result<Connection> {
        let c = Connection::open_with_flags(&uri, flags)
            .with_context(|| format!("open {}", path.display()))?;
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        c.pragma_update(None, "query_only", true)?;
        c.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })?;
        Ok(c)
    };
    match try_open(format!("file:{base}?mode=ro")) {
        Ok(c) => Ok(c),
        Err(_) => try_open(format!("file:{base}?mode=ro&immutable=1")),
    }
}

/// Column names of a table (empty when the table does not exist).
pub fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info(\"{table}\")"))?;
    let cols = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(cols)
}

pub fn has_index(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT count(*) FROM sqlite_master WHERE type='index' AND name=?1",
        [name],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n > 0)
    .unwrap_or(false)
}

/// Directory names that must never be descended into.
const SECRET_DIRS: &[&str] = &["secrets", "vault", "mcp-tokens", ".env"];

/// True for paths the tool must never open: credential stores, secret
/// folders and any file whose name mentions a token or key.
pub fn is_sensitive(path: &Path) -> bool {
    for c in path.components() {
        let s = c.as_os_str().to_string_lossy().to_lowercase();
        if SECRET_DIRS.contains(&s.as_str()) {
            return true;
        }
    }
    let Some(name) = path.file_name() else {
        return false;
    };
    let name = name.to_string_lossy().to_lowercase();
    name == "auth.json"
        || name.starts_with(".env")
        || name.contains("token")
        || name.contains("key")
        || name.contains("secret")
}

/// Expand a leading `~` with the given home.
pub fn expand_home(p: &Path, home: &Path) -> PathBuf {
    match p.strip_prefix("~") {
        Ok(rest) => home.join(rest),
        Err(_) => p.to_path_buf(),
    }
}
