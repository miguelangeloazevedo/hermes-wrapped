//! `--public`: strip every named list from the stats document so the deck can
//! be published. Counts, hours, tokens, models, tools, clock and personality
//! stay; project, repo, profile, skill and board names, source paths and the
//! first prompt go.

use serde_json::Value;

/// Arrays of named rows that are emptied in public mode.
const NAMED_LISTS: &[&str] = &[
    "/projects/top",
    "/profiles/top",
    "/skills/top",
    "/kanban/boards",
];

/// Single named fields that are nulled in public mode.
const NAMED_FIELDS: &[&str] = &["/kanban/busiest_board", "/first_prompt"];

/// Per-source note fields that can hold a folder name or path.
const NOTE_FIELDS: &[&str] = &["source", "path", "note"];

pub fn redact(v: &mut Value) {
    for p in NAMED_LISTS {
        if let Some(x) = v.pointer_mut(p) {
            *x = Value::Array(Vec::new());
        }
    }
    for p in NAMED_FIELDS {
        if let Some(x) = v.pointer_mut(p) {
            *x = Value::Null;
        }
    }
    if let Some(Value::Array(notes)) = v.pointer_mut("/sources/notes") {
        for n in notes.iter_mut() {
            if let Value::Object(m) = n {
                for f in NOTE_FIELDS {
                    m.remove(*f);
                }
            }
        }
    }
    if let Some(Value::Object(meta)) = v.pointer_mut("/meta") {
        meta.insert("public".into(), Value::Bool(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn named_lists_go_counts_stay() {
        let mut v = json!({
            "meta": {"name": "Alex"},
            "projects": {"distinct": 4, "top": [{"name": "secret-client", "agent_hours": 3.0}]},
            "profiles": {"distinct": 2, "top": [{"profile": "lawyer", "sessions": 1}]},
            "skills": {"distinct_used": 1, "top": [{"name": "client-skill", "count": 1}]},
            "kanban": {"created": 9, "busiest_board": "Client build", "boards": [{"board": "Client build", "created": 9}]},
            "first_prompt": {"text": "hello", "date": "2026-01-01"},
            "sources": {"total_sessions": 5, "notes": [{"kind": "claude", "source": ".claude-work", "path": "~/.claude-work/projects", "status": "ok", "sessions": 5}]}
        });
        redact(&mut v);
        let s = v.to_string();
        for needle in [
            "secret-client",
            "lawyer",
            "client-skill",
            "Client build",
            "hello",
            ".claude-work",
        ] {
            assert!(!s.contains(needle), "{needle} leaked");
        }
        assert_eq!(v.pointer("/projects/distinct"), Some(&json!(4)));
        assert_eq!(v.pointer("/kanban/created"), Some(&json!(9)));
        assert_eq!(v.pointer("/sources/notes/0/sessions"), Some(&json!(5)));
        assert_eq!(v.pointer("/meta/public"), Some(&json!(true)));
    }
}
