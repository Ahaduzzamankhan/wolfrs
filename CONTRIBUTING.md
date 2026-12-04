# Contributing to WOLFRS

Thanks for helping improve WOLFRS.

## Development setup

- Install Rust `1.89.0`+ (`rust-toolchain.toml` pins the toolchain).
- `cargo build`, `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all`.

## Required reading

- [`analysis/rules.md`](./analysis/rules.md)
- [`analysis/agents.md`](./analysis/agents.md)
- [`github.md`](./github.md)

## Quality gates (mandatory before PR)

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo test --workspace --doc
cargo deny check
cargo audit
```

## Coding rules (non-exhaustive)

- No `unsafe` without `// SAFETY:`.
- No `.unwrap()` / `.expect()` / `panic!()` in production library code.
- No unnecessary dependencies; vetted license + MSRV.
- Conventional Commits (`feat`, `fix`, `docs`, `test`, `chore`, ...).
- Do not commit secrets; `.wolfrs/` is gitignored.

## Pull requests

Use the PR template, link `FEAT-*`/roadmap phase, include exact test output, note security impact, keep scope tight.
