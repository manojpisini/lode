# LODE — Zed Extension

Zed editor extension for [LODE](https://github.com/manojpisini/lode), the Local Opinionated Development Environment.

## Features

- Language Server Protocol integration via `lode lsp --stdio` (`lode-lsp`)
- Slash commands for `/check`, `/fix`, `/scan`, `/audit`, `/undo`, `/journal`, `/pack`, `/config-origin`, `/status`, and `/init`

## Installation

```bash
cargo install lode-cli
```

Then install the extension in Zed via **Extensions → Install Dev Extension**.

## Requirements

- [LODE CLI](https://crates.io/crates/lode-cli) installed (`lode`)

## Building

```bash
cargo build --manifest-path extensions/zed-lode/Cargo.toml --release
```

The WASM binary will be at `target/wasm32-wasi/release/zed-lode.wasm`.
