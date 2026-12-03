# WOLFRS Contribution Guide

> Status: Accepted (Governance Baseline)
> Scope: Contributor workflow, PR checklist, Conventional Commits, and review standards for humans and AI agents
> Last reviewed: 2026-12-04

## Purpose

Establishes clear onboarding and pull-request standards for contributing to WOLFRS while upholding [rules.md](./rules.md) and [agents.md](./agents.md).

## Scope

Applies to all code, test, benchmark, and documentation pull requests.

---

## Contributor Workflow

1. **Read Specifications First:** Review [agents.md](./agents.md), [rules.md](./rules.md), [architecture.md](./architecture.md), and the relevant phase in [roadmap.md](./roadmap.md).
2. **Branch & Commit Format:**
   - Branches: `feat/<topic>`, `fix/<topic>`, `sec/<topic>`, `perf/<topic>`, `docs/<topic>`.
   - Commits: `<type>(<crate-or-scope>): <imperative summary>` (e.g., `feat(wolfrs-store): enforce cap-std symlink rejection`).
3. **Pull Request Checklist:**
   - Reference the `FEAT-*` ID or roadmap phase (`roadmap.md`).
   - Add unit, integration, and (for bug fixes) regression tests.
   - Run and report exact results for:
     - `cargo fmt --all --check`
     - `cargo clippy --workspace --all-targets -- -D warnings`
     - `cargo nextest run --workspace` + `cargo test --workspace --doc`
     - `cargo deny check`
   - Include reproducible `cargo bench` results if claiming performance improvements.
   - Note any security boundary or cross-platform impact.

---

## Dependencies

- [rules.md](./rules.md)
- [agents.md](./agents.md)

## Related Documents

- [coding-standards.md](./coding-standards.md)
- [ci-cd.md](./ci-cd.md)

## Open Questions

None.
