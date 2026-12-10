# AGENTS.md - Efficient Timer operating rules

These rules are binding for every agent, sub-agent, and follow-up session working on this
repository.

## No local compiling

- Never run `cargo build`, `cargo check`, `cargo test`, or `cargo run` on the local machine.
- All compilation, formatting checks (`cargo fmt --check`), linting
  (`cargo clippy --all-targets -- -D warnings`), testing (`cargo test`) and release builds run
  remotely through GitHub Actions CI/CD.
- Use `gh run list`, `gh run watch`, and `gh run view --log-failed` to iterate on failures.

## SSD wear protection (R:\ RAM disk)

- All temporary scratch files, intermediate artifacts, logs, diff patches, and agent working
  caches go to `R:\efficient-timer-scratch\`.
- Never write high-churn temporary files to `C:\` or the primary SSD.

## Versioning and releases

- Never declare or tag `v1.0` or `v1.0.0`.
- All tags, `Cargo.toml` versions and GitHub Releases use pre-1.0 alpha tags
  (`0.1.0-alpha.1`, `v0.1.0-alpha.1`, `v0.1.0-alpha.2`, ...) until the user explicitly declares
  `v1.0` after manual testing.

## Engineering rigor

- Production modules carry
  `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]` so runtime, network,
  IO, and audio paths never panic; always propagate structured errors or degrade gracefully.
- State machines have explicit invariants, all queues are bounded, lock ordering is documented,
  and logging uses `tracing` + `tracing-subscriber` + `tracing-appender` writing to the standard
  OS app log directory.
- Every feature ships with unit tests, state-machine invariant tests, parser tests and
  multi-threaded concurrency stress tests in `cargo test`.
- The `static` crate-level lint configuration lives in `src/lib.rs`; do not bypass it.

## Workflow

- Prefer small, reviewable commits with descriptive messages.
- Keep the CI pipeline green: a change is only done when GitHub Actions is 100% green.
