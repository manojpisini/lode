local M = {}

M.config = require("lode.config")
M.diagnostics = require("lode.diagnostics")
M.commands = require("lode.commands")

function M.setup_lsp()
  local group = vim.api.nvim_create_augroup("LodeLsp", { clear = true })
  vim.api.nvim_create_autocmd("FileType", {
    group = group,
    callback = function(ev)
      local bin = M.config.options.bin_path or "lode"
      if vim.fn.executable(bin) ~= 1 then
        return
      end
      local bufname = vim.api.nvim_buf_get_name(ev.buf)
      if bufname == "" then
        return
      end
      local root = vim.fs.root(ev.buf, { ".lode", ".git" }) or vim.fn.getcwd()
      vim.lsp.start({
        name = "lode-lsp",
        cmd = { bin, "lsp", "--stdio" },
        root_dir = root,
        init_options = { redactDiagnostics = true },
      }, { bufnr = ev.buf })
    end,
  })
end

function M.setup(opts)
  M.config.setup(opts or {})

  if M.config.options.enable_lsp then
    M.setup_lsp()
  end

  if M.config.options.enable_diagnostics then
    M.diagnostics.setup_autocmds()
  end

  if M.config.options.sign_column then
    M.diagnostics.setup_signs()
  end

  M.commands.setup()

  vim.api.nvim_create_user_command("LodeCheck", function(args)
    M.commands.check(args)
  end, { nargs = "?", complete = "file", desc = "Run lode check on a file or project" })

  vim.api.nvim_create_user_command("LodeFix", function(args)
    M.commands.fix(args)
  end, { nargs = "?", complete = "file", desc = "Auto-fix conventions via write-ahead journal" })

  vim.api.nvim_create_user_command("LodeScan", function(args)
    M.commands.scan(args)
  end, { nargs = "?", desc = "Scan project for secrets" })

  vim.api.nvim_create_user_command("LodeAudit", function()
    M.commands.audit()
  end, { desc = "Run full project audit" })

  vim.api.nvim_create_user_command("LodeUndo", function(args)
    M.commands.undo(args)
  end, { nargs = "?", desc = "Undo last (or specified) journaled transaction" })

  vim.api.nvim_create_user_command("LodeJournal", function(args)
    M.commands.journal(args)
  end, { nargs = "*", desc = "Inspect or GC journal transactions (list|gc)" })

  vim.api.nvim_create_user_command("LodePack", function(args)
    M.commands.pack(args)
  end, { nargs = "+", complete = "file", desc = "Manage packs (list|lint|test|dry-run|apply)" })

  vim.api.nvim_create_user_command("LodeConfigOrigin", function()
    M.commands.config_origin()
  end, { desc = "Show effective config with key origins" })

  vim.api.nvim_create_user_command("LodeInit", function(args)
    M.commands.init(args)
  end, { nargs = 1, complete = "file", desc = "Initialize a new lode project" })

  vim.api.nvim_create_user_command("LodeSync", function(args)
    M.commands.sync(args)
  end, { bang = true, desc = "Sync lode templates and config" })

  vim.api.nvim_create_user_command("LodeStatus", function()
    M.commands.status()
  end, { desc = "Show project health summary" })
end

return M
