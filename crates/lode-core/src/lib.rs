#![cfg_attr(docsrs, feature(doc_cfg))]

//! # lode-core
//!
//! Core synchronous library for [**LODE**](https://github.com/manojpisini/lode) —
//! a lean, local-first, single-binary developer platform.
//!
//! `lode-core` contains **zero async runtime dependencies** and serves as the
//! single source of truth shared by `lode-cli` (CLI, TUI, MCP/LSP stdio
//! transports) and `lode-daemon` (optional `tokio` + `notify` file watcher).
//!
//! ## Architecture
//!
//! ```text
//! ┌──────────────────────────┐        ┌──────────────────────────┐
//! │         lode-cli         │        │       lode-daemon        │
//! │  CLI · TUI · MCP · LSP   │        │  tokio · notify · IPC    │
//! └────────────┬─────────────┘        └────────────┬─────────────┘
//!              │                                   │
//!              └─────────────────┬─────────────────┘
//!                                ▼
//! ┌──────────────────────────────────────────────────────────────┐
//! │                          lode-core                           │
//! │  Trust Boundary: ValidatedRoot · Process · redact            │
//! │  Diagnostics:    Finding · Report · DiagCache · SARIF 2.1.0  │
//! │  Mutations:      journal (write-ahead plans + undo)          │
//! │  Extensions:     pack (lode-pack.toml) · protocol (MCP/LSP)  │
//! │  Workflows:      convention · secrets · scaffold · git · env │
//! └──────────────────────────────────────────────────────────────┘
//! ```
//!
//! ## Security & Trust Boundary
//!
//! Every repository file, template, configuration, hook, plugin manifest, and
//! MCP/LSP payload is treated as **untrusted input**:
//!
//! - **Filesystem isolation ([`fs_safety::ValidatedRoot`])**: Canonicalizes
//!   every target path, rejects `..` traversal and symlinks that escape the
//!   workspace root, and performs atomic writes (`ReplaceFileW` on Windows,
//!   `rename` on Unix).
//! - **Subprocess validation ([`process::Process`])**: Rejects empty binary
//!   names, path separators in command names, and shell metacharacters.
//! - **Secret redaction ([`mod@redact`], [`diagnostics::Evidence::Redacted`])**:
//!   Secret findings cannot construct plaintext evidence variants, and output
//!   boundaries run [`redact()`] before emitting logs, JSON, SARIF, or MCP/LSP
//!   responses.
//! - **`unsafe` policy**: `#![deny(unsafe_code)]` is enforced across all
//!   modules except the single `ReplaceFileW` FFI call in [`fs_safety`].
//!
//! ## Subsystem Guide
//!
//! | Module | Purpose |
//! |---|---|
//! | [`fs_safety`] | Root-jailed path resolution and atomic file replacement |
//! | [`process`] | Validated child-process builder and execution |
//! | [`mod@redact`] | Output-boundary secret redaction |
//! | [`diagnostics`] | Unified `Finding` / `Report` / `Check`, `lode-ignore`, SARIF 2.1.0 |
//! | [`diag_cache`] | Per-project `(size, mtime, blake3)` incremental cache |
//! | [`journal`] | Write-ahead plans, pre-image backups, crash recovery, `undo` |
//! | [`pack`] | Unified `lode-pack.toml` manifest, typed params, dry-run diffs |
//! | [`protocol`] | Transport-agnostic MCP and LSP protocol handlers |
//! | [`convention`] | File/directory naming rules, `.gitignore`-aware walks, fixes |
//! | [`secrets`] | Aho-Corasick + regex secret scanner (including `.env`) |
//! | [`error`] | [`LodeError`], [`Result`], and CLI [`ExitCode`] mapping |
//! | [`scaffold`] | Project initialization (`init`, `sync`, `add`) |
//! | [`git`] | Conventional commits, branch helpers, hooks, changelogs |
//! | [`mod@env`] | `.env` lockfiles and drift detection |
//! | [`pkg`] | Package manager detection, audit, outdated, and updates |
//! | [`agent`] | Token-budgeted context compiler and agent policy generation |
//! | [`install`] | Plugin installation with capability gates and receipts |
//! | [`sandbox`] | Scoped execution policy constraints |
//! | [`secret_broker`] | AES-256-GCM encrypted secret vault (`vault` feature) |
//!
//! ## Cargo Feature Flags
//!
//! All features are enabled by default. Disable defaults for a minimal build:
//!
//! ```toml
//! [dependencies]
//! lode-core = { version = "0.2", default-features = false, features = ["conventions", "secrets", "pack"] }
//! ```
//!
//! | Feature | Default | Subsystem |
//! |---|---|---|
//! | `conventions` | yes | Naming rules, convention checks, and auto-fixes |
//! | `secrets` | yes | Secret scanner, baselines, and redaction |
//! | `scaffold` | yes | Project scaffolding (`init`, `sync`, `add`) |
//! | `pack` | yes | Unified `lode-pack.toml` packs |
//! | `vault` | yes | AES-256-GCM secret vault (`aes-gcm`, `getrandom`) |
//! | `git` | yes | Git workflow automation |
//! | `pkg` | yes | Package manager overlays |
//! | `agent` | yes | AI agent context & policy tools |
//! | `plugins` | yes | Subprocess plugin capability gates |
//! | `sandbox` | yes | Execution sandbox constraints |
//!
//! ## Quick Start
//!
//! ### Scan for secrets and emit SARIF 2.1.0
//!
//! ```rust,no_run
//! use camino::Utf8Path;
//! use lode_core::scan_secrets_report;
//!
//! fn main() -> lode_core::Result<()> {
//!     let report = scan_secrets_report(Utf8Path::new("."))?;
//!     let sarif = report.to_sarif()?;
//!     println!("{sarif}");
//!     Ok(())
//! }
//! ```
//!
//! ### Jail file writes with `ValidatedRoot`
//!
//! ```rust,no_run
//! use lode_core::ValidatedRoot;
//!
//! fn main() -> lode_core::Result<()> {
//!     let root = ValidatedRoot::new(".")?;
//!     root.write_atomic("notes/hello.txt", b"hello lode\n")?;
//!     Ok(())
//! }
//! ```
//!
//! ### Validate child processes with `Process`
//!
//! ```rust,no_run
//! use lode_core::Process;
//!
//! fn main() -> lode_core::Result<()> {
//!     let mut proc = Process::new("git")?;
//!     let out = proc.args(["status"]).current_dir(".").output()?;
//!     assert!(out.status.success());
//!     Ok(())
//! }
//! ```
//!
//! ## Error Handling & Exit Codes
//!
//! Fallible operations return [`error::Result<T>`] (`std::result::Result<T, LodeError>`).
//! [`LodeError`] maps deterministically to [`ExitCode`]:
//!
//! | Exit Code | Variant | Meaning |
//! |---|---|---|
//! | `0` | [`ExitCode::Ok`] | Clean / success |
//! | `1` | [`ExitCode::Error`] | I/O, parse, or general error |
//! | `2` | [`ExitCode::Violations`] | Convention violations found |
//! | `4` | [`ExitCode::Exists`] | Target already initialized |
//! | `6` | [`ExitCode::Schema`] | Config schema version mismatch |
//! | `7` | [`ExitCode::VulnOrSecret`] | Secret or vulnerability findings |

// Note: #![deny(unsafe_code)] is intentionally omitted because
// fs_safety.rs contains unsafe ReplaceFileW for atomic Windows replacements.

pub mod adopt;
pub mod agent;
pub mod agent_sim;
pub mod archetype;
pub mod assets;
pub mod audit;
pub mod cache;
pub mod catalog;
pub mod commands;
pub mod config;
pub mod context;
pub mod contract;
pub mod convention;
pub mod dep_graph;
pub mod diag_cache;
pub mod diagnose;
pub mod diagnostics;
pub mod env;
pub mod env_snapshot;
pub mod error;
pub mod file_manifest;
pub mod fs_safety;
pub mod git;
pub mod handoff;
pub mod hooks;
pub mod install;
pub mod ipc;
pub mod journal;
pub mod license;
pub mod lockfile;
pub mod migration;
pub mod organization;
pub mod pack;
pub mod pkg;
pub mod plan;
pub mod policies;
pub mod prereq;
pub mod process;
pub mod project_lock;
pub mod protocol;
pub mod receipt;
pub mod recipe;
pub mod redact;
pub mod registry;
pub mod release;
pub mod rules;
pub mod sandbox;
pub mod scaffold;
pub mod search_index;
#[cfg(feature = "vault")]
pub mod secret_broker;
pub mod secrets;
pub mod signature;
pub mod snippet;
pub mod task;
pub mod template;
pub mod template_bundle;
pub mod template_bundle_apply;
pub mod template_bundle_capture;
pub mod template_sync;
pub mod test_history;
pub mod time_tracker;
pub mod toolchain;
mod util;
pub mod workspace;

pub use adopt::{
    analyze_project, format_adoption_report, AdoptionReport, FrameworkInfo, LanguageInfo,
};
pub use agent::{
    agent_sync, generate_agent_policy, load_agent_plan, save_agent_plan, AgentConfig, AgentPlan,
    AgentTask, PolicyReport, SyncReport,
};
pub use assets::{command_names, default_assets, profile_names, recipe_names, template_paths};
pub use audit::{
    audit_project, audit_project_report, load_metrics, save_metrics, AuditReport, HygieneCheck,
};
pub use catalog::{
    build_catalog, export_catalog, resolve_intent, AssetCatalog, AssetCatalogEntry, BootstrapInfo,
    IntentResolution, ProjectInfo, RecommendedAction,
};
pub use commands::{
    default_lodepack_checksum_algorithm, export_lodepack, import_lodepack, LodePack, LodePackFile,
    LodePackManifest,
};
pub use config::{default_config, LodeConfig, SCHEMA_VERSION};
pub use context::{
    compile_context, estimate_token_count, CompileEntry, CompileReport, ContextPack, Decision,
    QualityGate,
};
pub use contract::{test_assets, AssetTestReport, AssetTestResult};
pub use convention::{
    check_path, check_path_report, check_path_report_with_options, fix_path, normalize_name,
    ConventionCheck, ConventionReport, ConventionViolation,
};
pub use dep_graph::{
    builtin_asset_deps, find_asset_by_provides, format_dep_graph_dot, format_dep_resolution_table,
    AssetDependency, AssetDeps, AssetResolution, DepConflict, DepEdge, DepGraphBuilder,
    DepGraphNode, DepResolution, DependencyGraph,
};
pub use diag_cache::{blake3_file, file_stat, is_likely_binary, DiagCache};
pub use diagnostics::{
    run_checks, Baseline, Category, Check, Confidence, DiagReport, DiagStats, Edit, Evidence,
    Finding, Fix, FixSafety, Location, Severity, SeverityPolicy, Verdict,
};
pub use env::*;
pub use error::{ExitCode, LodeError, Result};
pub use file_manifest::{
    add_managed_file, check_file_integrity, file_manifest_path, format_file_manifest_table,
    list_managed_files, load_file_manifest, remove_managed_file, save_file_manifest,
    FileCheckResult, FileEntry, FileManifest, ManagedBy,
};
pub use fs_safety::ValidatedRoot;
pub use git::*;
pub use handoff::{Handoff, HandoffDecision, HandoffFormat};
pub use hooks::{PluginInstallReceipt, PluginSecurity, *};
pub use install::{
    auto_register_assets, auto_register_global_assets, ensure_global_workspace, global_asset_dir,
    global_config_path, global_dir, load_global_config, save_global_config, setup_defaults,
    SetupReport,
};
pub use journal::{
    execute_txn, gc_journal, get_txn, list_txns, recover_pending, undo_txn, GcReport, JournalOp,
    JournalTxn, PlannedOp, RecoveryReport, TxnStatus, UndoReport,
};
pub use license::*;
pub use lockfile::{
    diff_locks, hash_file, load_lock, lockfile_path, new_lock, save_lock, update_lock, verify_lock,
    verify_lock_in, LockAssetEntry, LockDiff, LockVerifyReport, LodeLock,
};
pub use pack::{
    apply_pack, capability_diff, lint_pack, render_pack_dry_run, resolve_params, test_pack,
    CapabilityDelta, GrantsStore, PackApplyReport, PackCapabilities, PackDiffEntry,
    PackDryRunReport, PackKind, PackLintReport, PackManifest, PackMeta, PackParam, PackProvides,
    PackTestReport, ParamType,
};
pub use pkg::*;
pub use plan::{ApplyReport, Operation, Plan, PlanMetadata, PlanStatus, PlanValidation};
pub use prereq::*;
pub use process::Process;
pub use project_lock::ProjectLock;
pub use receipt::{CommandReceipt, NextAction, ReceiptResult, ReceiptStatus, ReceiptStep};
pub use recipe::*;
pub use redact::{redact, redact_findings};
pub use registry::{
    load_registry, prune_registry, register_project, registry_path, save_registry, ProjectRecord,
    Registry,
};
pub use release::*;
pub use rules::*;
pub use scaffold::{
    add_component_to_project, init_project, load_project_config, load_scaffold_lock,
    scaffold_lock_path, sync_project, AddRequest, InitRequest, ProjectConfig, ProjectDependency,
    ProjectSection, ScaffoldLock, ScaffoldLockEntry, ScaffoldReport,
};
pub use search_index::{
    build_search_index, load_search_index, save_search_index, search_index, IndexedEntry,
    SearchIndex, SearchQuery, SearchResult,
};
pub use secrets::{
    scan_content, scan_secrets, scan_secrets_report, scan_secrets_with_options, SecretCheck,
    SecretFinding, SecretScanReport,
};
pub use signature::*;
pub use snippet::*;
pub use task::*;
pub use template::{render_template, slug_to_class, slug_to_ident, RenderContext};
pub use template_sync::*;
pub use test_history::*;
pub use time_tracker::*;
pub use toolchain::*;
pub use workspace::*;

#[cfg(test)]
pub(crate) mod test_support {
    use std::sync::{Mutex, MutexGuard};

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    pub(crate) struct EnvGuard {
        key: &'static str,
        previous: Option<String>,
        _lock: MutexGuard<'static, ()>,
    }

    impl EnvGuard {
        pub(crate) fn set(key: &'static str, value: &str) -> Self {
            let lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let previous = std::env::var(key).ok();
            std::env::set_var(key, value);
            Self {
                key,
                previous,
                _lock: lock,
            }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            if let Some(value) = &self.previous {
                std::env::set_var(self.key, value);
            } else {
                std::env::remove_var(self.key);
            }
        }
    }
}
