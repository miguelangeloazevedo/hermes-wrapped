# Contributing

Thanks for helping. Bug reports, new source readers and design improvements are all welcome.

## Ground rules

- **Never share real data.** Do not attach a real `hermes-wrapped-*.json`, HTML page or screenshot to an issue or pull request. Reproduce with `--demo` output, or with a small synthetic fixture under `tests/fixtures/`.
- **Sources stay read-only.** Open every database read-only, never touch credential files, and make no network calls at runtime. A pull request that breaks one of these will not be merged.
- **The HTML is a function of the JSON.** Every figure on a slide must come from the stats document. If you add a slide, add the figure to the JSON first.
- **The share card stays anonymous.** It shows counts, hours, model names and personality only.

## Development

```sh
cargo build
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo run -- --demo        # renders the synthetic deck
```

CI runs the same checks on Linux and macOS.

## Adding a source

1. Add a reader under `src/sources/` that implements the reader trait in `src/sources/mod.rs`. A missing source must return a note, not an error.
2. Map its records into the shared session model in `src/model.rs`.
3. Add a tiny synthetic fixture under `tests/fixtures/` and a test in `tests/readers.rs`.
4. Document what is read, and where, in the README "What it reads" table.

## Pull requests

- Keep each pull request focused, and describe what changed and how you checked it.
- For UI changes, include `--demo` screenshots.
- Add an entry under "Unreleased" in [CHANGELOG.md](CHANGELOG.md).
