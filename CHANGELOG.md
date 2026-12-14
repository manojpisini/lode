# Changelog

## v0.2.3 — 2026-12-14

### Changed

- Republished `lode-core`, `lode-daemon`, and `lode-cli` at `v0.2.3` in dependency order

## v0.2.2 — 2026-12-14

### Documentation

- **docs.rs**: added enterprise-grade crate-level architecture, trust-boundary invariants, subsystem index, feature-flag tables, exit-code reference, compiling doctests, and module-level rustdocs across `lode-core` and `lode-daemon`

## v0.2.1 — 2026-12-14

### Documentation & Extensions

- **crates.io & docs.rs documentation**: expanded `lode-core`, `lode-daemon`, and `lode-cli` crate READMEs and crate-level rustdocs with feature flags, trust-boundary architecture, v0.2.0 workflows, and exit codes
- **Editor extensions**: aligned `vscode-lode` and `zed-lode` manifests to `0.2.0` with marketplace metadata

## v0.2.0 — 2026-12-14

### Added

- **Per-project diagnostics cache (`DiagCache`)**: content-hash (`blake3`) and `(size, mtime)` memoization with racy-timestamp guard, rule-set digest keying, and `--no-cache` bypass
- **Unified `Finding` / `Report` / SARIF 2.1.0**: shared diagnostics model across CLI, LSP, MCP, and TUI with line-independent fingerprints, `Redacted` evidence type, inline `lode-ignore` suppressions with expiry, and `expect`-digest fixes
- **Write-ahead journal & `lode undo`**: pre-image backups in `.lode/journal/` with crash recovery, conflict detection, and `lode journal` management
- **Unified Pack model (`lode-pack.toml`)**: consolidates templates, archetypes, bundles, recipes, snippets, and packs with typed parameters, `--dry-run` diffs, capability manifests, `pack lint`, and `pack test`
- **Aho-Corasick secret prefilter**: fast prefix prefiltering ahead of secret regexes with canary-secret leak tests

### Changed

- **3-crate architecture**: consolidated `lode-mcp`, `lode-lsp`, and `lode-tui` into `lode-core`, `lode-daemon`, and `lode-cli` (`lode mcp`, `lode lsp`, `lode serve`)
- **Feature flags**: added `tui`, `mcp`, `lsp`, `daemon-client`, and `full` feature gates on `lode-cli` and per-subsystem features on `lode-core`
- **Release profile**: enabled `lto = "fat"`, `codegen-units = 1`, `strip = true`, and `panic = "abort"`
- **Editor extensions**: upgraded `vscode-lode`, `lode.nvim`, and `zed-lode` for `lode lsp` / `lode mcp`

### Security

- Updated `tokio` (`1.54.2`), `serde_json` (`1.0.157`), `serde` (`1.0.230`), and `pin-project-lite` (`0.2.19`) to resolve `RUSTSEC-2026-0386`, `RUSTSEC-2026-0649`, `RUSTSEC-2026-0650`, and `RUSTSEC-2026-0659`

## v0.1.1 — 2026-07-17

### Added

- **Template bundles**: `lode template-bundle` with `capture`, `apply`, `validate`, `verify`, `show`, `preview` subcommands
- **MCP**: 6 new template bundle tools (`lode_template_bundle_list`, `lode_template_bundle_show`, `lode_template_bundle_validate`, `lode_template_bundle_preview`, `lode_template_bundle_apply`, `lode_template_bundle_capture`) + `lode://template-bundles` resource (44 tools, 9 resources total)
- **CLI commands**: `file`, `context`, `handoff`, `diagnose`, `docs`, `dep-graph`, `cache`, `env-snapshot`, `assets`, `pack`, `plan`, `policy`, `project`, `lock`, `receipts`, `archetype`, `agent-sim`, `sandbox`, `secret-vault`, `migration`, `mc`, `tauri`, `gha`, `cp`
- **Search index**: persistent local search index with inverted index (FTS5-style)
- **Asset catalog**: lifecycle states and quality ratings
- **Context compiler**: token-budgeted context compilation (`lode context compile --budget`)
- **Managed file ownership**: `file-manifest.json` tracking system
- **Agent policy generator**: `lode agent policy` generates canonical agent policy files
- **Change-aware verification**: `lode verify --changed`
- **Documentation**: 22 docs covering architecture, guides, reference, operations, user manual
- **CI**: `cargo audit` and `cargo deny check` jobs added to CI pipeline
- **Fuzz testing**: CI fuzz jobs for `ValidatedRoot` and `Process` validation

### Changed

- **Cleanup**: removed ~765 lines of dead code (unused IPC/formatting/git abstractions, 3 duplicated `load_config` functions consolidated)
- **TUI**: replaced custom `Sparkline` widget with ratatui built-in, removed dead IPC module (protocol mismatch)
- **Daemon**: removed `StateFile` wrapper, dead methods, unused `Default` impls
- **MCP**: removed unused `Default for McpServer`, deduplicated `load_config` into shared util

## v0.1.0 — 2026-07-11

### Added

- Centralized `redact_secrets()` module in lode-core for output-boundary secret filtering.
- Daemon IPC token-based authentication (random 32-byte token on daemon start).
- `lode scan secrets` step in CI pipeline.
- SBOM generation via `cargo-cyclonedx` in release workflow.
- Dependabot configuration for weekly cargo and monthly GitHub Actions updates.
- `security.txt` (RFC 9116) and `CODE_OF_CONDUCT.md`.
- LSP diagnostics redaction config option (`lsp.redact_diagnostics`, default `true`).
- MCP tool input validation layer with JSON Schema enforcement.
- Plugin permission runtime enforcement (execute/network/fs_write gates).

### Security

- All MCP tool functions accepting a `path` argument now validate through `ValidatedRoot` (26 functions across 11 modules).
- `.env` values are sanitized to reject newlines, carriage returns, and null bytes.
- MCP transport enforces a 1 MB input size limit.
- Version strings in `lode_toolchain_pin` are validated (rejects path separators, null bytes, invalid chars).
- Hardcoded `sh` in hooks replaced with platform-appropriate shell selection (`cmd /c` for `.bat`/`.cmd` on Windows).
- Redundant `return` and unnecessary borrow fixed across the codebase.

### CI

- CI matrix expanded to `ubuntu-latest`, `macos-latest`, and `windows-latest`.
- MSYS2 setup added for Windows test runner (GNU toolchain).
- `rust-toolchain.toml` enables auto-detection of components.
- `cargo clippy` passes with `-D warnings`.

### Testing

- **lode-daemon**: 3 → 22 tests (state machine, IPC parsing, handler file I/O).
- **lode-mcp**: 3 → 28 tests (error codes, schema builders, tool dispatch invariants).
- **lode-lsp**: 2 → 10 tests (secret scanning edge cases, filename conventions).

### Dependencies

- Tokio narrowed from `features = ["full"]` to explicit feature set.
- `sha2` deduplicated to workspace level.
- Minimum versions pinned: serde >=1.0.200, serde_json >=1.0.120, thiserror >=1.0.60, regex >=1.10, notify >=6.1.

## Unreleased

### Added

- **Unified diagnostics (`lode_core::diagnostics`):** `DiagReport`, `Finding`, `Evidence::Redacted`, `Check` trait, `Baseline` (`.lode/baseline.json`), `SeverityPolicy`, inline `lode-ignore` suppressions with reason & expiry, and SARIF 2.1.0 output (`--sarif` on `check` and `scan secrets`).
- **Per-project diagnostic cache (`lode_core::diag_cache`):** `.lode/cache/diag-v1.json` keyed by `(check_id, version, policy_hash, rel_path)` + `(size, mtime_ns, blake3)` with a 2-second racy-timestamp guard, binary NUL-byte sniffing, and `--no-cache` flag.
- **Write-ahead journal & undo (`lode_core::journal`):** Atomic multi-file transactions under `ProjectLock` (`.lode/project.lock`), digest-based crash recovery, `lode undo`, and `lode journal {list, show, gc, recover}` wired into `fix_path`, `template_bundle_apply`, and `pack apply`.
- **Unified pack model (`lode_core::pack`):** `lode-pack.toml` manifest with typed parameters, capability diffing, `.lode/grants.toml` approval, and `lode pack {apply, lint, test, dry-run, diff-caps}`.
- **Config origin tracking:** `lode config show --origin` prints each key's effective value and source (`default`, `global`, `project`, `env:LODE_CONFIG`).
- **Feature flags & daemon IPC client:** `lode-core` (`conventions`, `secrets`, `scaffold`, `pack`, `vault`, `git`, `pkg`, `agent`, `plugins`, `sandbox`) and `lode-cli` (`tui`, `mcp`, `lsp`, `daemon-client`, `full`) feature flags, plus `transport::daemon::try_daemon_request`.

### Changed

- **3-crate workspace consolidation:** Merged `lode-mcp`, `lode-lsp`, and `lode-tui` into `lode-core::protocol::{mcp,lsp}` and `lode-cli::{transport,tui}`, removing duplicate MCP dispatch and decoupling `lode-cli` from `lode-daemon`.
- **Release profile & binary size:** Added `lto = "fat"`, `codegen-units = 1`, `strip = true`, and `panic = "abort"` in `Cargo.toml`, and replaced `tempfile` in `lode-cli` runtime dependencies with an RAII checkout directory.
- **Secret scanning:** Added `AhoCorasick` literal-prefix prefilter, `walkdir`-based `.gitignore` handling (`--skip-ignored` opt-out; `.env` scanned by default), and canary-secret non-leakage tests.
- **Pre-planned `fix_path`:** Detects collisions, cycles, and Windows case-only renames before touching disk, preserving skipped violations in `ConventionReport`.
- **Editor extensions:** Upgraded `vscode-lode`, `lode.nvim`, and `zed-lode` with `lode lsp --stdio` integration, real LSP `codeAction` edits, and `fix` / `undo` / `journal` / `audit` / `pack` / `config --origin` commands.
