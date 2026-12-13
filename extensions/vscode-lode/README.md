# LODE — VS Code Extension

VS Code extension for [LODE](https://github.com/manojpisini/lode), the Local Opinionated Development Environment.

## Features

- **Live LSP integration (`lode lsp --stdio`):** Real-time secret & convention diagnostics, `@file` signature checks, hover info, document symbols, and quick-fix code actions (file rename, signature header insertion, secret redaction).
- **Journaled fixes & undo:** `LODE: Fix Conventions (Journaled)` with one-click Undo, `LODE: Undo Last Transaction`, and `LODE: List Journal Transactions`.
- **Secret scanning & project audit:** `LODE: Scan Secrets`, `LODE: Audit Project`, and status bar health indicator (`lode health --json`).
- **Unified packs & config:** `LODE: Pack Dry-Run Diff`, `LODE: Apply Pack`, and `LODE: Show Config With Origin`.

## Requirements

- [LODE CLI](https://crates.io/crates/lode-cli) installed and available in `PATH` (`lode`).

## Configuration

| Setting | Default | Description |
|---------|---------|-------------|
| `lode.binaryPath` | `lode` | Path to the `lode` CLI binary |
| `lode.enableLsp` | `true` | Start built-in LODE LSP server (`lode lsp --stdio`) |
| `lode.enableDiagnostics` | `true` | Enable LODE diagnostics on save and activation |
| `lode.enableDecorations` | `true` | Highlight findings with editor decorations |

## Commands

- `LODE: Check Conventions` (`lode.check`)
- `LODE: Fix Conventions (Journaled)` (`lode.fix`)
- `LODE: Scan Secrets` (`lode.scan`)
- `LODE: Audit Project` (`lode.audit`)
- `LODE: Undo Last Transaction` (`lode.undo`)
- `LODE: List Journal Transactions` (`lode.journal`)
- `LODE: Pack Dry-Run Diff` (`lode.packDryRun`)
- `LODE: Apply Pack` (`lode.packApply`)
- `LODE: Show Config With Origin` (`lode.configOrigin`)
- `LODE: Initialize Project` (`lode.init`)
- `LODE: Sync Templates` (`lode.sync`)
- `LODE: Show Status` (`lode.status`)
