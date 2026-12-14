# lode-cli

[![crates.io](https://img.shields.io/crates/v/lode-cli.svg)](https://crates.io/crates/lode-cli)
[![MIT License](https://img.shields.io/badge/license-MIT-blue.svg)](https://github.com/manojpisini/lode/blob/main/LICENSE)

**LODE** — a lean, local-first, single-binary developer platform written in Rust.

`lode-cli` ships the unified `lode` binary: project scaffolding, convention checks with journaled auto-fixes and `lode undo`, Aho-Corasick + regex secret scanning with SARIF 2.1.0 output, unified `lode-pack.toml` packs, layered config with origin tracking, git automation, time tracking, TUI dashboard (`lode serve`), and built-in **MCP** (`lode mcp`) and **LSP** (`lode lsp`) servers.

## Installation

### From crates.io

```bash
cargo install lode-cli
```

Minimal ("lite") build without TUI, MCP, or LSP:

```bash
cargo install lode-cli --no-default-features
```

### Cargo Feature Flags

| Feature | Default | Description |
|---|---|---|
| `tui` | yes | Interactive `ratatui` terminal dashboard (`lode serve`) |
| `mcp` | yes | Built-in Model Context Protocol stdio server (`lode mcp`) |
| `lsp` | yes | Built-in Language Server Protocol stdio server (`lode lsp`) |
| `daemon-client` | no | Optional IPC client for `lode-daemon` |
| `full` | no | Enables all CLI and `lode-core` features |

### From source

```bash
git clone https://github.com/manojpisini/lode.git
cd lode
cargo build --release -p lode-cli
```

> **Windows (GNU toolchain):** ensure `C:\msys64\ucrt64\bin` is in `PATH` when building with `stable-x86_64-pc-windows-gnu` (or use `stable-x86_64-pc-windows-msvc` with VS Build Tools).

## Quick Start

```bash
# Initialize global defaults
lode setup --defaults

# Scaffold a new project
lode init my-project --profile core/bare
cd my-project

# Run convention checks, secret scan, and health audit
lode check
lode scan secrets
lode health
```

## Key Workflows (v0.2.0)

### Diagnostics, SARIF & Journaled Fixes
```bash
lode check --format sarif          # Emit SARIF 2.1.0 report
lode scan secrets --no-cache       # Force fresh scan (covers .env / gitignored files)
lode fix                           # Apply convention fixes via write-ahead journal
lode undo                          # Roll back the last journaled transaction
lode journal list                  # Inspect recorded transactions
```

### Unified Packs & Layered Config
```bash
lode pack lint                     # Validate lode-pack.toml manifest and params
lode pack test                     # Run golden fixture tests for a pack
lode pack apply ./my-pack --dry-run
lode config show --origin          # Show every config key and which layer set it
```

### Built-in IDE & Agent Protocols
```bash
lode lsp --stdio                   # Start LODE LSP server (diagnostics + code actions)
lode mcp --stdio                   # Start LODE MCP server (tools, resources, prompts)
lode mcp --list-tools              # List available MCP tools
lode serve                         # Launch the 7-pane TUI dashboard
```

### Git, Environment, Packages & Daemon
```bash
lode git branch feat add-login
lode git commit "feat: add login page"
lode env check
lode pkg audit
lode daemon start
```

## Exit Codes

| Code | Meaning |
|---|---|
| `0` | Success / clean |
| `1` | General error |
| `2` | Convention violations found |
| `4` | Target already initialized / exists |
| `6` | Config schema mismatch |
| `7` | Secret or vulnerability findings |

## Configuration

Global configuration lives at `~/.lode/config.toml` and merges with project-level `.lode/project.toml`. Run `lode config show --origin` to inspect effective values and their source layer.

## Editor Extensions

- **VS Code**: `extensions/vscode-lode`
- **Neovim**: `extensions/lode.nvim`
- **Zed**: `extensions/zed-lode`

## Related Crates

- [**lode-core**](https://crates.io/crates/lode-core) — Pure synchronous core library
- [**lode-daemon**](https://crates.io/crates/lode-daemon) — Optional background file watcher daemon

> **Note:** `lode-mcp`, `lode-lsp`, and `lode-tui` were consolidated into `lode-cli` (`lode mcp`, `lode lsp`, `lode serve`) and `lode-core` in `v0.2.0` and are deprecated.

## License

MIT
