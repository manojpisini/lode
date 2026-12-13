# lode.nvim

Neovim plugin for [LODE](https://github.com/manojpisini/lode) — a local developer tool (written in Rust) for convention checking, secret scanning, journaled fixes, packs, LSP, and project scaffolding.

## Requirements

- Neovim >= 0.9.0
- `lode` binary in your `$PATH` (or configured via `bin_path`)

## Installation

### [lazy.nvim](https://github.com/folke/lazy.nvim)

```lua
{
  "manojpisini/lode",
  -- or for a local checkout:
  -- dir = "~/path/to/lode/extensions/lode.nvim",
  config = function(plugin)
    vim.opt.rtp:append(plugin.dir .. "/extensions/lode.nvim")
    require("lode").setup({
      bin_path = "lode",
      enable_lsp = true,
      enable_diagnostics = true,
      sign_column = true,
      check_on_save = true,
    })
  end,
}
```

### [packer.nvim](https://github.com/wbthomason/packer.nvim)

```lua
use {
  "~/path/to/lode/extensions/lode.nvim",
  config = function()
    require("lode").setup({
      bin_path = "lode",
      enable_lsp = true,
      enable_diagnostics = true,
    })
  end,
}
```

### [vim-plug](https://github.com/junegunn/vim-plug)

```vim
Plug '~/path/to/lode/extensions/lode.nvim'

" In your init.vim / lua:
" lua require('lode').setup({ bin_path = 'lode' })
```

## Commands

| Command | Description |
|---|---|
| `:LodeCheck [path]` | Check file or project for naming convention violations |
| `:LodeFix [path]` | Auto-fix convention violations via write-ahead journal |
| `:LodeScan [path]` | Scan project for secrets |
| `:LodeAudit` | Run full project audit |
| `:LodeUndo [txn_id]` | Undo last (or specified) journaled transaction |
| `:LodeJournal [list\|gc\|recover]` | Inspect or prune journal transactions |
| `:LodePack <subcommand>` | Manage packs (`list`, `lint`, `test`, `dry-run`, `apply`) |
| `:LodeConfigOrigin` | Show effective config with key origins |
| `:LodeInit <name>` | Initialize a new LODE project |
| `:LodeSync` | Sync templates and config |
| `:LodeStatus` | Show project health summary in a floating window |

## Configuration

```lua
require("lode").setup({
  bin_path = "lode",           -- path to lode binary
  enable_lsp = true,           -- attach built-in `lode lsp --stdio`
  enable_diagnostics = true,   -- enable diagnostics integration
  sign_column = true,          -- show signs for violations
  check_on_save = true,        -- auto-run lode check on save
  scan_on_save = false,        -- auto-run lode scan on save
  diagnostics_level = vim.diagnostic.severity.WARN,
})
```

## API

```lua
local lode = require("lode")
lode.commands.check({ args = "path/to/file" })
lode.commands.scan({})
lode.diagnostics.run_check()
lode.diagnostics.run_scan()
```
