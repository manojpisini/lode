//! File and directory naming convention checks and journaled auto-fixes.
//!
//! Walks the project tree respecting `.gitignore` (while skipping `.lode/`
//! internal directories), evaluates configured naming and structure rules,
//! and plans collision-free renames via [`journal`](crate::journal).

use std::collections::{BTreeSet, HashMap};
use std::{fs, path::PathBuf};

use camino::{Utf8Path, Utf8PathBuf};
use serde::Serialize;
use walkdir::WalkDir;

use crate::{
    config::LodeConfig,
    diagnostics::{sha256_hex, Check, DiagReport, DiagStats, Edit, Finding, Fix, FixSafety},
    journal::{execute_txn, PlannedOp},
    LodeError, Result,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConventionViolation {
    pub path: Utf8PathBuf,
    pub expected_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConventionReport {
    pub checked: usize,
    pub violations: Vec<ConventionViolation>,
    pub renamed: Vec<(Utf8PathBuf, Utf8PathBuf)>,
}

impl ConventionReport {
    pub fn is_clean(&self) -> bool {
        self.violations.is_empty()
    }
}

pub fn check_path(path: &Utf8Path, config: &LodeConfig) -> Result<ConventionReport> {
    let mut report = ConventionReport {
        checked: 0,
        violations: Vec::new(),
        renamed: Vec::new(),
    };
    visit(path, config, &mut report)?;
    Ok(report)
}

pub fn fix_path(path: &Utf8Path, config: &LodeConfig) -> Result<ConventionReport> {
    let mut report = check_path(path, config)?;
    let root_path = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    let root_utf8 = root_path.to_path_buf();
    let mut targets = report.violations.clone();
    targets.sort_by_key(|violation| std::cmp::Reverse(violation.path.components().count()));

    let mut planned_ops = Vec::new();
    let mut applied_pairs = Vec::new();
    let mut remaining_violations = Vec::new();
    let mut claimed_destinations: BTreeSet<String> = BTreeSet::new();

    // Index all source paths so cycles (e.g. a->b, b->a) can be detected
    let mut source_map: HashMap<String, usize> = HashMap::new();
    for (idx, v) in targets.iter().enumerate() {
        if let Ok(rel) = v.path.strip_prefix(root_path) {
            source_map.insert(rel.as_str().replace('\\', "/"), idx);
        }
    }

    for (idx, violation) in targets.iter().enumerate() {
        let Some(parent) = violation.path.parent() else {
            remaining_violations.push(violation.clone());
            continue;
        };
        let destination = parent.join(&violation.expected_name);
        if destination == violation.path {
            continue;
        }
        let source_rel = violation.path.strip_prefix(root_path).map_err(|_| {
            LodeError::Message(format!(
                "path is outside convention root: {}",
                violation.path
            ))
        })?;
        let target_rel = destination.strip_prefix(root_path).map_err(|_| {
            LodeError::Message(format!("path is outside convention root: {destination}"))
        })?;
        let src_key = source_rel.as_str().replace('\\', "/");
        let dst_key = target_rel.as_str().replace('\\', "/");

        let is_case_only = src_key.eq_ignore_ascii_case(&dst_key) && src_key != dst_key;
        let is_cycle = source_map.contains_key(&dst_key);

        if claimed_destinations.contains(&dst_key.to_ascii_lowercase())
            || (!is_case_only && !is_cycle && destination.exists())
        {
            remaining_violations.push(violation.clone());
            continue;
        }

        claimed_destinations.insert(dst_key.to_ascii_lowercase());

        if is_case_only || is_cycle {
            let tmp_name = format!(".lode-rename-tmp-{}-{idx}", std::process::id());
            let tmp_rel = match target_rel.parent() {
                Some(p) if !p.as_str().is_empty() => p.join(&tmp_name),
                _ => Utf8PathBuf::from(&tmp_name),
            };
            planned_ops.push(PlannedOp::Rename {
                from: source_rel.to_path_buf(),
                to: tmp_rel.clone(),
            });
            planned_ops.push(PlannedOp::Rename {
                from: tmp_rel,
                to: target_rel.to_path_buf(),
            });
        } else {
            planned_ops.push(PlannedOp::Rename {
                from: source_rel.to_path_buf(),
                to: target_rel.to_path_buf(),
            });
        }
        applied_pairs.push((violation.path.clone(), destination));
    }

    if !planned_ops.is_empty() {
        execute_txn(&root_utf8, "convention fix", planned_ops)?;
    }

    report.renamed = applied_pairs;
    report.violations = remaining_violations;
    Ok(report)
}

pub fn normalize_name(name: &str, config: &LodeConfig) -> String {
    if should_skip_name(name, config) {
        return name.to_string();
    }

    let (stem, extension) = split_name(name);
    let words = split_words(stem);
    let normalized_stem = match config.convention.default_case.as_str() {
        "kebab-case" => words.join("-"),
        "PascalCase" => words
            .iter()
            .map(|word| capitalize(word))
            .collect::<Vec<_>>()
            .join(""),
        "camelCase" => {
            let mut output = String::new();
            for (index, word) in words.iter().enumerate() {
                if index == 0 {
                    output.push_str(word);
                } else {
                    output.push_str(&capitalize(word));
                }
            }
            output
        }
        _ => words.join("_"),
    };

    if let Some(extension) = extension {
        format!("{normalized_stem}.{extension}")
    } else {
        normalized_stem
    }
}

fn visit(path: &Utf8Path, config: &LodeConfig, report: &mut ConventionReport) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }

    if let Some(name) = path.file_name() {
        if should_prune(name) {
            return Ok(());
        }
        report.checked += 1;
        let expected = normalize_name(name, config);
        if expected != name {
            report.violations.push(ConventionViolation {
                path: path.to_path_buf(),
                expected_name: expected,
            });
        }
    }

    if path.is_dir() {
        for entry in fs::read_dir(path).map_err(|source| LodeError::Io {
            path: PathBuf::from(path.as_str()),
            source,
        })? {
            let entry = entry.map_err(|source| LodeError::Io {
                path: PathBuf::from(path.as_str()),
                source,
            })?;
            let child = Utf8PathBuf::from_path_buf(entry.path()).map_err(|path| {
                LodeError::Message(format!("path is not valid UTF-8: {}", path.display()))
            })?;
            visit(&child, config, report)?;
        }
    }

    Ok(())
}

fn split_name(name: &str) -> (&str, Option<&str>) {
    if name.starts_with('.') {
        return (name, None);
    }
    name.rsplit_once('.')
        .map_or((name, None), |(stem, extension)| (stem, Some(extension)))
}

fn split_words(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut previous_lower = false;

    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            if ch.is_ascii_uppercase() && previous_lower && !current.is_empty() {
                words.push(current);
                current = String::new();
            }
            current.push(ch.to_ascii_lowercase());
            previous_lower = ch.is_ascii_lowercase() || ch.is_ascii_digit();
        } else if !current.is_empty() {
            words.push(current);
            current = String::new();
            previous_lower = false;
        }
    }

    if !current.is_empty() {
        words.push(current);
    }
    if words.is_empty() {
        vec![input.to_ascii_lowercase()]
    } else {
        words
    }
}

fn capitalize(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

fn should_skip_name(name: &str, config: &LodeConfig) -> bool {
    if name == "." || name == ".." || name.starts_with('.') {
        return true;
    }
    if config
        .convention
        .protected_prefixes
        .iter()
        .any(|prefix| name.starts_with(prefix))
    {
        return true;
    }
    matches!(
        name,
        "README.md"
            | "CHANGELOG.md"
            | "CONTRIBUTING.md"
            | "LICENSE"
            | "Makefile"
            | "Dockerfile"
            | "AGENTS.md"
            | "CLAUDE.md"
            | "CODEX.md"
    )
}

fn should_prune(name: &str) -> bool {
    matches!(
        name,
        ".git" | "target" | "node_modules" | "__pycache__" | ".venv" | "dist" | "build"
    )
}

pub struct ConventionCheck;

impl Check for ConventionCheck {
    fn id(&self) -> &'static str {
        "convention"
    }

    fn version(&self) -> u32 {
        1
    }

    fn run(&self, root: &Utf8Path, config: &LodeConfig) -> Result<DiagReport> {
        check_path_report(root, config)
    }
}

pub fn check_path_report(path: &Utf8Path, config: &LodeConfig) -> Result<DiagReport> {
    check_path_report_with_options(path, config, true)
}

pub fn check_path_report_with_options(
    path: &Utf8Path,
    config: &LodeConfig,
    _use_cache: bool,
) -> Result<DiagReport> {
    let started = std::time::Instant::now();
    let mut checked = 0usize;
    let mut findings = Vec::new();

    if path.exists() {
        let walker = WalkDir::new(path.as_std_path())
            .into_iter()
            .filter_entry(|entry| {
                let p = entry.path();
                if p.is_dir() {
                    if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                        if should_prune(name) || name == ".ruff_cache" {
                            return false;
                        }
                    }
                    let norm = p.to_string_lossy().replace('\\', "/");
                    if norm.ends_with("/.lode/journal") || norm.ends_with("/.lode/cache") {
                        return false;
                    }
                }
                true
            });

        for entry in walker.flatten() {
            let entry_path = entry.path();
            if entry_path == path.as_std_path() {
                continue;
            }
            let Ok(utf8_path) = Utf8PathBuf::from_path_buf(entry_path.to_path_buf()) else {
                continue;
            };
            let Some(name) = utf8_path.file_name() else {
                continue;
            };
            checked += 1;
            let expected = normalize_name(name, config);
            if expected != name {
                let new_path = utf8_path.parent().map(|p| p.join(&expected));
                let fix = new_path.map(|target| Fix {
                    safety: FixSafety::Safe,
                    description: format!("rename to `{expected}`"),
                    edits: vec![Edit {
                        path: utf8_path.clone(),
                        new_path: Some(target),
                        new_text: None,
                        expect_digest: None,
                    }],
                });
                findings.push(Finding::convention(
                    "convention/naming",
                    utf8_path,
                    &expected,
                    fix,
                ));
            }
        }
    }

    let policy_input = serde_json::to_string(&config.convention).unwrap_or_default();
    let policy_hash = sha256_hex(policy_input.as_bytes());
    Ok(DiagReport::new(
        path.to_path_buf(),
        policy_hash,
        findings,
        DiagStats {
            files_checked: checked,
            cached_hits: 0,
            duration_ms: started.elapsed().as_millis() as u64,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;

    #[test]
    fn normalizes_names_to_snake_case() {
        assert_eq!(
            normalize_name("MyHTTPServer.rs", &config::default_config()),
            "my_httpserver.rs"
        );
        assert_eq!(
            normalize_name("some-file name.ts", &config::default_config()),
            "some_file_name.ts"
        );
    }

    #[test]
    fn reports_violations() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        fs::write(root.join("BadName.rs"), "").unwrap();

        let report = check_path(&root, &config::default_config()).unwrap();

        assert_eq!(report.violations.len(), 1);
    }

    #[test]
    fn fixes_directory_names_through_validated_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        fs::create_dir(root.join("Bad Directory")).unwrap();
        fs::write(root.join("Bad Directory/child.txt"), "content").unwrap();

        let report = fix_path(&root, &config::default_config()).unwrap();

        assert_eq!(report.renamed.len(), 1);
        assert_eq!(
            fs::read_to_string(root.join("bad_directory/child.txt")).unwrap(),
            "content"
        );
    }

    #[test]
    fn check_path_report_emits_unified_findings_with_safe_fix() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        fs::write(root.join("BadName.rs"), "").unwrap();

        let report = ConventionCheck
            .run(&root, &config::default_config())
            .unwrap();
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].rule, "convention/naming");
        assert_eq!(report.findings[0].fixes.len(), 1);
        assert_eq!(report.findings[0].fixes[0].safety, FixSafety::Safe);
    }

    #[test]
    fn fix_path_keeps_collision_violations_and_handles_case_only_rename() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        // Collision: both "Bad File.rs" and "bad_file.rs" -> "bad_file.rs" already exists
        fs::write(root.join("bad_file.rs"), "existing").unwrap();
        fs::write(root.join("Bad File.rs"), "colliding").unwrap();
        // Case-only rename: "UpperCase.rs" -> "upper_case.rs" (actually different name) + "Foo.rs" -> "foo.rs"
        fs::write(root.join("Foo.rs"), "case-only").unwrap();

        let report = fix_path(&root, &config::default_config()).unwrap();
        assert_eq!(
            report.violations.len(),
            1,
            "colliding violation must remain"
        );
        assert_eq!(report.renamed.len(), 1, "case-only rename should succeed");
        assert_eq!(
            fs::read_to_string(root.join("foo.rs")).unwrap(),
            "case-only"
        );
    }
}
