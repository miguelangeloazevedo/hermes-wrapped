//! Fixture-based reader tests. Hermes and kanban fixtures are tiny synthetic
//! SQLite files created at test time; Claude and Codex fixtures are
//! synthetic JSONL under tests/fixtures. No real data.

use std::fs;
use std::path::{Path, PathBuf};

use hermes_wrapped::context::{Context, Tz};
use hermes_wrapped::model::{CostStatus, Origin};
use hermes_wrapped::sources::claude::ClaudeReader;
use hermes_wrapped::sources::codex::CodexReader;
use hermes_wrapped::sources::hermes::{
    discover_state_dbs, skill_names_from_tool_calls, CronReader, HermesDb, SkillsReader,
};
use hermes_wrapped::sources::kanban::discover_boards;
use hermes_wrapped::sources::{self, is_sensitive, Reader, SourceOptions};
use rusqlite::{params, Connection};

/// 2026-03-01T12:00:00Z.
const MAR1_NOON: f64 = 1_772_366_400.0;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

fn ctx() -> Context {
    Context::new(2026, Tz::Utc, PathBuf::from("/home/test"))
}

fn temp_home(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("hwrap-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// (session_id, role, tool_calls, tool_name, timestamp).
type MsgRow<'a> = (&'a str, &'a str, Option<&'a str>, Option<&'a str>, f64);

fn make_state_db(path: &Path, profile_rows: bool) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let c = Connection::open(path).unwrap();
    c.execute_batch(
        "CREATE TABLE sessions (id TEXT PRIMARY KEY, source TEXT, model TEXT, started_at REAL,
            ended_at REAL, message_count INTEGER, tool_call_count INTEGER, input_tokens INTEGER,
            output_tokens INTEGER, cache_read_tokens INTEGER, cache_write_tokens INTEGER,
            reasoning_tokens INTEGER, cwd TEXT, git_repo_root TEXT, billing_provider TEXT,
            billing_mode TEXT, estimated_cost_usd REAL, actual_cost_usd REAL, cost_status TEXT,
            parent_session_id TEXT, profile_name TEXT, title TEXT);
         CREATE TABLE messages (id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT, role TEXT,
            content TEXT, tool_calls TEXT, tool_name TEXT, timestamp REAL);
         CREATE INDEX idx_messages_session ON messages(session_id, timestamp);",
    )
    .unwrap();
    let ins = "INSERT INTO sessions VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,'t')";
    if profile_rows {
        c.execute(
            ins,
            params![
                "p1",
                "cli",
                "model-b",
                MAR1_NOON,
                MAR1_NOON + 60.0,
                2,
                0,
                1,
                2,
                0,
                0,
                0,
                "/home/test/dev/beta",
                None::<String>,
                "openrouter",
                None::<String>,
                0.5,
                0.25,
                "estimated",
                None::<String>,
                None::<String>
            ],
        )
        .unwrap();
        c.execute(
            "INSERT INTO messages (session_id, role, content, tool_calls, tool_name, timestamp) VALUES ('p1','user','x',NULL,NULL,?1)",
            params![MAR1_NOON],
        )
        .unwrap();
        return;
    }
    // s1: a human desktop session with 3 messages, a tool call and a skill load.
    c.execute(
        ins,
        params![
            "s1",
            "desktop",
            "model-a",
            MAR1_NOON,
            MAR1_NOON + 3600.0,
            4,
            2,
            100,
            50,
            1000,
            10,
            5,
            "/home/test/dev/alpha",
            "/home/test/dev/alpha",
            "anthropic",
            "subscription_included",
            2.0,
            None::<f64>,
            "included",
            None::<String>,
            "default"
        ],
    )
    .unwrap();
    // s2: a delegated subagent child with an estimated cost.
    c.execute(
        ins,
        params![
            "s2",
            "subagent",
            "model-a",
            MAR1_NOON + 100.0,
            MAR1_NOON + 200.0,
            2,
            1,
            10,
            5,
            0,
            0,
            0,
            "/home/test/.hermes/scratch",
            None::<String>,
            "anthropic",
            None::<String>,
            1.25,
            None::<f64>,
            "estimated",
            "s1",
            "default"
        ],
    )
    .unwrap();
    // s3: last year, must be excluded.
    c.execute(
        ins,
        params![
            "s3",
            "desktop",
            "model-z",
            1_700_000_000.0,
            None::<f64>,
            1,
            0,
            999,
            999,
            0,
            0,
            0,
            None::<String>,
            None::<String>,
            None::<String>,
            None::<String>,
            None::<f64>,
            None::<f64>,
            None::<String>,
            None::<String>,
            "default"
        ],
    )
    .unwrap();
    let calls = r#"[{"id":"c1","type":"function","function":{"name":"skill_view","arguments":"{\"name\":\"demo-skill\"}"}}]"#;
    let msgs: &[MsgRow] = &[
        ("s1", "user", None, None, MAR1_NOON),
        ("s1", "assistant", Some(calls), None, MAR1_NOON + 30.0),
        ("s1", "tool", None, Some("skill_view"), MAR1_NOON + 40.0),
        // A 2 hour gap: capped at 10 minutes.
        ("s1", "tool", None, Some("terminal"), MAR1_NOON + 7240.0),
        ("s2", "user", None, None, MAR1_NOON + 100.0),
        ("s2", "tool", None, Some("terminal"), MAR1_NOON + 160.0),
        ("s3", "user", None, None, 1_700_000_000.0),
    ];
    for (sid, role, tc, tn, ts) in msgs {
        c.execute(
            "INSERT INTO messages (session_id, role, content, tool_calls, tool_name, timestamp) VALUES (?1,?2,'synthetic',?3,?4,?5)",
            params![sid, role, tc, tn, ts],
        )
        .unwrap();
    }
}

fn make_kanban_db(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let c = Connection::open(path).unwrap();
    c.execute_batch(
        "CREATE TABLE tasks (id TEXT, title TEXT, status TEXT, created_at INTEGER, completed_at INTEGER);
         CREATE TABLE task_runs (id INTEGER, task_id TEXT, started_at INTEGER);",
    )
    .unwrap();
    let t = MAR1_NOON as i64;
    for (id, st, created, done) in [
        ("a", "done", t, Some(t + 10)),
        ("b", "blocked", t, None),
        ("c", "todo", t, None),
        ("d", "archived", 1_700_000_000, Some(1_700_000_100)),
    ] {
        c.execute(
            "INSERT INTO tasks VALUES (?1,'synthetic',?2,?3,?4)",
            params![id, st, created, done],
        )
        .unwrap();
    }
    c.execute("INSERT INTO task_runs VALUES (1,'a',?1)", params![t])
        .unwrap();
    c.execute("INSERT INTO task_runs VALUES (2,'a',?1)", params![t + 5])
        .unwrap();
}

#[test]
fn hermes_reader_aggregates_state_db() {
    let home = temp_home("hermes");
    make_state_db(&home.join("state.db"), false);
    let r = HermesDb {
        path: home.join("state.db"),
        profile: "default".into(),
    };
    let c = r.read(&ctx()).unwrap();
    assert_eq!(c.sessions.len(), 2, "s3 is last year");
    let s1 = c.sessions.iter().find(|s| s.platform == "desktop").unwrap();
    assert_eq!(s1.tokens.output, 50);
    assert_eq!(s1.tokens.cache_read, 1000);
    assert_eq!(s1.cost_status, CostStatus::Included);
    assert_eq!(s1.project.as_deref(), Some("alpha"));
    // 30 + 10 + capped 600.
    assert!((s1.active_secs - 640.0).abs() < 1e-6, "{}", s1.active_secs);
    let s2 = c
        .sessions
        .iter()
        .find(|s| s.platform == "subagent")
        .unwrap();
    assert!(s2.is_child);
    assert_eq!(s2.project, None, "dot-folder scratch is not a project");
    assert_eq!(c.tools.get("terminal"), Some(&2));
    assert_eq!(c.tools.get("skill_view"), Some(&1));
    assert_eq!(c.skills.get("demo-skill"), Some(&1));
    // Only the human prompt of s1 counts; the subagent prompt does not.
    assert_eq!(c.activity.prompt_hours.iter().sum::<u64>(), 1);
    assert_eq!(c.activity.prompt_hours[12], 1);
    assert_eq!(c.notes[0].status, "ok");
    assert_eq!(c.notes[0].sessions, 2);
    // The source file is untouched by the read-only open.
    assert!(!home.join("state.db-wal").exists());
}

#[test]
fn hermes_discovers_profile_dbs() {
    let home = temp_home("profiles");
    make_state_db(&home.join("state.db"), false);
    make_state_db(&home.join("profiles").join("coder").join("state.db"), true);
    let dbs = discover_state_dbs(&home);
    let labels: Vec<_> = dbs.iter().map(|d| d.profile.as_str()).collect();
    assert_eq!(labels, ["default", "coder"]);
    let c = dbs[1].read(&ctx()).unwrap();
    assert_eq!(c.sessions.len(), 1);
    // profile_name is NULL in the row: falls back to the profile dir name.
    assert_eq!(c.sessions[0].profile.as_deref(), Some("coder"));
    assert_eq!(c.sessions[0].cost_status, CostStatus::Actual);
}

#[test]
fn missing_sources_are_skipped_not_errors() {
    let home = temp_home("missing");
    let c = HermesDb {
        path: home.join("state.db"),
        profile: "default".into(),
    }
    .read(&ctx())
    .unwrap();
    assert_eq!(c.notes[0].status, "skipped");
    let c = ClaudeReader {
        dir: home.join(".claude"),
    }
    .read(&ctx())
    .unwrap();
    assert_eq!(c.notes[0].status, "skipped");
    let c = CodexReader {
        dir: home.join(".codex"),
    }
    .read(&ctx())
    .unwrap();
    assert_eq!(c.notes[0].status, "skipped");
    let c = CronReader {
        hermes_home: home.clone(),
    }
    .read(&ctx())
    .unwrap();
    assert_eq!(c.notes[0].status, "skipped");
    assert!(c.cron.is_none());
}

#[test]
fn skill_names_parse_from_tool_calls() {
    let js = r#"[{"function":{"name":"skill_view","arguments":"{\"name\":\"a\"}"}},
                {"function":{"name":"terminal","arguments":"{}"}},
                {"function":{"name":"skill_view","arguments":{"name":"b"}}}]"#;
    assert_eq!(skill_names_from_tool_calls(js), ["a", "b"]);
    assert!(skill_names_from_tool_calls("not json").is_empty());
}

#[test]
fn kanban_reader_counts_boards() {
    let home = temp_home("kanban");
    make_kanban_db(&home.join("kanban.db"));
    let bdir = home.join("kanban").join("boards").join("demo");
    make_kanban_db(&bdir.join("kanban.db"));
    fs::write(
        bdir.join("board.json"),
        r#"{"slug":"demo","name":"Demo board"}"#,
    )
    .unwrap();
    let boards = discover_boards(&home);
    assert_eq!(boards.len(), 2);
    assert_eq!(boards[1].board, "Demo board");
    let c = boards[0].read(&ctx()).unwrap();
    let b = &c.boards[0];
    assert_eq!(b.cards_total, 4);
    assert_eq!(b.created, 3);
    assert_eq!(b.done, 1);
    assert_eq!(b.blocked, 1);
    assert_eq!(b.open, 1, "blocked is counted separately");
    assert_eq!(b.runs, 2);
}

#[test]
fn claude_reader_parses_jsonl() {
    let c = ClaudeReader {
        dir: fixtures().join("claude"),
    }
    .read(&ctx())
    .unwrap();
    assert_eq!(c.sessions.len(), 2);
    let main = c.sessions.iter().find(|s| !s.is_child).unwrap();
    assert_eq!(main.origin, Some(Origin::ClaudeCode));
    // m1 counted once despite two lines; m3 is synthetic.
    assert_eq!(main.tokens.input, 10);
    assert_eq!(main.tokens.output, 27);
    assert_eq!(main.tokens.cache_read, 100);
    assert_eq!(main.tokens.cache_write, 5);
    assert_eq!(main.tool_calls, 2);
    assert_eq!(main.model.as_deref(), Some("claude-test"));
    assert_eq!(main.project.as_deref(), Some("demo"));
    assert_eq!(main.estimated_usd, Some(1.5));
    // 60 + 5 + 55 + capped 600 + 60.
    assert!(
        (main.active_secs - 780.0).abs() < 1e-6,
        "{}",
        main.active_secs
    );
    assert_eq!(c.skills.get("demo-skill"), Some(&1));
    assert_eq!(c.tools.get("Read"), Some(&1));
    // The sidechain prompt is not a human prompt.
    assert_eq!(c.activity.prompt_hours.iter().sum::<u64>(), 1);
    assert_eq!(c.notes[0].status, "partial", "one malformed line");
    let m = c.model_usage.get("claude-test").unwrap();
    assert_eq!(m.sessions, 2);
    assert!(!c.model_usage.contains_key("<synthetic>"));
}

#[test]
fn codex_reader_parses_rollouts() {
    let c = CodexReader {
        dir: fixtures().join("codex"),
    }
    .read(&ctx())
    .unwrap();
    assert_eq!(c.sessions.len(), 1);
    let s = &c.sessions[0];
    assert_eq!(s.model.as_deref(), Some("gpt-test"));
    assert_eq!(s.provider.as_deref(), Some("openai"));
    assert_eq!(s.tokens.input, 500);
    assert_eq!(s.tokens.cache_read, 1500);
    assert_eq!(s.tokens.output, 80);
    assert_eq!(s.tokens.reasoning, 20);
    assert_eq!(s.tool_calls, 2);
    assert_eq!(s.project.as_deref(), Some("codexproj"));
    assert!((s.active_secs - 39.0).abs() < 1e-6, "{}", s.active_secs);
    assert_eq!(c.tools.get("exec"), Some(&1));
    // codex exec turns are machine-written: no clock prompts.
    assert_eq!(c.activity.prompt_hours.iter().sum::<u64>(), 0);
}

#[test]
fn cron_and_skills_readers() {
    let home = temp_home("cronskills");
    fs::create_dir_all(home.join("cron")).unwrap();
    fs::write(
        home.join("cron").join("jobs.json"),
        r#"{"jobs":[{"id":"a","enabled":true,"prompt":"synthetic"},{"id":"b","enabled":false}]}"#,
    )
    .unwrap();
    for d in [
        "skills/a",
        "skills/cat/b",
        "skills/secrets/hidden",
        "profiles/x/skills/a",
    ] {
        fs::create_dir_all(home.join(d)).unwrap();
        fs::write(home.join(d).join("SKILL.md"), "---\nname: synthetic\n---\n").unwrap();
    }
    let c = CronReader {
        hermes_home: home.clone(),
    }
    .read(&ctx())
    .unwrap();
    let cron = c.cron.unwrap();
    assert_eq!((cron.jobs, cron.enabled), (2, 1));
    let s = SkillsReader { hermes_home: home }.read(&ctx()).unwrap();
    assert_eq!(
        s.skills_installed,
        Some(2),
        "a (deduped) and b; secrets/ skipped"
    );
}

#[test]
fn sensitive_paths_are_refused() {
    for p in [
        "/x/auth.json",
        "/x/secrets/a",
        "/x/vault/b",
        "/x/mcp-tokens/c",
        "/x/.env",
        "/x/api_key.txt",
        "/x/my-token.json",
    ] {
        assert!(is_sensitive(Path::new(p)), "{p}");
    }
    assert!(!is_sensitive(Path::new("/x/projects/a.jsonl")));
}

#[test]
fn end_to_end_stats_document() {
    let home = temp_home("e2e");
    make_state_db(&home.join("state.db"), false);
    make_kanban_db(&home.join("kanban.db"));
    let readers = sources::discover(&SourceOptions {
        hermes_home: home.clone(),
        claude_dirs: vec![fixtures().join("claude"), home.join(".claude-missing")],
        codex_dir: Some(fixtures().join("codex")),
    });
    let w = hermes_wrapped::build(&ctx(), &readers).unwrap();
    let v = serde_json::to_value(&w).unwrap();
    assert_eq!(v["sources"]["total_sessions"], 5);
    assert_eq!(v["sources"]["hermes_sessions"], 2);
    assert_eq!(v["sources"]["claude_sessions"], 2);
    assert_eq!(v["sources"]["codex_sessions"], 1);
    assert!(v["sources"]["skipped"].as_u64().unwrap() >= 1);
    // Output tokens: hermes 50 + 5, claude 27 + 2, codex 80.
    assert_eq!(v["tokens"]["output"], 164);
    assert_eq!(v["models"]["top"]["model"], "model-a");
    assert_eq!(v["activity"]["active_days"], 2);
    assert_eq!(v["kanban"]["done"], 1);
    assert_eq!(v["cost"]["included_sessions"], 1);
    assert_eq!(v["cost"]["estimated_usd"], 2.75);
    assert!(v["first_prompt"].is_null(), "off by default");
    assert!(v["personality"]["primary"]["key"].is_string());
    let names: Vec<&str> = v["projects"]["top"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"alpha") && names.contains(&"demo"));
    // Empty sections are null, not zero-filled.
    let empty = hermes_wrapped::build(&ctx(), &[]).unwrap();
    let e = serde_json::to_value(&empty).unwrap();
    assert!(e["tokens"].is_null() && e["clock"].is_null() && e["kanban"].is_null());
}

#[test]
fn year_bounds_and_project_rules() {
    let c = ctx();
    assert!(c.in_year(MAR1_NOON));
    assert!(!c.in_year(1_767_225_599.0));
    assert!(c.in_year(1_767_225_600.0));
    assert_eq!(c.project_name("/home/test"), None);
    assert_eq!(c.project_name("/home/test/.hermes/x"), None);
    assert_eq!(c.project_name("/tmp/foo"), None);
    assert_eq!(c.project_name("/home/test/dev/app/"), Some("app".into()));
}
