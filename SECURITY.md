# Security Policy

LODE is pre-release (`0.1.x`). Treat all repository files, templates, packs, hooks, plugin manifests, MCP inputs, and terminal output as untrusted.

## Supported Versions

| Version | Supported |
|---|---|
| `0.1.x` (`main`) | Yes |

## Reporting a Vulnerability

Please report security issues privately via GitHub Security Advisories on `manojpisini/lode` (rather than opening a public issue) with:

- Affected crate, command, or MCP/LSP surface
- Minimal reproduction steps
- Expected vs. actual impact
- Whether filesystem writes, child process execution, secret redaction, journal/undo, pack capabilities, or daemon IPC is involved

## Security Boundaries

- **Filesystem isolation:** All write, rename, and delete paths pass through `lode_core::ValidatedRoot` (rejecting parent traversal, symlink escapes, and absolute paths).
- **Process execution:** All child processes pass through `lode_core::Process` (rejecting path separators, shell metacharacters, and empty program names).
- **Secret protection:** Secret findings use `Evidence::Redacted` at the type level and are additionally filtered through `lode_core::redact()` before logs, CLI/TUI output, SARIF, LSP diagnostics, MCP responses, and `DiagCache` persistence.
- **Journal & concurrency:** Mutating operations and cache writes acquire `ProjectLock` (`.lode/project.lock`). Pre-image backups in `.lode/journal/blobs/` use restrictive permissions (`0o600` on Unix) and are excluded from secret scans.
- **Pack capabilities:** `lode pack apply` enforces `.lode/grants.toml` approval and rejects capability escalations unless explicitly approved (`--approve`).
- **Inline suppressions:** `lode-ignore: <rule> -- <reason> [until=YYYY-MM-DD]` requires a non-empty reason and rejects expired dates.
- **Daemon IPC:** Token-authenticated (`32`-byte random token) over loopback/local socket; `lode-cli` falls back safely to direct execution when the daemon is absent.
