//! Kanban boards: `~/.hermes/kanban.db` (the default board) and every
//! `~/.hermes/kanban/boards/<slug>/kanban.db`. Only counts are read, never
//! card titles or bodies.

use anyhow::Result;
use rusqlite::params;
use serde::Deserialize;
use std::path::{Path, PathBuf};

use super::{open_ro, table_columns, Reader};
use crate::context::Context;
use crate::model::{bump, BoardStats, Collected, SourceNote};

#[derive(Debug, Clone)]
pub struct KanbanBoard {
    pub path: PathBuf,
    pub board: String,
}

#[derive(Deserialize)]
struct BoardJson {
    name: Option<String>,
}

/// Board name: `default` for the root DB, else `board.json` `name`, else the
/// board folder name.
fn board_name(dir: &Path) -> String {
    let slug = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "board".into());
    std::fs::read_to_string(dir.join("board.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<BoardJson>(&s).ok())
        .and_then(|b| b.name)
        .filter(|n| !n.trim().is_empty())
        .unwrap_or(slug)
}

pub fn discover_boards(hermes_home: &Path) -> Vec<KanbanBoard> {
    let mut out = vec![KanbanBoard {
        path: hermes_home.join("kanban.db"),
        board: "default".into(),
    }];
    let mut boards = Vec::new();
    if let Ok(rd) = std::fs::read_dir(hermes_home.join("kanban").join("boards")) {
        for e in rd.flatten() {
            let p = e.path().join("kanban.db");
            if p.is_file() {
                boards.push(KanbanBoard {
                    board: board_name(&e.path()),
                    path: p,
                });
            }
        }
    }
    boards.sort_by(|a, b| a.board.cmp(&b.board));
    out.extend(boards);
    out
}

impl Reader for KanbanBoard {
    fn kind(&self) -> &'static str {
        "kanban"
    }
    fn label(&self) -> String {
        self.board.clone()
    }
    fn path(&self) -> PathBuf {
        self.path.clone()
    }

    fn read(&self, ctx: &Context) -> Result<Collected> {
        let mut out = Collected::default();
        let shown = ctx.display_path(&self.path);
        if !self.path.is_file() {
            out.notes.push(SourceNote::skipped(
                "kanban",
                &self.board,
                &shown,
                "not found",
            ));
            return Ok(out);
        }
        let conn = open_ro(&self.path)?;
        let cols = table_columns(&conn, "tasks")?;
        if cols.is_empty() {
            out.notes.push(SourceNote::skipped(
                "kanban",
                &self.board,
                &shown,
                "no tasks table",
            ));
            return Ok(out);
        }
        let completed = if cols.iter().any(|c| c == "completed_at") {
            "completed_at"
        } else {
            "NULL"
        };
        let mut st = BoardStats {
            board: self.board.clone(),
            ..Default::default()
        };
        let (start, end) = (ctx.start_ts as i64, ctx.end_ts as i64);
        let sql = format!("SELECT status, created_at, {completed} FROM tasks");
        let mut stmt = conn.prepare(&sql)?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let status: String = r.get::<_, Option<String>>(0)?.unwrap_or_default();
            let created: Option<i64> = r.get::<_, Option<f64>>(1)?.map(|v| v as i64);
            let done_at: Option<i64> = r.get::<_, Option<f64>>(2)?.map(|v| v as i64);
            st.cards_total += 1;
            let in_year = |t: Option<i64>| t.is_some_and(|t| t >= start && t < end);
            if in_year(created) {
                st.created += 1;
            }
            if in_year(done_at) && matches!(status.as_str(), "done" | "archived") {
                st.done += 1;
            }
            match status.as_str() {
                "blocked" => st.blocked += 1,
                "done" | "archived" => {}
                _ => st.open += 1,
            }
            bump(&mut st.status_counts, &status, 1);
        }
        if !table_columns(&conn, "task_runs")?.is_empty() {
            let rcols = table_columns(&conn, "task_runs")?;
            if rcols.iter().any(|c| c == "started_at") {
                st.runs = conn.query_row(
                    "SELECT count(*) FROM task_runs WHERE started_at >= ?1 AND started_at < ?2",
                    params![start, end],
                    |r| r.get::<_, i64>(0),
                )? as u64;
            }
        }
        out.notes.push(SourceNote::ok(
            "kanban",
            &self.board,
            &shown,
            0,
            st.cards_total,
        ));
        out.boards.push(st);
        Ok(out)
    }
}
