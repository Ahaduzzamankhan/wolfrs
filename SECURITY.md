# Security Policy

## Supported versions

WOLFRS is `0.1.0-alpha`. Security fixes are applied to `main`.

## Reporting a vulnerability

**Do not open a public issue.** Report privately via [GitHub private vulnerability reporting](https://docs.github.com/en/code-security/security-advisories/guidance-on-reporting-and-writing/privately-reporting-a-security-vulnerability) or `security@wolfrs.local`.

Include: description, reproduction, impact, and suggested fix. We aim to acknowledge within 72 hours.

## Supply chain

`cargo deny check` + `cargo audit` run in CI; `deny.toml` enforces licenses/bans/sources. Do not weaken transport integrity, `cap-std` extraction guards, trust policies, or sandboxing.
