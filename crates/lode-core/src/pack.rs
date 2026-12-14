//! Unified extension and template manifest (`lode-pack.toml`).
//!
//! Consolidates templates, archetypes, template bundles, recipes, snippets,
//! and LodePacks into a single manifest format with typed parameters,
//! conditional prompts, declared capability gates, `--dry-run` unified diffs,
//! `pack lint`, and `pack test` golden-fixture verification.

#![deny(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use camino::{Utf8Path, Utf8PathBuf};
use serde::{Deserialize, Serialize};

use crate::journal::{execute_txn, PlannedOp};
use crate::template::{render_template, RenderContext};
use crate::{scan_content, LodeError, ProjectLock, Result, ValidatedRoot};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PackKind {
    Template,
    Archetype,
    Bundle,
    Recipe,
    Snippet,
    Command,
    Policy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamType {
    String,
    Enum,
    Int,
    Bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackMeta {
    pub id: String,
    pub version: String,
    pub kind: PackKind,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub lode: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PackProvides {
    #[serde(default)]
    pub templates: Vec<String>,
    #[serde(default)]
    pub rules: Vec<String>,
    #[serde(default)]
    pub commands: Vec<String>,
    #[serde(default)]
    pub snippets: Vec<String>,
    #[serde(default)]
    pub recipes: Vec<String>,
    #[serde(default)]
    pub profiles: Vec<String>,
    #[serde(default)]
    pub hooks: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PackCapabilities {
    #[serde(default)]
    pub fs_write: Vec<String>,
    #[serde(default)]
    pub exec: Vec<String>,
    #[serde(default)]
    pub network: bool,
    #[serde(default)]
    pub env_read: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CapabilityDelta {
    pub added_fs_write: Vec<String>,
    pub added_exec: Vec<String>,
    pub network_escalated: bool,
    pub added_env_read: Vec<String>,
}

impl CapabilityDelta {
    pub fn is_escalation(&self) -> bool {
        self.network_escalated
            || !self.added_fs_write.is_empty()
            || !self.added_exec.is_empty()
            || !self.added_env_read.is_empty()
    }
}

pub fn capability_diff(old: &PackCapabilities, new: &PackCapabilities) -> CapabilityDelta {
    let old_fs: BTreeSet<&str> = old.fs_write.iter().map(String::as_str).collect();
    let old_exec: BTreeSet<&str> = old.exec.iter().map(String::as_str).collect();
    let old_env: BTreeSet<&str> = old.env_read.iter().map(String::as_str).collect();

    CapabilityDelta {
        added_fs_write: new
            .fs_write
            .iter()
            .filter(|p| !old_fs.contains(p.as_str()))
            .cloned()
            .collect(),
        added_exec: new
            .exec
            .iter()
            .filter(|p| !old_exec.contains(p.as_str()))
            .cloned()
            .collect(),
        network_escalated: !old.network && new.network,
        added_env_read: new
            .env_read
            .iter()
            .filter(|p| !old_env.contains(p.as_str()))
            .cloned()
            .collect(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackParam {
    pub name: String,
    #[serde(rename = "type")]
    pub param_type: ParamType,
    #[serde(default)]
    pub values: Vec<String>,
    #[serde(default)]
    pub range: Option<[i64; 2]>,
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub when: Option<String>,
    #[serde(default)]
    pub secret: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackManifest {
    pub pack: PackMeta,
    #[serde(default)]
    pub provides: PackProvides,
    #[serde(default)]
    pub capabilities: PackCapabilities,
    #[serde(default)]
    pub param: Vec<PackParam>,
}

impl PackManifest {
    pub fn load(pack_dir: &Utf8Path) -> Result<Self> {
        let path = pack_dir.join("lode-pack.toml");
        let raw = fs::read_to_string(path.as_std_path()).map_err(|source| LodeError::Io {
            path: path.as_std_path().to_path_buf(),
            source,
        })?;
        toml::from_str(&raw).map_err(|source| LodeError::TomlDeserialize {
            path: path.as_std_path().to_path_buf(),
            source: Box::new(source),
        })
    }

    pub fn format_permission_prompt(&self) -> String {
        let fs = if self.capabilities.fs_write.is_empty() {
            "none".to_string()
        } else {
            self.capabilities.fs_write.join(", ")
        };
        let exec = if self.capabilities.exec.is_empty() {
            "none".to_string()
        } else {
            self.capabilities.exec.join(", ")
        };
        let net = if self.capabilities.network {
            "yes"
        } else {
            "no"
        };
        format!(
            "Pack `{}` v{} requests: write=[{fs}], exec=[{exec}], network={net}",
            self.pack.id, self.pack.version
        )
    }
}

pub fn resolve_params(
    manifest: &PackManifest,
    answers: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>> {
    let mut resolved = BTreeMap::new();

    for param in &manifest.param {
        if let Some(cond) = &param.when {
            if !eval_when(cond, &resolved, answers) {
                continue;
            }
        }
        let val = answers
            .get(&param.name)
            .cloned()
            .or_else(|| param.default.clone())
            .ok_or_else(|| {
                LodeError::Message(format!("missing required pack parameter: `{}`", param.name))
            })?;

        validate_param_value(param, &val)?;
        resolved.insert(param.name.clone(), val);
    }

    Ok(resolved)
}

fn validate_param_value(param: &PackParam, val: &str) -> Result<()> {
    match param.param_type {
        ParamType::String => Ok(()),
        ParamType::Bool => match val {
            "true" | "false" => Ok(()),
            _ => Err(LodeError::Message(format!(
                "parameter `{}` expects bool ('true' or 'false'), got `{val}`",
                param.name
            ))),
        },
        ParamType::Enum => {
            if param.values.iter().any(|v| v == val) {
                Ok(())
            } else {
                Err(LodeError::Message(format!(
                    "parameter `{}` must be one of [{}], got `{val}`",
                    param.name,
                    param.values.join(", ")
                )))
            }
        }
        ParamType::Int => {
            let parsed: i64 = val.parse().map_err(|_| {
                LodeError::Message(format!(
                    "parameter `{}` expects an integer, got `{val}`",
                    param.name
                ))
            })?;
            if let Some([min, max]) = param.range {
                if parsed < min || parsed > max {
                    return Err(LodeError::Message(format!(
                        "parameter `{}` value {parsed} is outside [{min}, {max}]",
                        param.name
                    )));
                }
            }
            Ok(())
        }
    }
}

fn eval_when(
    cond: &str,
    resolved: &BTreeMap<String, String>,
    answers: &BTreeMap<String, String>,
) -> bool {
    let trimmed = cond.trim();
    if let Some((lhs, rhs)) = trimmed.split_once("==") {
        let key = lhs.trim();
        let expected = rhs.trim().trim_matches('\'').trim_matches('"');
        let actual = resolved
            .get(key)
            .or_else(|| answers.get(key))
            .map(String::as_str)
            .unwrap_or("");
        return actual == expected;
    }
    if let Some((lhs, rhs)) = trimmed.split_once("!=") {
        let key = lhs.trim();
        let expected = rhs.trim().trim_matches('\'').trim_matches('"');
        let actual = resolved
            .get(key)
            .or_else(|| answers.get(key))
            .map(String::as_str)
            .unwrap_or("");
        return actual != expected;
    }
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackDiffEntry {
    pub path: Utf8PathBuf,
    pub status: String,
    pub diff: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackDryRunReport {
    pub pack_id: String,
    pub files: Vec<PackDiffEntry>,
    pub secret_warnings: usize,
}

pub fn render_pack_dry_run(
    pack_dir: &Utf8Path,
    target_dir: &Utf8Path,
    answers: &BTreeMap<String, String>,
) -> Result<PackDryRunReport> {
    let manifest = PackManifest::load(pack_dir)?;
    let resolved = resolve_params(&manifest, answers)?;
    let mut ctx = RenderContext::new();
    for (k, v) in &resolved {
        ctx = ctx.with(k, v);
    }

    let templates_dir = pack_dir.join("templates");
    let mut files = Vec::new();
    let mut secret_warnings = 0usize;

    if templates_dir.exists() {
        let mut template_paths = Vec::new();
        collect_files(&templates_dir, &mut template_paths)?;
        template_paths.sort();

        for src in template_paths {
            let rel = src
                .strip_prefix(&templates_dir)
                .map_err(|e| LodeError::Message(e.to_string()))?;
            let raw = fs::read_to_string(src.as_std_path()).map_err(|source| LodeError::Io {
                path: src.as_std_path().to_path_buf(),
                source,
            })?;
            let rendered = render_template(&raw, &ctx);
            secret_warnings += scan_content(&rendered).len();

            let dest_path = target_dir.join(rel);
            let existing = fs::read_to_string(dest_path.as_std_path()).unwrap_or_default();
            let status = if !dest_path.exists() {
                "create"
            } else if existing == rendered {
                "unchanged"
            } else {
                "modify"
            };
            let diff = unified_diff(rel.as_str(), &existing, &rendered);
            files.push(PackDiffEntry {
                path: rel.to_path_buf(),
                status: status.to_string(),
                diff,
            });
        }
    }

    Ok(PackDryRunReport {
        pack_id: manifest.pack.id,
        files,
        secret_warnings,
    })
}

fn unified_diff(rel: &str, old: &str, new: &str) -> String {
    if old == new {
        return String::new();
    }
    let mut out = format!("--- a/{rel}\n+++ b/{rel}\n");
    for line in old.lines() {
        out.push('-');
        out.push_str(line);
        out.push('\n');
    }
    for line in new.lines() {
        out.push('+');
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackLintReport {
    pub pack_id: String,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl PackLintReport {
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

pub fn lint_pack(pack_dir: &Utf8Path) -> Result<PackLintReport> {
    let manifest = PackManifest::load(pack_dir)?;
    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    if manifest.pack.id.trim().is_empty() {
        errors.push("pack.id must not be empty".to_string());
    }
    if manifest.pack.version.trim().is_empty() {
        errors.push("pack.version must not be empty".to_string());
    }

    for cap in &manifest.capabilities.fs_write {
        if cap == "**" || cap == "/" || cap == "*" {
            warnings.push(format!("overly broad fs_write capability: `{cap}`"));
        }
    }
    for bin in &manifest.capabilities.exec {
        if matches!(bin.as_str(), "sh" | "bash" | "cmd" | "powershell") {
            warnings.push(format!("overly broad exec capability: `{bin}`"));
        }
    }

    for param in &manifest.param {
        if param.param_type == ParamType::Enum && param.values.is_empty() {
            errors.push(format!("enum param `{}` has no values", param.name));
        }
        if let Some([min, max]) = param.range {
            if min > max {
                errors.push(format!(
                    "int param `{}` has invalid range [{min}, {max}]",
                    param.name
                ));
            }
        }
        if let Some(def) = &param.default {
            if let Err(e) = validate_param_value(param, def) {
                errors.push(format!("invalid default for `{}`: {e}", param.name));
            }
        }
    }

    let templates_dir = pack_dir.join("templates");
    let mut all_template_text = String::new();
    if templates_dir.exists() {
        let mut paths = Vec::new();
        collect_files(&templates_dir, &mut paths)?;
        for p in paths {
            if let Ok(content) = fs::read_to_string(p.as_std_path()) {
                all_template_text.push_str(&content);
                all_template_text.push('\n');
            }
        }
        for param in &manifest.param {
            if !all_template_text.contains(&param.name) {
                warnings.push(format!("unused param `{}`", param.name));
            }
        }
    }

    Ok(PackLintReport {
        pack_id: manifest.pack.id,
        errors,
        warnings,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackTestReport {
    pub pack_id: String,
    pub passed: usize,
    pub failed: usize,
    pub mismatches: Vec<String>,
}

/// Runs golden-output tests for a pack (`tests/answers.toml` vs `tests/expected/`).
pub fn test_pack(pack_dir: &Utf8Path) -> Result<PackTestReport> {
    let manifest = PackManifest::load(pack_dir)?;
    let answers_path = pack_dir.join("tests").join("answers.toml");
    let expected_dir = pack_dir.join("tests").join("expected");

    let answers: BTreeMap<String, String> = if answers_path.exists() {
        let raw =
            fs::read_to_string(answers_path.as_std_path()).map_err(|source| LodeError::Io {
                path: answers_path.as_std_path().to_path_buf(),
                source,
            })?;
        toml::from_str(&raw).map_err(|e| LodeError::Message(e.to_string()))?
    } else {
        BTreeMap::new()
    };

    let temp_dir = std::env::temp_dir().join(format!(
        "lode-pack-test-{}-{}",
        std::process::id(),
        crate::diag_cache::now_ns()
    ));
    fs::create_dir_all(&temp_dir).map_err(|source| LodeError::Io {
        path: temp_dir.clone(),
        source,
    })?;
    let temp_utf8 = Utf8PathBuf::from_path_buf(temp_dir.clone())
        .map_err(|_| LodeError::Message("non-utf8 temp dir".to_string()))?;
    let dry = render_pack_dry_run(pack_dir, &temp_utf8, &answers);
    let _ = fs::remove_dir_all(&temp_dir);
    let dry = dry?;

    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut mismatches = Vec::new();

    if expected_dir.exists() {
        let mut expected_files = Vec::new();
        collect_files(&expected_dir, &mut expected_files)?;
        for exp in expected_files {
            let rel = exp
                .strip_prefix(&expected_dir)
                .map_err(|e| LodeError::Message(e.to_string()))?;
            let expected_text =
                fs::read_to_string(exp.as_std_path()).map_err(|source| LodeError::Io {
                    path: exp.as_std_path().to_path_buf(),
                    source,
                })?;
            let rendered_entry = dry.files.iter().find(|f| f.path == rel);
            match rendered_entry {
                Some(entry) => {
                    let rendered_text: String = entry
                        .diff
                        .lines()
                        .filter_map(|l| l.strip_prefix('+').filter(|_| !l.starts_with("+++")))
                        .collect::<Vec<_>>()
                        .join("\n");
                    if rendered_text.trim() == expected_text.trim() {
                        passed += 1;
                    } else {
                        failed += 1;
                        mismatches.push(format!("mismatch in `{}`", rel));
                    }
                }
                None => {
                    failed += 1;
                    mismatches.push(format!("missing rendered file `{}`", rel));
                }
            }
        }
    }

    Ok(PackTestReport {
        pack_id: manifest.pack.id,
        passed,
        failed,
        mismatches,
    })
}

fn collect_files(dir: &Utf8Path, out: &mut Vec<Utf8PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir.as_std_path()).map_err(|source| LodeError::Io {
        path: dir.as_std_path().to_path_buf(),
        source,
    })? {
        let entry = entry.map_err(|source| LodeError::Io {
            path: dir.as_std_path().to_path_buf(),
            source,
        })?;
        let p = Utf8PathBuf::from_path_buf(entry.path())
            .map_err(|p| LodeError::Message(format!("non-utf8 path: {}", p.display())))?;
        if p.is_dir() {
            collect_files(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GrantsStore {
    #[serde(default)]
    pub grants: BTreeMap<String, PackCapabilities>,
}

impl GrantsStore {
    pub fn load(root: &Utf8Path) -> Self {
        let path = root.join(".lode").join("grants.toml");
        let Ok(raw) = fs::read_to_string(path.as_std_path()) else {
            return Self::default();
        };
        toml::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self, root: &Utf8Path) -> Result<()> {
        let _lock = ProjectLock::acquire(root)?;
        let validated = ValidatedRoot::new(root)?;
        validated.create_dir_all(".lode")?;
        let raw = toml::to_string_pretty(self)?;
        validated.write_atomic(".lode/grants.toml", raw)?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackApplyReport {
    pub pack_id: String,
    pub version: String,
    pub files_written: Vec<Utf8PathBuf>,
    pub txn_id: Option<String>,
    pub dry_run: bool,
}

/// Applies a `lode-pack.toml` pack to `target_dir` through the write-ahead journal,
/// enforcing `.lode/grants.toml` capability approval and escalation checks.
pub fn apply_pack(
    pack_dir: &Utf8Path,
    target_dir: &Utf8Path,
    answers: &BTreeMap<String, String>,
    dry_run: bool,
    approve_caps: bool,
) -> Result<PackApplyReport> {
    let manifest = PackManifest::load(pack_dir)?;
    let mut grants = GrantsStore::load(target_dir);

    if let Some(existing) = grants.grants.get(&manifest.pack.id) {
        let delta = capability_diff(existing, &manifest.capabilities);
        if delta.is_escalation() && !approve_caps {
            return Err(LodeError::Message(format!(
                "pack `{}` requests additional capabilities (+write={:?}, +exec={:?}, +network={}); re-run with --approve",
                manifest.pack.id, delta.added_fs_write, delta.added_exec, delta.network_escalated
            )));
        }
    } else if (!manifest.capabilities.fs_write.is_empty()
        || !manifest.capabilities.exec.is_empty()
        || manifest.capabilities.network)
        && !approve_caps
        && !dry_run
    {
        return Err(LodeError::Message(format!(
            "{}; re-run with --approve to grant",
            manifest.format_permission_prompt()
        )));
    }

    let resolved = resolve_params(&manifest, answers)?;
    let mut ctx = RenderContext::new();
    for (k, v) in &resolved {
        ctx = ctx.with(k, v);
    }

    let templates_dir = pack_dir.join("templates");
    let mut planned_ops = Vec::new();
    let mut files_written = Vec::new();

    if templates_dir.exists() {
        let mut template_paths = Vec::new();
        collect_files(&templates_dir, &mut template_paths)?;
        template_paths.sort();

        for src in template_paths {
            let rel = src
                .strip_prefix(&templates_dir)
                .map_err(|e| LodeError::Message(e.to_string()))?;
            let raw = fs::read_to_string(src.as_std_path()).map_err(|source| LodeError::Io {
                path: src.as_std_path().to_path_buf(),
                source,
            })?;
            let rendered = render_template(&raw, &ctx);
            if !scan_content(&rendered).is_empty() {
                return Err(LodeError::Message(format!(
                    "refusing to write rendered template `{}` containing potential secret",
                    rel
                )));
            }
            files_written.push(rel.to_path_buf());
            if !dry_run {
                planned_ops.push(PlannedOp::Write {
                    path: Utf8PathBuf::from(rel.as_str().replace('\\', "/")),
                    contents: rendered.into_bytes(),
                });
            }
        }
    }

    let txn_id = if !dry_run && !planned_ops.is_empty() {
        let txn = execute_txn(
            target_dir,
            &format!("pack apply {}", manifest.pack.id),
            planned_ops,
        )?;
        grants
            .grants
            .insert(manifest.pack.id.clone(), manifest.capabilities.clone());
        grants.save(target_dir)?;
        Some(txn.id)
    } else {
        None
    };

    Ok(PackApplyReport {
        pack_id: manifest.pack.id,
        version: manifest.pack.version,
        files_written,
        txn_id,
        dry_run,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_diff_detects_escalations() {
        let v1 = PackCapabilities {
            fs_write: vec!["src/**".into()],
            exec: vec!["cargo".into()],
            network: false,
            env_read: vec![],
        };
        let v2 = PackCapabilities {
            fs_write: vec!["src/**".into(), ".github/**".into()],
            exec: vec!["cargo".into()],
            network: true,
            env_read: vec![],
        };
        let delta = capability_diff(&v1, &v2);
        assert!(delta.is_escalation());
        assert!(delta.network_escalated);
        assert_eq!(delta.added_fs_write, vec![".github/**"]);
    }

    #[test]
    fn pack_lint_test_and_dry_run_work_end_to_end() {
        let temp = tempfile::tempdir().unwrap();
        let pack_dir = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        fs::create_dir_all(pack_dir.join("templates")).unwrap();
        fs::create_dir_all(pack_dir.join("tests/expected")).unwrap();

        fs::write(
            pack_dir.join("lode-pack.toml"),
            r#"
[pack]
id = "acme/demo"
version = "0.1.0"
kind = "template"

[capabilities]
fs_write = ["README.md"]
exec = []
network = false

[[param]]
name = "service"
type = "string"
default = "api"
"#,
        )
        .unwrap();

        fs::write(pack_dir.join("templates/README.md"), "# {{ service }}\n").unwrap();
        fs::write(
            pack_dir.join("tests/answers.toml"),
            "service = \"billing\"\n",
        )
        .unwrap();
        fs::write(pack_dir.join("tests/expected/README.md"), "# billing\n").unwrap();

        let lint = lint_pack(&pack_dir).unwrap();
        assert!(lint.is_ok(), "unexpected lint errors: {:?}", lint.errors);

        let test_res = test_pack(&pack_dir).unwrap();
        assert_eq!(test_res.passed, 1);
        assert_eq!(test_res.failed, 0);

        let target_dir = tempfile::tempdir().unwrap();
        let target_utf8 = Utf8PathBuf::from_path_buf(target_dir.path().to_path_buf()).unwrap();
        let mut answers = BTreeMap::new();
        answers.insert("service".into(), "orders".into());

        // Requires --approve on first apply
        assert!(apply_pack(&pack_dir, &target_utf8, &answers, false, false).is_err());
        let applied = apply_pack(&pack_dir, &target_utf8, &answers, false, true).unwrap();
        assert!(applied.txn_id.is_some());
        assert_eq!(
            fs::read_to_string(target_utf8.join("README.md")).unwrap(),
            "# orders\n"
        );
        assert!(target_utf8.join(".lode/grants.toml").exists());
    }
}
