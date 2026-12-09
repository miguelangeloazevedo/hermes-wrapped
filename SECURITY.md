# Security policy

Hermes Wrapped reads private local history, so privacy bugs count as security bugs. Examples:

- a write to, or lock on, any source file under `~/.hermes`, `~/.claude*` or `~/.codex`
- a read of a credential file
- any network access at runtime
- message text, or a project, repo, path or email appearing on the share card

## Reporting

Please do not open a public issue for these. Report privately through [GitHub security advisories](https://github.com/miguelangeloazevedo/hermes-wrapped/security/advisories/new). Include the version (`hermes-wrapped --version`), your OS and steps to reproduce, using `--demo` data or synthetic fixtures only.

You can expect an acknowledgement within a few days. Fixes ship in a patch release, which is noted in the changelog.

## Supported versions

Only the latest release receives fixes.
