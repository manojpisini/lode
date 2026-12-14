# lode-core

[![crates.io](https://img.shields.io/crates/v/lode-core.svg)](https://crates.io/crates/lode-core)
[![docs.rs](https://img.shields.io/docsrs/lode-core)](https://docs.rs/lode-core/latest/lode_core/)
[![MIT License](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/manojpisini/lode/blob/main/LICENSE)

Core library for [**LODE**](https://github.com/manojpisini/lode) — the local-first, single-binary developer platform written in Rust.

`lode-core` is a pure, synchronous library (zero async runtime dependencies) that holds LODE's security trust boundary, unified diagnostics engine, per-project incremental cache, write-ahead mutation journal, unified pack system, and protocol handlers for MCP and LSP.

## Installation

```toml
[dependencies]
lode-core = "0.2"
```

### Feature Flags

All subsystems are enabled by default. Disable defaults for a minimal build:

```toml
[dependencies]
lode-core = { version = "0.2", default-features = false, features = ["conventions", "secrets", "pack"] }
```

| Feature | Default | Description |
|---|---|---|
| `conventions` | yes | File/directory naming rules, lint checks, and convention fixes |
| `secrets` | yes | Aho-Corasick + regex secret scanner, baselines, and redaction |
| `scaffold` | yes | Project initialization (`init`, `sync`, `add`) |
| `pack` | yes | Unified `lode-pack.toml` manifest, typed params, dry-run diffs, lint/test |
| `vault` | yes | AES-256-GCM encrypted secret vault (`aes-gcm`, `getrandom`) |
| `git` | yes | Conventional commits, branch helpers, hooks, changelog generation |
| `pkg` | yes | Package manager detection, audit, outdated, and update overlays |
| `agent` | yes | AI context compiler, handoff packets, and agent policy generation |
| `plugins` | yes | Subprocess plugin installer with capability gates and receipts |
| `sandbox` | yes | Scoped execution policy and environment constraints |

## Architecture & Key Modules

### Security & Trust Boundary
- **`fs_safety::ValidatedRoot`** — canonicalizes paths and rejects directory traversal (`..`), symlinks escaping the root, and unsafe writes; provides atomic file replacement (`ReplaceFileW` on Windows, `rename` on Unix).
- **`process::Process`** — validated child-process runner that rejects shell metacharacters, empty binaries, and unapproved paths.
- **`redact`** — output-boundary secret redaction (`redact()`, `redact_findings()`) plus type-safe `Evidence::Redacted` so plaintext secrets never leak into logs, JSON, SARIF, LSP diagnostics, or cache files.

### Diagnostics, Caching & Journal
- **`diagnostics`** — unified `Finding` / `Report` model with line-independent fingerprints, severity policies, inline `lode-ignore` suppressions with expiry, typed `Fix` edits carrying `expect` digests, and pure renderers for human output, JSON, and **SARIF 2.1.0**.
- **`diag_cache::DiagCache`** — per-project incremental cache keyed by `(size, mtime, blake3)` with racy-timestamp guards and rule-set digest invalidation.
- **`journal`** — write-ahead operation plans and pre-image backups in `.lode/journal/`, crash recovery from file digests, conflict detection, and `undo`.

### Extensions & Protocols
- **`pack`** — unified extension model (`lode-pack.toml`) consolidating templates, archetypes, bundles, recipes, and snippets with typed parameters, capability declarations, and `--dry-run` diffs.
- **`protocol::mcp`** — transport-agnostic Model Context Protocol (MCP) tool, resource, and prompt handlers.
- **`protocol::lsp`** — transport-agnostic Language Server Protocol (LSP) diagnostics and code-action handlers.

## Quick Example

```rust,no_run
use camino::Utf8Path;
use lode_core::{scan_secrets_report, check_path};

fn main() -> lode_core::Result<()> {
    let root = Utf8Path::new(".");
    let secrets = scan_secrets_report(root)?;
    let sarif = secrets.to_sarif()?;
    println!("{sarif}");

    let conventions = check_path(root)?;
    println!("Convention findings: {}", conventions.violations.len());
    Ok(())
}
```

## Related Crates

- [**lode-cli**](https://crates.io/crates/lode-cli) — Single `lode` binary (CLI, TUI `lode serve`, `lode mcp`, `lode lsp`)
- [**lode-daemon**](https://crates.io/crates/lode-daemon) — Optional background file watcher daemon with IPC

> **Note:** `lode-mcp`, `lode-lsp`, and `lode-tui` were consolidated into `lode-core` and `lode-cli` in `v0.2.0` and are deprecated.

## License

MIT
