# Contributing to LODE

Thanks for contributing to LODE!

## Workspace Layout

- `crates/lode-core` — Pure core library (no async runtime): config, diagnostics (`DiagReport`/SARIF), per-project cache, write-ahead journal, unified packs, secrets, and transport-free MCP/LSP handlers.
- `crates/lode-daemon` — Background file watcher and token-authenticated IPC server (`tokio` + `notify`).
- `crates/lode-cli` — Single `lode` binary: CLI, TUI (`tui` feature), and stdio transports for `lode mcp` and `lode lsp`.
- `extensions/` — Editor integrations (`vscode-lode`, `lode.nvim`, `zed-lode`).

Keep dependency direction one-way: `lode-cli -> lode-core` and `lode-daemon -> lode-core`. Never add `tokio` to `lode-core` or a dependency between `lode-cli` and `lode-daemon`.

## Local Checks

Run these before committing:

```bash
cargo fmt --all -- --check
cargo clippy --workspace -- -D warnings
cargo test --workspace
cargo check -p lode-cli --no-default-features
cargo check -p lode-core --no-default-features --features "conventions,secrets,scaffold,pack"
```

If you modify `extensions/vscode-lode`:

```bash
cd extensions/vscode-lode && npm run compile
```

On Windows GNU, put `C:\msys64\ucrt64\bin` on `PATH` before Cargo commands.

## Engineering Rules

- Route all filesystem writes through `lode_core::ValidatedRoot`.
- Route all child processes through `lode_core::Process`.
- Guard multi-file mutations and cache writes with `lode_core::ProjectLock` and `lode_core::journal::execute_txn`.
- Emit new diagnostics through `lode_core::diagnostics::Check` / `DiagReport`, using `Evidence::Redacted` for any sensitive findings.
- Add or update focused unit/integration tests for security-sensitive behavior and crash recovery.
- Do not commit generated output from `target/`, `outputs/`, editor caches, `.lode/`, or local secrets.
