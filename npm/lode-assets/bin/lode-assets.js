#!/usr/bin/env node
"use strict";

const cp = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const pkg = require("../package.json");

const isWindows = process.platform === "win32";
const exeSuffix = isWindows ? ".exe" : "";

function isExecutableFile(candidate) {
  try {
    const stat = fs.statSync(candidate);
    return stat.isFile();
  } catch {
    return false;
  }
}

function resolveCommandOnPath(cmd) {
  const pathEnv = process.env.PATH || "";
  const dirs = pathEnv.split(path.delimiter).filter(Boolean);
  const exts = isWindows
    ? (process.env.PATHEXT || ".EXE;.CMD;.BAT").split(";")
    : [""];

  for (const dir of dirs) {
    for (const ext of exts) {
      const full = path.join(dir, cmd.endsWith(ext) ? cmd : `${cmd}${ext}`);
      if (isExecutableFile(full)) {
        return full;
      }
    }
  }
  return null;
}

function resolveLodeBinary() {
  const envBin = process.env.LODE_BIN;
  if (envBin && isExecutableFile(envBin)) {
    return envBin;
  }

  const onPath = resolveCommandOnPath("lode");
  if (onPath) {
    return onPath;
  }

  const cargoHome = process.env.CARGO_HOME || path.join(os.homedir(), ".cargo");
  const cargoBin = path.join(cargoHome, "bin", `lode${exeSuffix}`);
  if (isExecutableFile(cargoBin)) {
    return cargoBin;
  }

  return null;
}

function printHelp() {
  console.log(`lode-assets v${pkg.version}

Usage:
  lode-assets <subcommand> [args...]

Asset subcommands (forwarded to \`lode assets\`):
  list                 List available LODE assets, profiles, and templates
  show <name>          Inspect an asset definition
  search <query>       Search catalog assets

Utility subcommands:
  doctor               Check Node, lode binary, cargo, and uv availability
  which                Print resolved path to the lode binary
  install-lode         Install lode-cli via \`cargo install lode-cli\`
  --version, -V        Print lode-assets and lode versions
  --help, -h           Show this help message

Environment:
  LODE_BIN             Override path to the lode executable`);
}

function runDoctor() {
  const lodeBin = resolveLodeBinary();
  const cargoBin = resolveCommandOnPath("cargo");
  const uvBin = resolveCommandOnPath("uv");

  console.log(`lode-assets: v${pkg.version}`);
  console.log(`node:        ${process.version}`);
  console.log(`lode:        ${lodeBin || "NOT FOUND (run: cargo install lode-cli)"}`);
  console.log(`cargo:       ${cargoBin || "NOT FOUND"}`);
  console.log(`uv:          ${uvBin || "NOT FOUND (required for Python workflows)"}`);

  if (!lodeBin) {
    process.exit(1);
  }
  const ver = cp.spawnSync(lodeBin, ["version"], { encoding: "utf8", shell: false });
  if (ver.status === 0 && ver.stdout) {
    console.log(`lode ver:    ${ver.stdout.trim()}`);
  }
}

function installLode() {
  const cargoBin = resolveCommandOnPath("cargo");
  if (!cargoBin) {
    console.error("lode-assets: cargo not found on PATH. Install Rust from https://rustup.rs first.");
    process.exit(1);
  }
  console.log("Installing lode-cli via cargo...");
  const res = cp.spawnSync(cargoBin, ["install", "lode-cli"], {
    stdio: "inherit",
    shell: false,
  });
  process.exit(typeof res.status === "number" ? res.status : 1);
}

const rawArgs = process.argv.slice(2);
const first = rawArgs[0];

if (!first || first === "--help" || first === "-h" || first === "help") {
  printHelp();
  process.exit(0);
}

if (first === "--version" || first === "-V") {
  console.log(`lode-assets v${pkg.version}`);
  const lodeBin = resolveLodeBinary();
  if (lodeBin) {
    cp.spawnSync(lodeBin, ["version"], { stdio: "inherit", shell: false });
  }
  process.exit(0);
}

if (first === "doctor") {
  runDoctor();
  process.exit(0);
}

if (first === "which") {
  const lodeBin = resolveLodeBinary();
  if (!lodeBin) {
    console.error("lode binary not found. Set LODE_BIN or run: cargo install lode-cli");
    process.exit(1);
  }
  console.log(lodeBin);
  process.exit(0);
}

if (first === "install-lode") {
  installLode();
}

const lodeBin = resolveLodeBinary();
if (!lodeBin) {
  console.error(
    "lode-assets requires the LODE CLI binary.\n" +
      "Install it with: cargo install lode-cli (or run: lode-assets install-lode)\n" +
      "Or set LODE_BIN=/path/to/lode"
  );
  process.exit(1);
}

const result = cp.spawnSync(lodeBin, ["assets", ...rawArgs], {
  stdio: "inherit",
  shell: false,
});

if (result.error) {
  console.error(`lode-assets: failed to execute ${lodeBin}: ${result.error.message}`);
  process.exit(1);
}

if (typeof result.status === "number") {
  process.exit(result.status);
}
process.exit(result.signal ? 1 : 0);
