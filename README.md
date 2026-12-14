# LODE

[![CI](https://github.com/manojpisini/lode/actions/workflows/ci.yml/badge.svg)](https://github.com/manojpisini/lode/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/lode-cli.svg)](https://crates.io/crates/lode-cli)
[![docs.rs](https://img.shields.io/docsrs/lode-core)](https://docs.rs/lode-core/latest/lode_core/)
[![MIT License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**LODE** — an all-in-one local developer tool, written in Rust.  
Manage projects, track time, scan secrets, enforce conventions, run daemons, serve MCP/LSP protocols, manage plugins and packages, automate git workflows, manage template bundles, and export/import portable LodePacks.

> **Tooling policy:**
> - **Architecture:** Strictly one-way dependencies — `lode-cli → lode-core` and `lode-daemon → lode-core`. Neither `lode-cli` nor `lode-daemon` depends on the other, and `lode-core` is pure synchronous Rust (zero async runtime).
> - **Python (`uv` only):** All Python tooling, virtual environments, dependency resolution, and script execution in LODE workflows strictly use **`uv`** (`uv sync`, `uv run`, `uv pip`) — never raw `pip` or `python -m venv`.

## Crates.io packages

| Crate | Version | Description |
|---|---|---|
| [lode-cli](https://crates.io/crates/lode-cli) | [![crates.io](https://img.shields.io/crates/v/lode-cli.svg)](https://crates.io/crates/lode-cli) | Single `lode` binary: CLI, TUI (`tui` feature), MCP (`lode mcp`), LSP (`lode lsp`) — depends on `lode-core` |
| [lode-core](https://crates.io/crates/lode-core) | [![crates.io](https://img.shields.io/crates/v/lode-core.svg)](https://crates.io/crates/lode-core) | Pure synchronous core library: trust boundary, config, rules, diagnostics, journal, packs, secrets, protocol handlers |
| [lode-daemon](https://crates.io/crates/lode-daemon) | [![crates.io](https://img.shields.io/crates/v/lode-daemon.svg)](https://crates.io/crates/lode-daemon) | Optional background file watcher with token-authenticated IPC — depends on `lode-core` |

## Installation

### From crates.io (recommended)

```bash
cargo install lode-cli
```

### From source (GitHub)

```bash
git clone https://github.com/manojpisini/lode.git
cd lode
cargo build -p lode-cli
./target/debug/lode --help
```

### Requirements

- **Rust toolchain** (`stable-x86_64-pc-windows-gnu` or MSVC)
- **`uv`** (strictly required for any Python-based project/package/script workflows)
- **Windows (GNU toolchain)**: MSYS2 ucrt64 (`C:\msys64\ucrt64\bin` in `PATH`) for native deps, or use MSVC toolchain

### Windows GNU & custom `dlltool-stub`

When building with `stable-x86_64-pc-windows-gnu` without MSYS2's `dlltool.exe` on `PATH`, you can use the custom [`tools/dlltool-stub`](tools/dlltool-stub/README.md) helper. It resolves required Windows GNU import libraries (`.a` files) directly from your Rust toolchain directory and copies them to the linker output path (failing loudly if any import library is missing, never creating empty dummy archives):

```powershell
rustc tools/dlltool-stub/src/main.rs -O -o dlltool.exe
# Place dlltool.exe on PATH
```

## Quick start

```bash
# Set up lode with defaults
lode setup --defaults

# Create a new project
lode init my-project --profile core/bare

# Add components
lode add testing

# Check project health
lode health

# View configuration
lode config show

# Manage environment variables
lode env check
lode env add DATABASE_URL --secret

# Track time
lode time today
lode time report

# Git integration
lode git commit "feat: add new feature"
lode git branch feature login-system

# Start the TUI dashboard
lode serve
```

## Documentation

- **API & Crate Docs**: [docs.rs/lode-core](https://docs.rs/lode-core/latest/lode_core/) · [docs.rs/lode-daemon](https://docs.rs/lode-daemon/latest/lode_daemon/)
- **CLI Help**: run `lode <command> --help` or `lode explain <topic>`
- **Asset Shim (`npm/lode-assets`)**: see [npm/lode-assets/README.md](npm/lode-assets/README.md) for `npx lode-assets` usage

## Build

```bash
cargo check --workspace   # Check all 3 crates compile
cargo test --workspace    # Run all tests
cargo build -p lode-cli   # Build the CLI binary (includes MCP, LSP, TUI)
```

## License

MIT

## CLI Command Reference

| Command | Description | Key Subcommands |
|---|---|---|
| `setup` | Initialize lode defaults | `--defaults` |
| `init` / `new` | Create a new project | `--profile`, `--with`, `--dry-run`, `--lang` |
| `add` | Add a component | `--dry-run`, `--overwrite` |
| `sync` | Sync scaffold/agent/metrics | `--dry-run`, `--force`, `--section` |
| `info` | Show project info | `--json` |
| `config` | Configuration | `show`, `validate`, `diff`, `set`, `reset`, `edit` |
| `template` | Templates | `list`, `show`, `reset`, `validate`, `edit` |
| `template-bundle` | Template bundles | `capture`, `apply`, `validate`, `verify`, `show`, `preview` |
| `profile` | Profiles | `list`, `show`, `use`, `new`, `delete` |
| `recipe` | Recipes | `list`, `show`, `apply`, `compose`, `new` |
| `commands` | Custom command macros | `list`, `show`, `add`, `remove`, `run`, `edit` |
| `plugin` | Plugins | `list`, `search`, `add`, `remove`, `update`, `info` |
| `mcp` | MCP server | `--list-tools`, `--list-resources`, `--list-prompts` |
| `lsp` | LSP server | `--stdio`, `--capabilities` |
| `agent` | AI agents | `sync`, `status`, `export`, `plan`, `policy` |
| `agent-sim` | Agent simulation | `run` |
| `snippet` | Code snippets | `list`, `show`, `search`, `add`, `remove`, `export`, `edit` |
| `task` | Current task | `target`, `--no-store` |
| `dev` / `build` / `test` / `fmt` / `lint` | Workflow runners | — |
| `check` | Convention check | `path`, `--json`, `--fix` |
| `fix` | Auto-fix conventions | `path` |
| `rename` | Rename files | `path`, `--to` |
| `rules` | Convention rules | `list`, `check`, `validate` |
| `sign` | File signatures | `path`, `--ext`, `--force` |
| `stamp` | License headers | `path`, `--ext`, `--license` |
| `verify` | File verification | `--changed` |
| `clean` / `fresh` / `ship` | Build helpers | — |
| `release` | Version release | `version`, `--bump`, `--dry-run`, `--rollback` |
| `health` / `audit` | Project audit | — |
| `explain` / `doctor` | Helpers | `--fix`, `--json` |
| `scan` | Secret/code scanning | `secrets`, `foreign` |
| `git` | Git automation | `branch`, `commit`, `tag`, `changelog` |
| `hooks` | Git hooks | `list`, `status`, `test`, `run` |
| `env` | Env variables | `check`, `add`, `sync`, `use` |
| `license` | Licenses | `list`, `show`, `add`, `remove`, `set`, `check` |
| `projects` | Project registry | `list`, `cd`, `register`, `remove`, `health` |
| `toolchain` | Runtime toolchains | `list`, `status`, `add`, `remove`, `use`, `pin` |
| `pkg` | Package management | `list`, `outdated`, `update`, `audit`, `graph` |
| `time` | Time tracking | `today`, `show`, `report`, `clear` |
| `metrics` | Project metrics | `show`, `trend`, `baseline` |
| `file` | Managed files | `add`, `list`, `check`, `remove` |
| `context` | Context compilation | `compile`, `check` |
| `handoff` | Agent handoff | `generate` |
| `diagnose` | Error diagnosis | `check`, `list` |
| `docs` | Documentation | `open` |
| `dep-graph` | Dependency graph | `resolve`, `dot` |
| `cache` | Cache management | `stats`, `clear` |
| `env-snapshot` | Env snapshots | `list`, `diff` |
| `assets` | Asset catalog | `list`, `show`, `search` |
| `pack` / `plan` / `policy` | Project planning & packs | `list`, `apply`, `lint`, `test`, `dry-run`, `diff-caps` |
| `undo` / `journal` | Write-ahead journal & undo | `list`, `show`, `gc`, `recover` |
| `project` | Project config | `init`, `show` |
| `lock` / `receipts` | State tracking | `list`, `verify` |
| `archetype` | Archetype resolution | `list`, `resolve` |
| `sandbox` | Sandboxed execution | `create`, `run`, `clean` |
| `secret-vault` | Secret management | `list`, `get`, `set`, `grant` |
| `migration` | Schema migrations | `check`, `run` |
| `workspace` | Workspace management | `init`, `list`, `add`, `graph` |
| `daemon` | Background daemon | `start`, `stop`, `status`, `log` |
| `log` | Log management | `init`, `daemon`, `clear` |
| `export` / `import` | LodePack transfer | `--out`, `--force` |
| `serve` | TUI dashboard | `--pane`, `--no-color` |
| `self` / `upgrade` | Self-management | `info`, `clean`, `--check` |
| `completions` | Shell completions | `shell`, `--install` |
| `version` | Show version | — |
| `mc` / `tauri` / `gha` / `cp` | Domain helpers | — |

## Configuration

Global configuration lives at `~/.lode/config.toml` and merges with project-level `.lode/project.toml`. Run `lode config show --origin` to inspect effective values and their source layer.
