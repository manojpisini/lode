use std::{fs, path::PathBuf};

use camino::{Utf8Path, Utf8PathBuf};
use serde::{Deserialize, Serialize};

use crate::{
    check_path,
    diagnostics::{
        compute_fingerprint, run_checks, Category, Check, Confidence, DiagReport, DiagStats,
        Finding, Severity, Verdict,
    },
    scan_secrets, ConventionCheck, LodeConfig, LodeError, Result, SecretCheck, ValidatedRoot,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditReport {
    pub score: u8,
    pub convention_violations: usize,
    pub secret_findings: usize,
    pub license_present: bool,
    pub env_example_present: bool,
    pub readme_present: bool,
}

pub fn audit_project(path: &Utf8Path, config: &LodeConfig) -> Result<AuditReport> {
    let convention = check_path(path, config)?;
    let secrets = scan_secrets(path)?;
    let license_present = path.join("LICENSE").exists();
    let env_example_present = path.join(".env.example").exists();
    let readme_present = path.join("README.md").exists();
    let mut score = 100i32;
    score -= (convention.violations.len() as i32).min(20);
    score -= (secrets.findings.len() as i32 * 10).min(30);
    if !license_present {
        score -= 10;
    }
    if !env_example_present {
        score -= 5;
    }
    if !readme_present {
        score -= 5;
    }
    Ok(AuditReport {
        score: score.clamp(0, 100) as u8,
        convention_violations: convention.violations.len(),
        secret_findings: secrets.findings.len(),
        license_present,
        env_example_present,
        readme_present,
    })
}

pub fn save_metrics(path: &Utf8Path, report: &AuditReport) -> Result<Utf8PathBuf> {
    let root = ValidatedRoot::new(path)?;
    root.create_dir_all(".lode")?;
    let raw = serde_json::to_string_pretty(report)
        .map_err(|error| LodeError::Message(error.to_string()))?;
    root.write_atomic(".lode/metrics.json", raw)?;
    Ok(path.join(".lode").join("metrics.json"))
}

pub fn load_metrics(path: &Utf8Path) -> Result<AuditReport> {
    let metrics_path = path.join(".lode").join("metrics.json");
    let raw = fs::read_to_string(&metrics_path).map_err(|source| LodeError::Io {
        path: PathBuf::from(metrics_path.as_str()),
        source,
    })?;
    serde_json::from_str(&raw).map_err(|error| LodeError::Message(error.to_string()))
}

pub struct HygieneCheck;

impl Check for HygieneCheck {
    fn id(&self) -> &'static str {
        "hygiene"
    }

    fn version(&self) -> u32 {
        1
    }

    fn run(&self, root: &Utf8Path, _config: &LodeConfig) -> Result<DiagReport> {
        let mut findings = Vec::new();
        for (file, rule, msg) in [
            ("LICENSE", "hygiene/license", "missing LICENSE file"),
            (
                ".env.example",
                "hygiene/env-example",
                "missing .env.example file",
            ),
            ("README.md", "hygiene/readme", "missing README.md file"),
        ] {
            if !root.join(file).exists() {
                findings.push(Finding {
                    fingerprint: compute_fingerprint(rule, file, None),
                    rule: rule.to_string(),
                    category: Category::Hygiene,
                    severity: Severity::Warn,
                    confidence: Confidence::High,
                    message: msg.to_string(),
                    locations: vec![crate::diagnostics::Location {
                        path: Utf8PathBuf::from(file),
                        line: None,
                        column: None,
                        anchor: None,
                    }],
                    evidence: None,
                    fixes: Vec::new(),
                    suppressed: false,
                });
            }
        }
        Ok(DiagReport::new(
            root.to_path_buf(),
            "hygiene-v1",
            findings,
            DiagStats {
                files_checked: 3,
                cached_hits: 0,
                duration_ms: 0,
            },
        ))
    }
}

/// Runs convention, secret, and hygiene checks through the unified diagnostics engine.
pub fn audit_project_report(path: &Utf8Path, config: &LodeConfig) -> Result<DiagReport> {
    let mut report = run_checks(
        path,
        config,
        &[&ConventionCheck, &SecretCheck, &HygieneCheck],
    )?;
    if report.active_count() > 0 {
        report.verdict = Verdict::Fail;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::default_config;

    #[test]
    fn audit_scores_basic_project() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        fs::write(root.join("README.md"), "").unwrap();
        fs::write(root.join("LICENSE"), "MIT").unwrap();
        fs::write(root.join(".env.example"), "APP_NAME=test").unwrap();

        let report = audit_project(&root, &default_config()).unwrap();

        assert!(report.score >= 90);
    }
}
