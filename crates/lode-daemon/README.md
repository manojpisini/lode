# lode-daemon

[![crates.io](https://img.shields.io/crates/v/lode-daemon.svg)](https://crates.io/crates/lode-daemon)
[![docs.rs](https://img.shields.io/docsrs/lode-daemon)](https://docs.rs/lode-daemon/latest/lode_daemon/)
[![MIT License](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/manojpisini/lode/blob/main/LICENSE)

Background file watcher daemon for [**LODE**](https://github.com/manojpisini/lode), built on `tokio`, `notify`, and [`lode-core`](https://crates.io/crates/lode-core).

`lode-daemon` is the only crate in the LODE workspace that pulls in an async runtime (`tokio`) and filesystem watcher (`notify`). It is completely optional — every `lode` command works directly without the daemon, while running the daemon keeps warm watch state and incremental checks ready over authenticated local IPC.

## Installation

### As a binary (via `lode-cli` or from source)

```bash
cargo install lode-daemon
```

### As a library

```toml
[dependencies]
lode-daemon = "0.2"
```

## Capabilities

- **Filesystem watching** — monitors registered project roots for create, modify, rename, and delete events via `notify` with configurable debouncing (default: `150ms`).
- **Authenticated local IPC** — JSON request/response protocol over Unix domain sockets / Windows named pipes (with TCP loopback fallback) guarded by a 32-byte per-session token.
- **Idle watchdog** — automatic clean shutdown after a configurable idle timeout (default: `300s`).
- **Runtime watcher control** — add/remove watched paths, pause/resume watching, and query status or recent ring-buffered events over IPC.
- **State persistence** — persists watcher configuration and counters for recovery across restarts.

## CLI Usage

Normally managed through `lode`:

```bash
lode daemon start        # Start background daemon
lode daemon status       # Inspect active watchers and uptime
lode daemon stop         # Gracefully stop the daemon
```

## Related Crates

- [**lode-core**](https://crates.io/crates/lode-core) — Pure synchronous core library (trust boundary, diagnostics, cache, journal, packs)
- [**lode-cli**](https://crates.io/crates/lode-cli) — Single `lode` binary (CLI, TUI, MCP, LSP)

## License

MIT
