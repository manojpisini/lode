//! Per-project incremental diagnostics cache.
//!
//! [`DiagCache`] stores file identity memos (`size`, `mtime_ns`, `blake3`) and
//! cached check verdicts keyed by `(check_id, check_version, rule_set_digest,
//! config_digest, content_hash)`. Includes a racy-timestamp guard so edits
//! within coarse filesystem mtime windows are rehashed safely.

#![deny(unsafe_code)]

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use camino::Utf8Path;
use serde::{Deserialize, Serialize};

use crate::diagnostics::Finding;
use crate::{LodeError, ProjectLock, Result, ValidatedRoot};

pub const DIAG_CACHE_SCHEMA_VERSION: u32 = 1;
const DIAG_CACHE_REL_PATH: &str = ".lode/cache/diag-v1.json";
/// Files modified within 2 seconds of when they were recorded are rehashed
/// to avoid missing edits on coarse-resolution filesystems.
const RACY_WINDOW_NS: i128 = 2_000_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedEntry {
    pub size: u64,
    pub mtime_ns: i128,
    pub blake3: String,
    pub recorded_at_ns: i128,
    pub findings: Vec<Finding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagCache {
    pub schema_version: u32,
    pub entries: BTreeMap<String, CachedEntry>,
}

impl Default for DiagCache {
    fn default() -> Self {
        Self {
            schema_version: DIAG_CACHE_SCHEMA_VERSION,
            entries: BTreeMap::new(),
        }
    }
}

impl DiagCache {
    /// Loads the per-project diagnostic cache, returning an empty cache on
    /// missing file, parse error, or schema-version mismatch.
    pub fn load(root: &Utf8Path) -> Self {
        let path = root.join(".lode").join("cache").join("diag-v1.json");
        let Ok(raw) = fs::read_to_string(path.as_std_path()) else {
            return Self::default();
        };
        let Ok(parsed) = serde_json::from_str::<Self>(&raw) else {
            return Self::default();
        };
        if parsed.schema_version != DIAG_CACHE_SCHEMA_VERSION {
            return Self::default();
        }
        parsed
    }

    /// Saves the per-project diagnostic cache under the advisory project lock.
    pub fn save(&self, root: &Utf8Path) -> Result<()> {
        let _lock = ProjectLock::acquire(root)?;
        let validated = ValidatedRoot::new(root)?;
        validated.create_dir_all(".lode/cache")?;
        let raw = serde_json::to_string(self).map_err(|e| LodeError::Message(e.to_string()))?;
        validated.write_atomic(DIAG_CACHE_REL_PATH, raw)?;
        Ok(())
    }

    pub fn make_key(
        rel_path: &str,
        check_id: &str,
        check_version: u32,
        policy_hash: &str,
    ) -> String {
        format!("{check_id}:v{check_version}:{policy_hash}:{rel_path}")
    }

    /// Looks up cached findings for `(key, size, mtime_ns)`.
    /// Returns `(Some(findings), None)` on stat hit, `(Some(findings), Some(hash))`
    /// on content-hash hit after rehashing, or `(None, Some(hash))` on miss.
    pub fn lookup_or_hash(
        &self,
        key: &str,
        path: &Path,
        size: u64,
        mtime_ns: i128,
    ) -> std::io::Result<(Option<&[Finding]>, Option<String>)> {
        if let Some(entry) = self.entries.get(key) {
            let is_racy = (entry.recorded_at_ns - mtime_ns).abs() < RACY_WINDOW_NS;
            if entry.size == size && entry.mtime_ns == mtime_ns && !is_racy {
                return Ok((Some(entry.findings.as_slice()), None));
            }
            let hash = blake3_file(path)?;
            if entry.blake3 == hash {
                return Ok((Some(entry.findings.as_slice()), Some(hash)));
            }
            return Ok((None, Some(hash)));
        }
        let hash = blake3_file(path)?;
        Ok((None, Some(hash)))
    }

    pub fn insert(
        &mut self,
        key: String,
        size: u64,
        mtime_ns: i128,
        blake3: String,
        findings: Vec<Finding>,
    ) {
        self.entries.insert(
            key,
            CachedEntry {
                size,
                mtime_ns,
                blake3,
                recorded_at_ns: now_ns(),
                findings,
            },
        );
    }
}

pub fn file_stat(path: &Path) -> std::io::Result<(u64, i128)> {
    let meta = fs::metadata(path)?;
    let size = meta.len();
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i128)
        .unwrap_or(0);
    Ok((size, mtime_ns))
}

pub fn now_ns() -> i128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as i128)
        .unwrap_or(0)
}

/// Streams a file in 64 KB chunks to compute its BLAKE3 hex digest.
pub fn blake3_file(path: &Path) -> std::io::Result<String> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// Sniffs the first 512 bytes for NUL bytes to skip binary files quickly.
pub fn is_likely_binary(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return true;
    };
    let mut buf = [0u8; 512];
    let Ok(n) = file.read(&mut buf) else {
        return true;
    };
    buf[..n].contains(&0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use camino::Utf8PathBuf;

    #[test]
    fn cache_roundtrip_and_schema_drop() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        let file = root.join("demo.txt");
        fs::write(&file, "hello").unwrap();

        let (size, mtime_ns) = file_stat(file.as_std_path()).unwrap();
        let hash = blake3_file(file.as_std_path()).unwrap();
        let key = DiagCache::make_key("demo.txt", "secrets", 1, "p1");

        let mut cache = DiagCache::default();
        cache.insert(key.clone(), size, mtime_ns, hash.clone(), Vec::new());
        cache.save(&root).unwrap();

        let loaded = DiagCache::load(&root);
        assert!(loaded.entries.contains_key(&key));

        // Simulate schema bump on disk -> drops old cache cleanly
        let cache_file = root.join(".lode/cache/diag-v1.json");
        let raw = fs::read_to_string(&cache_file)
            .unwrap()
            .replace("\"schema_version\":1", "\"schema_version\":999");
        fs::write(&cache_file, raw).unwrap();
        let dropped = DiagCache::load(&root);
        assert!(dropped.entries.is_empty());
    }

    #[test]
    fn binary_sniff_detects_nul_bytes() {
        let temp = tempfile::tempdir().unwrap();
        let bin = temp.path().join("bin.dat");
        let txt = temp.path().join("txt.rs");
        fs::write(&bin, b"\x7fELF\x00\x01\x02").unwrap();
        fs::write(&txt, b"fn main() {}\n").unwrap();

        assert!(is_likely_binary(&bin));
        assert!(!is_likely_binary(&txt));
    }
}
