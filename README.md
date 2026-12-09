# Hermes Wrapped

**Your year with your AI agents, told like Spotify Wrapped.**

[![CI](https://github.com/miguelangeloazevedo/hermes-wrapped/actions/workflows/ci.yml/badge.svg)](https://github.com/miguelangeloazevedo/hermes-wrapped/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/miguelangeloazevedo/hermes-wrapped)](https://github.com/miguelangeloazevedo/hermes-wrapped/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

![Hermes Wrapped slides: cover, hours, top model, tokens, personality and the share card](docs/hero.png)

<sub>Screenshots use the built-in `--demo` dataset, not real data.</sub>

Hermes Wrapped is a single Rust binary that reads the history of a whole [Hermes Agent](https://hermes-agent.nousresearch.com/docs) setup (every profile, kanban board, cron job and skill), plus Claude Code and Codex sessions if you have them. It turns that history into an 18-slide story you tap through: hours, top model, tokens, cost, your busiest projects, your agent clock, your biggest day and your agent personality. It ends with a shareable 1080x1920 card.

Everything runs locally and read-only. Nothing is uploaded.

## Contents

- [Features](#features)
- [Quick start](#quick-start)
- [Usage](#usage)
- [What it reads](#what-it-reads)
- [Output](#output)
- [How the numbers are computed](#how-the-numbers-are-computed)
- [Privacy and safety](#privacy-and-safety)
- [FAQ](#faq)
- [Contributing](#contributing)
- [Licence and credits](#licence-and-credits)

## Features

- **One whole setup, not one tool.** It covers Hermes sessions across all profiles, kanban boards, cron, skills, every Claude Code config dir and Codex.
- **18 slides.** Cover, sources, activity calendar, hours, top model, providers, tokens, cost, profiles, skills, projects, tools, kanban, clock, biggest day, platforms, personality and the share card. Slides with no data are skipped.
- **Honest hours.** "Hours with AI" is wall-clock time, with parallel sessions merged so they count once. "Agent-hours" counts each session separately and is shown next to it.
- **Motion by default.** Every slide has a choreographed entrance, numbers count up, and shapes spin and morph. If your system is set to reduce motion, it shows calm fades instead.
- **One offline file.** The HTML embeds its CSS, JS, fonts and images. You can open it again any time, even without a network.
- **Anonymous share card.** It is 1080x1920 in four colourways. It holds only counts, hours, model names and your personality.
- **Fast.** About 20 seconds over a 12 GB Hermes `state.db` with 17 kanban boards on an Apple M-series laptop.

## Quick start

### Download a binary

Grab the latest build for your platform from [Releases](https://github.com/miguelangeloazevedo/hermes-wrapped/releases), unpack it and run it:

```sh
tar -xzf hermes-wrapped-v0.2.0-aarch64-apple-darwin.tar.gz
cd hermes-wrapped-v0.2.0-aarch64-apple-darwin
./hermes-wrapped
```

On macOS, a binary downloaded with a browser may be quarantined. Clear it with `xattr -d com.apple.quarantine ./hermes-wrapped`.

### Build from source

You need a stable Rust toolchain ([rustup.rs](https://rustup.rs)). SQLite is bundled, so no system library is needed.

```sh
cargo install --git https://github.com/miguelangeloazevedo/hermes-wrapped
hermes-wrapped
```

Or from a clone:

```sh
git clone https://github.com/miguelangeloazevedo/hermes-wrapped.git
cd hermes-wrapped
cargo build --release
./target/release/hermes-wrapped
```

Want to see it without your own data? Run `hermes-wrapped --demo`.

## Usage

```sh
hermes-wrapped                          # this year, opens the deck in your browser
hermes-wrapped --year 2026 --name Alex  # pick the year and the name on the cover
hermes-wrapped --demo                   # synthetic data, reads nothing
hermes-wrapped --json-only --no-open    # stats JSON only, no browser
hermes-wrapped --public                 # a version you can publish: counts only, no names
```

It prints a one-line summary. Unless `--no-open` or `--json-only` is set, it then opens the deck. Navigate with tap or click (the left third goes back), arrow keys, Page Up/Down, Home/End or swipe.

| Flag | Effect |
|---|---|
| `--year N` | Calendar year to report (default: current year) |
| `--name TEXT` | Name on the cover slide |
| `--out DIR` | Output folder (default `~/hermes-wrapped`) |
| `--hermes-home DIR` | Hermes home (default `~/.hermes`) |
| `--claude-dir DIR` | Claude Code config dir, repeatable (default `~/.claude` plus every `~/.claude-*` dir that has a `projects` folder) |
| `--codex-dir DIR` | Codex dir (default `~/.codex`) |
| `--no-claude`, `--no-codex` | Skip that source |
| `--no-open` | Write the files, do not open the browser |
| `--json-only` | Write the stats JSON only |
| `--show-first-prompt` | Add a slide with your first prompt of the year (off by default) |
| `--demo` | Synthetic dataset; writes `hermes-wrapped-demo-<year>.*` |
| `--public` | Publishable deck: drops project, profile, skill and board names, source paths and the first prompt, keeps every count; writes `hermes-wrapped-public-<year>.*` |

## What it reads

Each source is a reader behind one trait. A missing source is skipped with a note in `sources.notes`, never an error.

| Source | Location | What is read |
|---|---|---|
| Hermes | `~/.hermes/state.db`, `~/.hermes/profiles/*/state.db` | Session rows (source, model, times, token and cost columns, working dir, repo root, parent session), plus per-message role, timestamp and tool name. Assistant tool calls are scanned only for skill names. |
| Kanban | `~/.hermes/kanban.db`, `~/.hermes/kanban/boards/*/kanban.db` | Task status, created and completed times, run counts |
| Cron | `cron/jobs.json` in the home and in each profile | Job count and the `enabled` flag only |
| Skills | Folders holding a `SKILL.md` | Installed skill names |
| Claude Code | `<dir>/projects/**/*.jsonl` | Timestamps, model, usage, tool-use names, sidechain flag, working dir |
| Codex | `~/.codex/sessions/**/*.jsonl`, `archived_sessions/**/*.jsonl` | Timestamps, model, token counts, originator |

## Output

Files are written to `~/hermes-wrapped/` by default:

- **`hermes-wrapped-<year>.html`** is the deck. It is one self-contained file, and it is a pure function of the JSON.
- **`hermes-wrapped-<year>.json`** is the stats document. `meta.rules` describes how each figure is computed, and empty sections are `null`.
- **The share card** is drawn on the last slide. Pick one of four colourways and download a 1080x1920 PNG.

## How the numbers are computed

Times are bucketed in your local time zone. The year runs from 1 January 00:00 to 31 December 24:00 local time.

- **Sessions**: one Hermes session row, one Claude Code transcript or one Codex rollout file that falls in the year.
- **Active days and streak**: a day is active if any session, message or prompt falls on it. The streak is the longest run of consecutive active days.
- **Hours with AI**: wall-clock union. For each session, events are sorted by time, and each gap between events is credited as active time, capped at 10 minutes. Intervals from all sessions and sources are then merged, so parallel work counts once, and capped at 24 h per day.
- **Agent-hours**: the same capped gaps summed per session, so concurrent sessions each count. Profile, project and platform hours use agent-hours.
- **Tokens**: input (uncached) + output + cache read + cache write. Reasoning tokens are part of output and are not added again. Claude usage is counted once per API message id.
- **Cost**: actual cost is used only where the provider reported one. The estimated cost sums the recorded estimates for metered sessions. The API-price line sums every recorded estimate regardless of billing, so treat it as a reference figure, not a bill.
- **Top model**: ranked by session count, with tokens shown alongside.
- **Projects**: the repo root name, or else the working directory name. Home, dot-folders, temp, scratch and cache folders are left out.
- **Kanban**: created means `created_at` falls in the year. Done means `completed_at` falls in the year with status `done` or `archived`.
- **Clock**: human prompts by hour and weekday. Machine-written sessions (cron, subagents, kanban workers, delegated children, Claude sidechains, `codex exec`) are left out. The night-owl score is the share of prompts sent between 22:00 and 04:59.
- **Personality**: rule-based. The Orchestrator, Delegator, Builder, Explorer, Night Owl and Marathoner are each scored 0 to 100 from your traits, using the thresholds in [`src/personality.rs`](src/personality.rs).

## Privacy and safety

- **Read-only.** Every SQLite database is opened with `mode=ro`, falling back to `immutable=1` when the WAL is locked, plus `query_only`. Nothing under `~/.hermes`, `~/.claude*` or `~/.codex` is written, vacuumed or checkpointed.
- **No credentials.** `auth.json`, `secrets/`, `vault/`, `mcp-tokens/`, `.env` and any file whose name contains `token`, `key` or `secret` are refused, not read.
- **No network.** There are no network calls at runtime and no telemetry. Fonts and images are embedded.
- **No message text.** Message content is never stored or written out. Claude Code transcripts are parsed in memory to tell prompts apart and count tool calls, and the text is then dropped. The only text that can reach the output is your first prompt, and only with `--show-first-prompt`.
- **Publishing.** Use `--public` for a deck you can put online. It keeps every number but drops all project, repo, profile, skill and board names, source paths and the first prompt.
- **Your page vs. the share card.** The local page and the JSON can show real project, repo, profile and board names, because they are for your eyes. The share card never contains project, repo, profile or board names, paths or emails.

Found a privacy or safety problem? See [SECURITY.md](SECURITY.md).

## FAQ

**Do I need Hermes?**
It is built for Hermes, but every source is optional. With only Claude Code or Codex history, you get a smaller deck.

**Why is "Hours with AI" lower than "Agent-hours"?**
Agents run in parallel. Hours with AI counts wall-clock time once. Agent-hours counts every session separately.

**My Claude Code history only starts a month ago.**
Claude Code deletes transcripts after 30 days by default. Raise `cleanupPeriodDays` in Claude Code settings to keep more history.

**Is the cost what I paid?**
No. Most usage runs on flat subscriptions. The cost slide shows API-price estimates, labelled as such.

**Which platforms are supported?**
macOS and Linux are built and tested in CI. Windows may work from source but is not tested.

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md). Never attach your real `hermes-wrapped-*.json`, HTML or screenshots of real data to an issue. Use `--demo` output instead.

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Licence and credits

The code is under the [MIT licence](LICENSE).

- **Fonts.** The deck embeds [Anton](https://github.com/google/fonts/tree/main/ofl/anton) (Copyright 2020 The Anton Project Authors) and [Space Mono](https://github.com/google/fonts/tree/main/ofl/spacemono) (Copyright 2016 The Space Mono Project Authors). Both are under the SIL Open Font License 1.1, which is included in `assets/fonts/*/OFL.txt`.
- **Runciter logo.** The logo in `assets/logo/` is a trademark of Runciter Associates and is **not** covered by the MIT licence. Forks may remove it, but may not use it to imply endorsement.
- **Inspiration.** The idea comes from [claude-wrapped](https://github.com/nateherkai/claude-wrapped) by Nate Herk (MIT), which does this for Claude Code alone. Hermes Wrapped is an independent Rust implementation with its own design.
- **Not affiliated.** This is an unofficial project, not affiliated with Nous Research, Anthropic, OpenAI or Spotify. Product names belong to their owners.
