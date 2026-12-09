# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.2.0] - 2026-12-09

### Added

- `--public` writes a publishable deck and JSON: project, profile, skill and board names, source paths and the first prompt are dropped, and every count is kept.

### Fixed

- The projects slide no longer shows an "Agent-hours" label when there is no project list under it.

## [0.1.0] - 2026-12-09

First public release.

### Added

- Read-only readers for Hermes (`state.db` in the home and in every profile), kanban boards, cron, skills, Claude Code (every `~/.claude*` config dir) and Codex.
- Stats JSON covering activity, Hours with AI (wall-clock union), agent-hours, models, providers, tokens, cost, profiles, skills, projects, tools, kanban, clock, biggest day, platforms and a rule-based personality.
- An 18-slide self-contained HTML deck with full-bleed colour themes, embedded OFL fonts, choreographed motion and a reduced-motion fallback.
- An anonymous 1080x1920 share card in four colourways.
- `--demo` mode, which renders a synthetic dataset.

[Unreleased]: https://github.com/miguelangeloazevedo/hermes-wrapped/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/miguelangeloazevedo/hermes-wrapped/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/miguelangeloazevedo/hermes-wrapped/releases/tag/v0.1.0
