# Contributing

Portlight Bounty is a public game. Bug reports, issues, and pull requests are welcome.

For security vulnerabilities, do **not** open a public issue — follow the private reporting instructions in [SECURITY.md](SECURITY.md).

## Build and test

You need the Rust toolchain pinned in `rust-toolchain.toml` (`1.98.1`), plus `uv` (Python 3.12+) for tool verification scripts and Node.js 22+ for `atlas` boundary checks.

```bash
# Format and strict lint checks (warnings are denied in CI)
cargo fmt --all -- --check
cargo clippy --locked --workspace --exclude portlight-godot --all-targets --all-features -- -D warnings

# Simulation, chart, and CLI test suites (default + python-base)
cargo test --locked --workspace --exclude portlight-godot
cargo test --locked --workspace --exclude portlight-godot --features python-base

# Python tool lint and tests (strict warnings)
uv sync --frozen --dev
uv run --frozen ruff check tools
uv run --frozen pytest -W error tools/test_build_manifest_gates.py tools/test_build_hf_art_dataset.py tools/parity/test_check.py
```

`scripts/verify.ps1` (Windows) or `scripts/verify.sh` (Linux/macOS) runs formatting, clippy (`-D warnings`), both simulation test configurations, the CLI build, and a `--help` smoke check in one command.

Before launching or testing the Godot 4.7.2 project on a fresh clone, populate `.godot/imported/` headlessly:

```bash
cargo build --locked -p portlight-godot
godot --headless --path godot --import --quit
```

The Xvfb + OpenGL frame comparison runs in the Linux `godot` CI job. Note in your pull request if you could not run the Godot job locally.

## Fuzzing

`fuzz/` is a standalone `cargo-fuzz` workspace targeting `portlight-sim` script, save-file, and custom-captain parsers (`fuzz_target_1`). Deterministic seed-corpus and mutation regression tests also run automatically inside `cargo test`.

To run continuous libFuzzer campaigns locally (requires `cargo-fuzz` and nightly Rust on a libFuzzer-supported target):

```bash
cd fuzz
cargo +nightly fuzz run fuzz_target_1 -- -max_total_time=60
```

## Before you open a pull request

- The simulation stays UI-free. A screen change does not edit `crates/portlight-sim` unless the ticket says the rules changed.
- A rules change needs a parity script and a golden. Do not "fix" a number the Python game still produces. The locked quirks are listed in the handbook.
- Format with `cargo fmt --all`. All Rust targets must pass `cargo clippy` with `-D warnings`, and Python scripts under `tools/` must pass `ruff check` and `pytest -W error`.
- If you add, remove, or move files, update `atlas/boundaries.yaml` if needed and regenerate `atlas/` with `npx --yes @dogfood-lab/atlas@1.28.0 map` followed by `npx --yes @dogfood-lab/atlas@1.28.0 check`.
- Patch test coverage must remain at or above 90% (`codecov.yml` / `cargo llvm-cov`).
- Do not add a personal mailbox, a home path, a Tailscale address, or a token path to a file that will be committed.
- Commit as a GitHub noreply if you can. Do not put a legal name in the author line.

## What we will not take in this release

- A generated plate with a baked shadow and no transparency, dropped in as a finished prop.
- A translation pass. English is the source until a later release says otherwise.
