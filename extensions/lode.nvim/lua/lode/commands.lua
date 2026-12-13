local M = {}

function M.setup()
end

local function show_float(title, lines)
  vim.lsp.util.open_floating_preview(lines, "plain", { border = "rounded", title = " " .. title .. " " })
end

function M.check(args)
  local conf = require("lode.config").options
  local bin = conf.bin_path
  local path = (args.args and args.args ~= "") and args.args or vim.api.nvim_buf_get_name(0)
  if path == "" then
    path = "."
  end
  local cmd = { bin, "check", "--output", "json", path }
  vim.notify("[lode] checking " .. vim.fn.fnamemodify(path, ":."), vim.log.levels.INFO)
  local output = vim.fn.system(cmd)
  local ok, report = pcall(vim.json.decode, output)
  if ok and report then
    if report.violations and #report.violations == 0 then
      vim.notify("[lode] convention ok: checked " .. (report.checked or 0) .. " files", vim.log.levels.INFO)
    else
      M.show_violations(report)
    end
  elseif vim.v.shell_error ~= 0 then
    vim.notify("[lode] check failed: " .. output, vim.log.levels.ERROR)
  else
    vim.notify("[lode] " .. output, vim.log.levels.INFO)
  end
end

function M.fix(args)
  local conf = require("lode.config").options
  local bin = conf.bin_path
  local path = (args.args and args.args ~= "") and args.args or "."
  local output = vim.fn.system({ bin, "check", "--fix", "--output", "json", path })
  local ok, report = pcall(vim.json.decode, output)
  if ok and report then
    M.show_violations(report)
  else
    vim.notify("[lode] fix: " .. output, vim.log.levels.INFO)
  end
end

function M.show_violations(report)
  local lines = {}
  table.insert(lines, "Convention Violations")
  table.insert(lines, string.rep("=", 50))
  for _, v in ipairs(report.violations or {}) do
    table.insert(lines, v.path .. "  =>  " .. v.expected_name)
  end
  if report.renamed and #report.renamed > 0 then
    table.insert(lines, "")
    table.insert(lines, "Renamed")
    table.insert(lines, string.rep("=", 50))
    for _, r in ipairs(report.renamed) do
      table.insert(lines, r[1] .. "  ->  " .. r[2])
    end
  end
  show_float("Lode Check", lines)
end

function M.scan(args)
  local conf = require("lode.config").options
  local bin = conf.bin_path
  local path = (args.args and args.args ~= "") and args.args or vim.fn.expand("%:p:h")
  if path == "" then
    path = "."
  end
  local cmd = { bin, "scan", "secrets", "--output", "json", path }
  vim.notify("[lode] scanning for secrets in " .. vim.fn.fnamemodify(path, ":."), vim.log.levels.INFO)
  local output = vim.fn.system(cmd)
  local ok, report = pcall(vim.json.decode, output)
  if ok and report and report.findings then
    local active = {}
    for _, f in ipairs(report.findings) do
      if not f.suppressed then
        table.insert(active, f)
      end
    end
    if #active == 0 then
      local stats = report.stats or {}
      vim.notify(
        string.format("[lode] no secrets found (%d files, %d cached)", stats.files_checked or 0, stats.cached_hits or 0),
        vim.log.levels.INFO
      )
    else
      M.show_secret_findings(report, active)
    end
  elseif vim.v.shell_error ~= 0 then
    vim.notify("[lode] scan failed: " .. output, vim.log.levels.ERROR)
  else
    vim.notify("[lode] " .. output, vim.log.levels.INFO)
  end
end

function M.show_secret_findings(report, active)
  local lines = {}
  local stats = report.stats or {}
  table.insert(lines, "Secret Scan Results")
  table.insert(lines, string.rep("=", 50))
  table.insert(lines, string.format("Checked files: %d (cached: %d)", stats.files_checked or 0, stats.cached_hits or 0))
  table.insert(lines, "")
  for _, f in ipairs(active) do
    local loc = (f.locations and f.locations[1]) or {}
    table.insert(lines, string.format("%s:%d  [%s] %s", loc.path or "?", loc.line or 0, f.rule or "secret", f.message or ""))
  end
  show_float("Lode Scan", lines)
end

function M.audit()
  local bin = require("lode.config").options.bin_path
  local output = vim.fn.system({ bin, "audit" })
  show_float("Lode Audit", vim.split(output, "\n"))
end

function M.undo(args)
  local bin = require("lode.config").options.bin_path
  local cmd = { bin, "undo" }
  if args.args and args.args ~= "" then
    table.insert(cmd, args.args)
  end
  local output = vim.fn.system(cmd)
  if vim.v.shell_error ~= 0 then
    vim.notify("[lode] undo failed: " .. output, vim.log.levels.ERROR)
  else
    show_float("Lode Undo", vim.split(output, "\n"))
  end
end

function M.journal(args)
  local bin = require("lode.config").options.bin_path
  local sub = (args.fargs and args.fargs[1]) or "list"
  local cmd = { bin, "journal", sub }
  for i = 2, #(args.fargs or {}) do
    table.insert(cmd, args.fargs[i])
  end
  local output = vim.fn.system(cmd)
  show_float("Lode Journal", vim.split(output, "\n"))
end

function M.pack(args)
  local bin = require("lode.config").options.bin_path
  local cmd = { bin, "pack" }
  for _, a in ipairs(args.fargs or {}) do
    table.insert(cmd, a)
  end
  local output = vim.fn.system(cmd)
  show_float("Lode Pack", vim.split(output, "\n"))
end

function M.config_origin()
  local bin = require("lode.config").options.bin_path
  local output = vim.fn.system({ bin, "config", "show", "--origin" })
  show_float("Lode Config Origin", vim.split(output, "\n"))
end

function M.init(args)
  local bin = require("lode.config").options.bin_path
  local name = args.args
  if not name or name == "" then
    vim.notify("[lode] usage: LodeInit <project-name>", vim.log.levels.ERROR)
    return
  end
  local cmd = { bin, "init", name }
  vim.notify("[lode] initializing project: " .. name, vim.log.levels.INFO)
  local output = vim.fn.system(cmd)
  if vim.v.shell_error ~= 0 then
    vim.notify("[lode] init failed: " .. output, vim.log.levels.ERROR)
  else
    vim.notify("[lode] " .. output:gsub("\n", " "), vim.log.levels.INFO)
  end
end

function M.sync(args)
  local bin = require("lode.config").options.bin_path
  local cmd = { bin, "sync" }
  if args.bang then
    table.insert(cmd, "--force")
  end
  vim.notify("[lode] syncing templates and config", vim.log.levels.INFO)
  local output = vim.fn.system(cmd)
  if vim.v.shell_error ~= 0 then
    vim.notify("[lode] sync failed: " .. output, vim.log.levels.ERROR)
  else
    vim.notify("[lode] " .. output:gsub("\n", " "), vim.log.levels.INFO)
  end
end

function M.status()
  local bin = require("lode.config").options.bin_path
  local output = vim.fn.system({ bin, "health" })
  if vim.v.shell_error ~= 0 then
    vim.notify("[lode] status check failed", vim.log.levels.ERROR)
    return
  end
  show_float("Lode Health", vim.split(output, "\n"))
end

return M
