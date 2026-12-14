//! Unified diagnostics engine and SARIF 2.1.0 reporting.
//!
//! Defines [`Finding`], [`DiagReport`], [`Check`], [`Fix`], [`Edit`], and
//! [`Evidence::Redacted`], replacing legacy per-tool report types with a
//! single schema that feeds CLI output, JSON, SARIF 2.1.0, LSP diagnostics
//! and code actions, MCP tool results, and the TUI.
//!
//! - **Line-independent fingerprints** survive edits above a finding.
//! - **Type-safe redaction** (`Evidence::Redacted`) prevents secret leaks at
//!   compile time.
//! - **Inline suppressions** (`lode-ignore: <rule> -- <reason> [until=YYYY-MM-DD]`)
//!   require a reason and honor expiration dates.

#![deny(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::time::Instant;

use camino::{Utf8Path, Utf8PathBuf};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{LodeConfig, LodeError, ProjectLock, Result, ValidatedRoot};

pub const DIAG_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Convention,
    Secret,
    Vuln,
    Env,
    Hygiene,
    Health,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warn,
    Error,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub path: Utf8PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
}

/// Evidence attached to a finding. Secret findings must use `Evidence::Redacted`
/// so plaintext secrets cannot cross serialization or output boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Evidence {
    Redacted {
        secret_kind: String,
        len: usize,
        prefix: String,
        digest: String,
    },
    Text {
        value: String,
    },
}

impl Evidence {
    /// Builds a redacted evidence record from a sensitive token or line.
    pub fn redacted(secret_kind: impl Into<String>, raw: &str) -> Self {
        let trimmed = raw.trim();
        let prefix: String = if trimmed.chars().count() > 8 {
            trimmed.chars().take(4).collect()
        } else {
            String::new()
        };
        Self::Redacted {
            secret_kind: secret_kind.into(),
            len: trimmed.len(),
            prefix,
            digest: sha256_hex(trimmed.as_bytes()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixSafety {
    Safe,
    Review,
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    pub path: Utf8PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_path: Option<Utf8PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expect_digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fix {
    pub safety: FixSafety,
    pub description: String,
    pub edits: Vec<Edit>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub fingerprint: String,
    pub rule: String,
    pub category: Category,
    pub severity: Severity,
    pub confidence: Confidence,
    pub message: String,
    pub locations: Vec<Location>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<Evidence>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixes: Vec<Fix>,
    #[serde(default)]
    pub suppressed: bool,
}

impl Finding {
    /// Constructs a convention finding with a stable, line-independent fingerprint.
    pub fn convention(
        rule: impl Into<String>,
        path: impl Into<Utf8PathBuf>,
        expected_name: &str,
        fix: Option<Fix>,
    ) -> Self {
        let rule = rule.into();
        let path = path.into();
        let fingerprint = compute_fingerprint(&rule, path.as_str(), Some(expected_name));
        Self {
            fingerprint,
            rule,
            category: Category::Convention,
            severity: Severity::Error,
            confidence: Confidence::High,
            message: format!("expected name `{expected_name}`"),
            locations: vec![Location {
                path,
                line: None,
                column: None,
                anchor: Some(expected_name.to_string()),
            }],
            evidence: Some(Evidence::Text {
                value: expected_name.to_string(),
            }),
            fixes: fix.into_iter().collect(),
            suppressed: false,
        }
    }

    /// Constructs a secret finding. Enforces `Evidence::Redacted` by construction.
    pub fn secret(
        rule: impl Into<String>,
        path: impl Into<Utf8PathBuf>,
        line: usize,
        secret_kind: &str,
        raw_line: &str,
    ) -> Self {
        let rule = rule.into();
        let path = path.into();
        let evidence = Evidence::redacted(secret_kind, raw_line);
        let anchor = match &evidence {
            Evidence::Redacted { digest, .. } => digest.clone(),
            Evidence::Text { value } => value.clone(),
        };
        let fingerprint = compute_fingerprint(&rule, path.as_str(), Some(&anchor));
        Self {
            fingerprint,
            rule,
            category: Category::Secret,
            severity: Severity::Critical,
            confidence: Confidence::High,
            message: format!("potential secret detected ({secret_kind})"),
            locations: vec![Location {
                path,
                line: Some(line),
                column: None,
                anchor: Some(anchor),
            }],
            evidence: Some(evidence),
            fixes: Vec::new(),
            suppressed: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Pass,
    Fail,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DiagStats {
    pub files_checked: usize,
    pub cached_hits: usize,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagReport {
    pub schema: u32,
    pub tool_version: String,
    pub root: Utf8PathBuf,
    pub policy_hash: String,
    pub findings: Vec<Finding>,
    pub stats: DiagStats,
    pub verdict: Verdict,
}

impl DiagReport {
    pub fn new(
        root: impl Into<Utf8PathBuf>,
        policy_hash: impl Into<String>,
        findings: Vec<Finding>,
        stats: DiagStats,
    ) -> Self {
        let active_findings = findings.iter().any(|f| !f.suppressed);
        Self {
            schema: DIAG_SCHEMA_VERSION,
            tool_version: env!("CARGO_PKG_VERSION").to_string(),
            root: root.into(),
            policy_hash: policy_hash.into(),
            findings,
            stats,
            verdict: if active_findings {
                Verdict::Fail
            } else {
                Verdict::Pass
            },
        }
    }

    pub fn active_count(&self) -> usize {
        self.findings.iter().filter(|f| !f.suppressed).count()
    }

    /// Marks any finding whose fingerprint appears in `baseline` as suppressed
    /// and updates `verdict`.
    pub fn apply_baseline(&mut self, baseline: &Baseline) {
        for f in &mut self.findings {
            if baseline.fingerprints.contains(&f.fingerprint) {
                f.suppressed = true;
            }
        }
        self.verdict = if self.active_count() > 0 {
            Verdict::Fail
        } else {
            Verdict::Pass
        };
    }

    /// Returns `true` if any active (unsuppressed) finding meets or exceeds the
    /// configured severity threshold for its category.
    pub fn fails_policy(&self, policy: &SeverityPolicy) -> bool {
        self.findings
            .iter()
            .filter(|f| !f.suppressed)
            .any(|f| f.severity >= policy.threshold(f.category))
    }

    pub fn to_json(&self) -> Result<String> {
        serde_json::to_string_pretty(self).map_err(|e| LodeError::Message(e.to_string()))
    }

    /// Renders the report as SARIF 2.1.0 JSON for CI and editor ingestion.
    pub fn to_sarif(&self) -> Result<String> {
        let mut rules_map: BTreeMap<&str, &Finding> = BTreeMap::new();
        for f in &self.findings {
            rules_map.entry(f.rule.as_str()).or_insert(f);
        }

        let rules: Vec<serde_json::Value> = rules_map
            .values()
            .map(|f| {
                serde_json::json!({
                    "id": f.rule,
                    "shortDescription": { "text": f.message },
                    "defaultConfiguration": { "level": sarif_level(f.severity) }
                })
            })
            .collect();

        let results: Vec<serde_json::Value> = self
            .findings
            .iter()
            .filter(|f| !f.suppressed)
            .map(|f| {
                let locations: Vec<serde_json::Value> = f
                    .locations
                    .iter()
                    .map(|loc| {
                        let mut region = serde_json::Map::new();
                        if let Some(line) = loc.line {
                            region.insert("startLine".to_string(), serde_json::json!(line));
                        }
                        if let Some(col) = loc.column {
                            region.insert("startColumn".to_string(), serde_json::json!(col));
                        }
                        let mut physical = serde_json::json!({
                            "artifactLocation": { "uri": loc.path.as_str() }
                        });
                        if !region.is_empty() {
                            physical["region"] = serde_json::Value::Object(region);
                        }
                        serde_json::json!({ "physicalLocation": physical })
                    })
                    .collect();

                serde_json::json!({
                    "ruleId": f.rule,
                    "level": sarif_level(f.severity),
                    "message": { "text": f.message },
                    "locations": locations,
                    "partialFingerprints": {
                        "primaryLocationLineHash": f.fingerprint
                    }
                })
            })
            .collect();

        let sarif = serde_json::json!({
            "$schema": "https://raw.githubusercontent.com/oasis-tcs/sarif-spec/main/Schemata/sarif-schema-2.1.0.json",
            "version": "2.1.0",
            "runs": [{
                "tool": {
                    "driver": {
                        "name": "LODE",
                        "version": self.tool_version,
                        "rules": rules
                    }
                },
                "results": results
            }]
        });

        serde_json::to_string_pretty(&sarif).map_err(|e| LodeError::Message(e.to_string()))
    }
}

pub trait Check: Send + Sync {
    fn id(&self) -> &'static str;
    fn version(&self) -> u32;
    fn run(&self, root: &Utf8Path, config: &LodeConfig) -> Result<DiagReport>;
}

/// Runs multiple checks against `root` and merges them into a single `DiagReport`.
pub fn run_checks(
    root: &Utf8Path,
    config: &LodeConfig,
    checks: &[&dyn Check],
) -> Result<DiagReport> {
    let started = Instant::now();
    let mut findings = Vec::new();
    let mut files_checked = 0usize;
    let mut cached_hits = 0usize;
    let mut policy_inputs = String::new();

    for check in checks {
        let sub = check.run(root, config)?;
        findings.extend(sub.findings);
        files_checked += sub.stats.files_checked;
        cached_hits += sub.stats.cached_hits;
        policy_inputs.push_str(check.id());
        policy_inputs.push(':');
        policy_inputs.push_str(&check.version().to_string());
        policy_inputs.push(':');
        policy_inputs.push_str(&sub.policy_hash);
        policy_inputs.push(';');
    }

    Ok(DiagReport::new(
        root.to_path_buf(),
        sha256_hex(policy_inputs.as_bytes()),
        findings,
        DiagStats {
            files_checked,
            cached_hits,
            duration_ms: started.elapsed().as_millis() as u64,
        },
    ))
}

pub fn compute_fingerprint(rule: &str, path: &str, anchor: Option<&str>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(rule.as_bytes());
    hasher.update(b"\0");
    hasher.update(path.as_bytes());
    hasher.update(b"\0");
    if let Some(a) = anchor {
        hasher.update(a.as_bytes());
    }
    hex_lower(&hasher.finalize())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex_lower(&hasher.finalize())
}

/// Returns the current UTC date formatted as `YYYY-MM-DD`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Baseline {
    pub schema: u32,
    pub fingerprints: BTreeSet<String>,
}

impl Default for Baseline {
    fn default() -> Self {
        Self {
            schema: DIAG_SCHEMA_VERSION,
            fingerprints: BTreeSet::new(),
        }
    }
}

impl Baseline {
    pub fn load(root: &Utf8Path) -> Self {
        let path = root.join(".lode").join("baseline.json");
        let Ok(raw) = fs::read_to_string(path.as_std_path()) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self, root: &Utf8Path) -> Result<()> {
        let _lock = ProjectLock::acquire(root)?;
        let validated = ValidatedRoot::new(root)?;
        validated.create_dir_all(".lode")?;
        let raw =
            serde_json::to_string_pretty(self).map_err(|e| LodeError::Message(e.to_string()))?;
        validated.write_atomic(".lode/baseline.json", raw)?;
        Ok(())
    }

    pub fn from_report(report: &DiagReport) -> Self {
        Self {
            schema: DIAG_SCHEMA_VERSION,
            fingerprints: report
                .findings
                .iter()
                .map(|f| f.fingerprint.clone())
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeverityPolicy {
    pub convention: Severity,
    pub secret: Severity,
    pub vuln: Severity,
    pub env: Severity,
    pub hygiene: Severity,
    pub health: Severity,
}

impl Default for SeverityPolicy {
    fn default() -> Self {
        Self {
            convention: Severity::Warn,
            secret: Severity::Info,
            vuln: Severity::Warn,
            env: Severity::Warn,
            hygiene: Severity::Error,
            health: Severity::Error,
        }
    }
}

impl SeverityPolicy {
    pub fn threshold(&self, category: Category) -> Severity {
        match category {
            Category::Convention => self.convention,
            Category::Secret => self.secret,
            Category::Vuln => self.vuln,
            Category::Env => self.env,
            Category::Hygiene => self.hygiene,
            Category::Health => self.health,
        }
    }
}

pub fn today_ymd() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400) + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let doe = (days - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

/// Evaluates an inline `lode-ignore: <rule> -- <reason> [until=YYYY-MM-DD]`
/// directive on a source line. Suppressions without a non-empty `-- <reason>`
/// or with an expired `until=` date do not suppress.
pub fn is_line_suppressed(line: &str, rule: &str, today_ymd: &str) -> bool {
    let Some(pos) = line.find("lode-ignore:") else {
        return false;
    };
    let rest = line[pos + "lode-ignore:".len()..].trim();
    let Some((rule_part, reason_part)) = rest.split_once("--") else {
        return false;
    };
    let target_rule = rule_part.trim();
    if target_rule != rule && target_rule != "*" {
        return false;
    }
    let reason_trimmed = reason_part.trim();
    if reason_trimmed.is_empty() {
        return false;
    }
    if let Some(until_pos) = reason_trimmed.find("until=") {
        let date_str = reason_trimmed[until_pos + "until=".len()..]
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_end_matches(']');
        if date_str.len() == 10 && !today_ymd.is_empty() && date_str < today_ymd {
            return false;
        }
    }
    true
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn sarif_level(severity: Severity) -> &'static str {
    match severity {
        Severity::Info => "note",
        Severity::Warn => "warning",
        Severity::Error | Severity::Critical => "error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_finding_never_leaks_plaintext_in_json_or_sarif() {
        let canary = "ghp_CANARY9876543210SECRETVALUE";
        let finding = Finding::secret(
            "secrets/github-pat",
            "src/.env",
            42,
            "github_pat",
            &format!("GITHUB_TOKEN={canary}"),
        );
        let report = DiagReport::new(".", "policy", vec![finding], DiagStats::default());
        let json = report.to_json().unwrap();
        let sarif = report.to_sarif().unwrap();

        assert!(!json.contains(canary), "JSON output leaked canary secret");
        assert!(!sarif.contains(canary), "SARIF output leaked canary secret");
        assert!(sarif.contains("\"version\": \"2.1.0\""));
        assert!(sarif.contains("\"secrets/github-pat\""));
    }

    #[test]
    fn fingerprint_is_stable_across_line_numbers() {
        let key = format!("{}{}", "AKIA", "IOSFODNN7EXAMPLE");
        let f1 = Finding::secret("secrets/aws-key", ".env", 10, "aws_key", &key);
        let f2 = Finding::secret("secrets/aws-key", ".env", 99, "aws_key", &key);
        assert_eq!(f1.fingerprint, f2.fingerprint);
    }

    #[test]
    fn inline_lode_ignore_requires_reason_and_respects_expiry() {
        assert!(is_line_suppressed(
            "API_KEY=abc # lode-ignore: secrets/credential-assignment -- test fixture [until=2099-01-01]",
            "secrets/credential-assignment",
            "2026-12-13"
        ));
        assert!(!is_line_suppressed(
            "API_KEY=abc # lode-ignore: secrets/credential-assignment",
            "secrets/credential-assignment",
            "2026-12-13"
        ));
        assert!(!is_line_suppressed(
            "API_KEY=abc # lode-ignore: secrets/credential-assignment -- old [until=2020-01-01]",
            "secrets/credential-assignment",
            "2026-12-13"
        ));
    }
}
