# lode-assets

Cross-platform Node/`npx` CLI wrapper for [LODE](https://github.com/manojpisini/lode) asset discovery and management.

## Usage

```bash
npx lode-assets list
npx lode-assets show <name>
npx lode-assets search <query>
```

### Diagnostics & Binary Resolution

`lode-assets` resolves the `lode` executable in order:

1. `LODE_BIN` environment variable
2. `lode` on `PATH`
3. `$CARGO_HOME/bin/lode` (or `~/.cargo/bin/lode`)

Built-in helpers:

```bash
npx lode-assets doctor         # Check Node, lode, cargo, and uv availability
npx lode-assets which          # Print resolved lode binary path
npx lode-assets install-lode   # Install lode-cli via cargo
```

## License

MIT
