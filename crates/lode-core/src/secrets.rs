//! High-speed secret scanner with Aho-Corasick prefix prefiltering.
//!
//! Scans project files — intentionally including gitignored files such as
//! `.env` unless opted out — using a combined [`aho_corasick::AhoCorasick`]
//! prefix filter ahead of regex validators. Emits redacted findings and
//! unified [`DiagReport`] / SARIF 2.1.0 output.

use std::io::{BufRead, BufReader};
use std::sync::LazyLock;
use std::{fs, path::PathBuf};

use aho_corasick::AhoCorasick;
use camino::{Utf8Path, Utf8PathBuf};
use serde::Serialize;
use walkdir::WalkDir;

use crate::{
    config::LodeConfig,
    diag_cache::{file_stat, is_likely_binary, DiagCache},
    diagnostics::{Check, DiagReport, DiagStats, Finding},
    LodeError, Result,
};

static SECRET_PREFILTER: LazyLock<AhoCorasick> = LazyLock::new(|| {
    AhoCorasick::new([
        "-----BEGIN",
        "ghp_",
        "github_pat_",
        "AKIA",
        "ASIA",
        "ABIA",
        "ACCA",
        "AROA",
        "=",
        ":",
    ])
    .expect("valid secret prefilter patterns")
});

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SecretFinding {
    pub path: Utf8PathBuf,
    pub line: usize,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SecretScanReport {
    pub checked_files: usize,
    pub findings: Vec<SecretFinding>,
}

/// Scan a single text buffer in-memory (no file I/O) and return findings.
pub fn scan_content(content: &str) -> Vec<SecretFinding> {
    let mut findings = Vec::new();
    for (index, line) in content.lines().enumerate() {
        if let Some(kind) = classify_secret(line) {
            findings.push(SecretFinding {
                path: Utf8PathBuf::from("<buffer>"),
                line: index + 1,
                kind: kind.to_string(),
            });
        }
    }
    findings
}

pub fn scan_secrets(path: &Utf8Path) -> Result<SecretScanReport> {
    let mut report = SecretScanReport {
        checked_files: 0,
        findings: Vec::new(),
    };
    visit(path, &mut report)?;
    Ok(report)
}

fn visit(path: &Utf8Path, report: &mut SecretScanReport) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    if path.is_dir() {
        if path.file_name().is_some_and(|name| {
            matches!(
                name,
                ".git" | "target" | "node_modules" | ".venv" | ".ruff_cache"
            )
        }) || path.as_str().replace('\\', "/").ends_with("/.lode/journal")
            || path.as_str().replace('\\', "/").ends_with("/.lode/cache")
        {
            return Ok(());
        }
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
            visit(&child, report)?;
        }
        return Ok(());
    }

    if !is_text_candidate(path)
        || is_secret_allowlisted_path(path)
        || is_likely_binary(path.as_std_path())
    {
        return Ok(());
    }
    let contents = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("lode: warning: skipping unreadable file {}: {}", path, e);
            return Ok(());
        }
    };
    report.checked_files += 1;
    for (index, line) in contents.lines().enumerate() {
        if let Some(kind) = classify_secret(line) {
            report.findings.push(SecretFinding {
                path: path.to_path_buf(),
                line: index + 1,
                kind: kind.to_string(),
            });
        }
    }
    Ok(())
}

fn is_secret_allowlisted_path(path: &Utf8Path) -> bool {
    let Some(name) = path.file_name() else {
        return false;
    };
    matches!(name, ".env.example" | ".env.dist")
}

fn classify_secret(line: &str) -> Option<&'static str> {
    if !SECRET_PREFILTER.is_match(line) {
        return None;
    }
    if line.trim_start().starts_with("-----BEGIN") && line.contains("PRIVATE KEY-----") {
        return Some("private key");
    }
    if contains_github_token(line) {
        return Some("github token");
    }
    if contains_aws_access_key(line) {
        return Some("aws access key");
    }

    let (raw_key, raw_value) = split_assignment(line)?;
    let key = raw_key.trim().trim_matches('"');
    let value = raw_value.trim().trim_matches('"').trim_matches(',');
    let lower_key = key.to_ascii_lowercase();
    let lower_value = value.to_ascii_lowercase();

    if key.is_empty() || key.len() > 80 || key.chars().any(char::is_whitespace) {
        return None;
    }

    if is_secret_key(&lower_key) && looks_like_secret_value(value, &lower_value) {
        return Some("suspicious credential assignment");
    }
    None
}

fn contains_github_token(line: &str) -> bool {
    line.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ',' | ';'))
        .any(|part| {
            let trimmed = part.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_');
            (trimmed.starts_with("ghp_") && trimmed.len() >= 40)
                || (trimmed.starts_with("github_pat_") && trimmed.len() >= 40)
        })
}

fn contains_aws_access_key(line: &str) -> bool {
    if line.contains("redact(") {
        return false;
    }
    line.split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| {
            part.len() == 20
                && ["AKIA", "ASIA", "ABIA", "ACCA", "AROA"]
                    .iter()
                    .any(|prefix| part.starts_with(prefix))
                && part
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        })
}

fn looks_like_secret_value(value: &str, lower_value: &str) -> bool {
    if is_placeholder_secret_value(lower_value) {
        return false;
    }
    let value = value.trim();
    let distinct = value
        .chars()
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    distinct >= 6
        && value.len() >= 8
        && !value.chars().any(char::is_whitespace)
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '/' | '+' | '='))
}
fn is_secret_key(lower_key: &str) -> bool {
    if lower_key.contains("finding") || lower_key.contains("found") || lower_key.contains("count") {
        return false;
    }
    lower_key == "api_key"
        || lower_key == "apikey"
        || lower_key == "password"
        || lower_key == "private_key"
        || lower_key.ends_with("_api_key")
        || lower_key.ends_with("_token")
        || lower_key.ends_with("_secret")
        || lower_key.ends_with("_password")
}

fn split_assignment(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim();
    if trimmed.starts_with("//")
        || trimmed.starts_with('#')
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed.starts_with("<!--")
    {
        return None;
    }
    if let Some(pair) = trimmed.split_once('=') {
        return Some(pair);
    }
    trimmed.split_once(':')
}

fn is_placeholder_secret_value(value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() || value.len() < 8 {
        return true;
    }
    for needle in [
        "changeme",
        "change_me",
        "example",
        "placeholder",
        "dummy",
        "fake",
        "test",
        "todo",
        "redacted",
        "<",
        "your_",
        "none",
        "null",
    ] {
        if value.contains(needle) {
            return true;
        }
    }
    false
}
fn is_text_candidate(path: &Utf8Path) -> bool {
    if path
        .file_name()
        .is_some_and(|name| name.starts_with(".env"))
    {
        return true;
    }
    path.extension().is_none_or(|extension| {
        matches!(
            extension,
            "env"
                | "txt"
                | "md"
                | "toml"
                | "json"
                | "yaml"
                | "yml"
                | "rs"
                | "ts"
                | "js"
                | "py"
                | "go"
                | "java"
                | "c"
                | "cpp"
                | "h"
                | "hpp"
                | "sh"
                | "ps1"
        )
    })
}

pub struct SecretCheck;

impl Check for SecretCheck {
    fn id(&self) -> &'static str {
        "secrets"
    }

    fn version(&self) -> u32 {
        1
    }

    fn run(&self, root: &Utf8Path, _config: &LodeConfig) -> Result<DiagReport> {
        scan_secrets_report(root)
    }
}

/// Scans `path` and returns a unified `DiagReport` whose secret findings
/// always carry `Evidence::Redacted` (never plaintext secret values).
pub fn scan_secrets_report(path: &Utf8Path) -> Result<DiagReport> {
    scan_secrets_with_options(path, true, true)
}

/// Scans `path` with explicit cache and `.gitignore` behavior.
/// By default (`scan_ignored = true`), gitignored files such as `.env` are still scanned.
pub fn scan_secrets_with_options(
    path: &Utf8Path,
    use_cache: bool,
    scan_ignored: bool,
) -> Result<DiagReport> {
    let started = std::time::Instant::now();
    let policy_hash = "secrets-builtin-v1";
    let is_dir = path.is_dir();
    let mut cache = if use_cache && is_dir {
        DiagCache::load(path)
    } else {
        DiagCache::default()
    };
    let mut cache_dirty = false;
    let mut checked_files = 0usize;
    let mut cached_hits = 0usize;
    let mut findings = Vec::new();

    if path.exists() {
        let gitignore_rules = if scan_ignored {
            Vec::new()
        } else {
            load_gitignore_rules(path)
        };
        let walker = WalkDir::new(path.as_std_path())
            .into_iter()
            .filter_entry(|entry| {
                let p = entry.path();
                if p.is_dir() {
                    if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                        if matches!(
                            name,
                            ".git" | "target" | "node_modules" | ".venv" | ".ruff_cache"
                        ) {
                            return false;
                        }
                    }
                    let norm = p.to_string_lossy().replace('\\', "/");
                    if norm.ends_with("/.lode/journal") || norm.ends_with("/.lode/cache") {
                        return false;
                    }
                }
                gitignore_rules.is_empty()
                    || !is_gitignored(p, path.as_std_path(), &gitignore_rules)
            });

        for entry in walker.flatten() {
            let entry_path = entry.path();
            if !entry_path.is_file() {
                continue;
            }
            let Ok(utf8_path) = Utf8PathBuf::from_path_buf(entry_path.to_path_buf()) else {
                continue;
            };
            if !is_text_candidate(&utf8_path)
                || is_secret_allowlisted_path(&utf8_path)
                || is_likely_binary(entry_path)
            {
                continue;
            }

            checked_files += 1;
            let rel = utf8_path
                .strip_prefix(path)
                .map(|r| r.as_str().replace('\\', "/"))
                .unwrap_or_else(|_| utf8_path.as_str().replace('\\', "/"));

            if use_cache && is_dir {
                if let Ok((size, mtime_ns)) = file_stat(entry_path) {
                    let key = DiagCache::make_key(&rel, "secrets", 1, policy_hash);
                    match cache.lookup_or_hash(&key, entry_path, size, mtime_ns) {
                        Ok((Some(cached_findings), new_hash)) => {
                            cached_hits += 1;
                            findings.extend(cached_findings.iter().cloned());
                            if let Some(hash) = new_hash {
                                let cloned = cached_findings.to_vec();
                                cache.insert(key, size, mtime_ns, hash, cloned);
                                cache_dirty = true;
                            }
                            continue;
                        }
                        Ok((None, Some(hash))) => {
                            let file_findings = scan_file_lines(&utf8_path);
                            findings.extend(file_findings.iter().cloned());
                            cache.insert(key, size, mtime_ns, hash, file_findings);
                            cache_dirty = true;
                            continue;
                        }
                        _ => {}
                    }
                }
            }

            findings.extend(scan_file_lines(&utf8_path));
        }
    }

    if cache_dirty && is_dir {
        let _ = cache.save(path);
    }

    Ok(DiagReport::new(
        path.to_path_buf(),
        policy_hash,
        findings,
        DiagStats {
            files_checked: checked_files,
            cached_hits,
            duration_ms: started.elapsed().as_millis() as u64,
        },
    ))
}

fn load_gitignore_rules(root: &Utf8Path) -> Vec<String> {
    let gi = root.join(".gitignore");
    let Ok(raw) = fs::read_to_string(gi.as_std_path()) else {
        return Vec::new();
    };
    raw.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('!'))
        .map(|l| l.trim_start_matches('/').trim_end_matches('/').to_string())
        .collect()
}

fn is_gitignored(path: &std::path::Path, root: &std::path::Path, rules: &[String]) -> bool {
    let Ok(rel) = path.strip_prefix(root) else {
        return false;
    };
    let rel_str = rel.to_string_lossy().replace('\\', "/");
    if rel_str.is_empty() {
        return false;
    }
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    rules.iter().any(|rule| {
        if let Some(ext) = rule.strip_prefix("*.") {
            name.ends_with(&format!(".{ext}"))
        } else {
            rel_str == *rule || rel_str.starts_with(&format!("{rule}/")) || name == rule.as_str()
        }
    })
}

fn scan_file_lines(path: &Utf8Path) -> Vec<Finding> {
    let Ok(file) = fs::File::open(path.as_std_path()) else {
        return Vec::new();
    };
    let reader = BufReader::new(file);
    let mut findings = Vec::new();
    for (index, line_res) in reader.lines().enumerate() {
        let Ok(line) = line_res else {
            return findings;
        };
        if let Some(kind) = classify_secret(&line) {
            let rule = match kind {
                "private key" => "secrets/private-key",
                "github token" => "secrets/github-token",
                "aws access key" => "secrets/aws-access-key",
                _ => "secrets/credential-assignment",
            };
            let mut finding = Finding::secret(rule, path.to_path_buf(), index + 1, kind, &line);
            if crate::diagnostics::is_line_suppressed(&line, rule, &crate::diagnostics::today_ymd())
            {
                finding.suppressed = true;
            }
            findings.push(finding);
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_suspicious_assignments() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        fs::write(root.join("src.rs"), "API_KEY=real-value\n").unwrap();

        let report = scan_secrets(&root).unwrap();

        assert_eq!(report.findings.len(), 1);
    }

    #[test]
    fn scans_env_files_and_skips_examples() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        fs::write(root.join(".env"), "API_KEY=real-value\n").unwrap();
        fs::write(root.join(".env.example"), "API_KEY=real-value\n").unwrap();

        let report = scan_secrets(&root).unwrap();

        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].path.file_name(), Some(".env"));
    }

    #[test]
    fn canary_secret_never_appears_in_unified_report_or_sarif() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        let canary = format!("ghp_{}", "CANARY9876543210ABCDEFGHIJKLMNOPQRSTUVWXYZ");
        fs::write(root.join(".env"), format!("GITHUB_TOKEN={canary}\n")).unwrap();

        let report = scan_secrets_report(&root).unwrap();
        assert_eq!(report.findings.len(), 1);

        let json = report.to_json().unwrap();
        let sarif = report.to_sarif().unwrap();
        assert!(!json.contains(&canary), "JSON output leaked canary");
        assert!(!sarif.contains(&canary), "SARIF output leaked canary");
    }
}
