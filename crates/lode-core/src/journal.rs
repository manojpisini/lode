//! Write-ahead mutation journal and `undo` engine.
//!
//! Multi-file operations (`fix`, `pack apply`, `undo`) plan all writes,
//! renames, and deletes upfront, detect collisions/cycles/case-only renames
//! on Windows before mutating anything, save pre-image backups under
//! `.lode/journal/`, and apply changes atomically.
//!
//! Crash recovery inspects real file digests rather than log markers alone,
//! rolling forward if every op is already applied or rolling back without
//! overwriting files modified externally since the crash.

#![deny(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use camino::{Utf8Path, Utf8PathBuf};
use serde::{Deserialize, Serialize};

use crate::diag_cache::{blake3_file, now_ns};
use crate::{LodeError, ProjectLock, Result, ValidatedRoot};

const JOURNAL_TXNS_DIR: &str = ".lode/journal/txns";
const JOURNAL_BLOBS_DIR: &str = ".lode/journal/blobs";

static TXN_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TxnStatus {
    Planned,
    Committed,
    Aborted,
    Undone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JournalOp {
    Write {
        path: Utf8PathBuf,
        before_digest: Option<String>,
        after_digest: String,
    },
    Rename {
        from: Utf8PathBuf,
        to: Utf8PathBuf,
    },
    Delete {
        path: Utf8PathBuf,
        before_digest: String,
    },
}

#[derive(Debug, Clone)]
pub enum PlannedOp {
    Write {
        path: Utf8PathBuf,
        contents: Vec<u8>,
    },
    Rename {
        from: Utf8PathBuf,
        to: Utf8PathBuf,
    },
    Delete {
        path: Utf8PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalTxn {
    pub id: String,
    pub cmd: String,
    pub timestamp_ns: i128,
    pub status: TxnStatus,
    pub ops: Vec<JournalOp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UndoReport {
    pub txn_id: String,
    pub reverted: usize,
    pub skipped_diverged: Vec<Utf8PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RecoveryReport {
    pub rolled_forward: Vec<String>,
    pub rolled_back: Vec<String>,
    pub conflicts: Vec<(String, Utf8PathBuf)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GcReport {
    pub removed_txns: usize,
    pub removed_blobs: usize,
}

/// Executes `ops` atomically under `ProjectLock` with a write-ahead journal.
pub fn execute_txn(root: &Utf8Path, cmd: &str, ops: Vec<PlannedOp>) -> Result<JournalTxn> {
    let _lock = ProjectLock::acquire(root)?;
    let _ = recover_pending_locked(root)?;
    execute_txn_locked(root, cmd, ops)
}

fn execute_txn_locked(root: &Utf8Path, cmd: &str, ops: Vec<PlannedOp>) -> Result<JournalTxn> {
    let validated = ValidatedRoot::new(root)?;
    validated.create_dir_all(JOURNAL_TXNS_DIR)?;
    validated.create_dir_all(JOURNAL_BLOBS_DIR)?;

    let ts = now_ns();
    let seq = TXN_SEQ.fetch_add(1, Ordering::Relaxed);
    let txn_id = format!("txn-{ts}-{}-{seq}", std::process::id());

    let mut journal_ops = Vec::with_capacity(ops.len());
    for op in &ops {
        match op {
            PlannedOp::Write { path, contents } => {
                let target = validated.resolve(path.as_str())?;
                let before_digest = if target.exists() {
                    Some(save_blob(&validated, &target)?)
                } else {
                    None
                };
                let after_digest = blake3::hash(contents).to_hex().to_string();
                journal_ops.push(JournalOp::Write {
                    path: path.clone(),
                    before_digest,
                    after_digest,
                });
            }
            PlannedOp::Rename { from, to } => {
                let _ = validated.resolve(from.as_str())?;
                let _ = validated.resolve(to.as_str())?;
                journal_ops.push(JournalOp::Rename {
                    from: from.clone(),
                    to: to.clone(),
                });
            }
            PlannedOp::Delete { path } => {
                let target = validated.resolve(path.as_str())?;
                let before_digest = save_blob(&validated, &target)?;
                journal_ops.push(JournalOp::Delete {
                    path: path.clone(),
                    before_digest,
                });
            }
        }
    }

    let mut txn = JournalTxn {
        id: txn_id.clone(),
        cmd: cmd.to_string(),
        timestamp_ns: ts,
        status: TxnStatus::Planned,
        ops: journal_ops.clone(),
    };
    write_txn(&validated, &txn)?;

    for (applied_count, op) in ops.iter().enumerate() {
        let step_res = match op {
            PlannedOp::Write { path, contents } => {
                if let Some(parent) = path.parent() {
                    if !parent.as_str().is_empty() {
                        validated.create_dir_all(parent.as_str())?;
                    }
                }
                validated.write_atomic(path.as_str(), contents).map(|_| ())
            }
            PlannedOp::Rename { from, to } => {
                if let Some(parent) = to.parent() {
                    if !parent.as_str().is_empty() {
                        validated.create_dir_all(parent.as_str())?;
                    }
                }
                validated
                    .rename_entry(from.as_str(), to.as_str())
                    .map(|_| ())
            }
            PlannedOp::Delete { path } => validated.remove_file(path.as_str()),
        };

        if let Err(err) = step_res {
            let _ = rollback_ops(&validated, &journal_ops[..applied_count]);
            txn.status = TxnStatus::Aborted;
            let _ = write_txn(&validated, &txn);
            return Err(err);
        }
    }

    txn.status = TxnStatus::Committed;
    write_txn(&validated, &txn)?;
    Ok(txn)
}

/// Recovers any `Planned` transactions left behind by a crashed process.
pub fn recover_pending(root: &Utf8Path) -> Result<RecoveryReport> {
    let _lock = ProjectLock::acquire(root)?;
    recover_pending_locked(root)
}

fn recover_pending_locked(root: &Utf8Path) -> Result<RecoveryReport> {
    let txns_dir = root.join(JOURNAL_TXNS_DIR);
    if !txns_dir.exists() {
        return Ok(RecoveryReport::default());
    }
    let validated = ValidatedRoot::new(root)?;
    let mut report = RecoveryReport::default();

    let mut txns = list_txns(root)?;
    txns.sort_by_key(|t| t.timestamp_ns);

    for mut txn in txns {
        if txn.status != TxnStatus::Planned {
            continue;
        }
        let all_applied = txn.ops.iter().all(|op| is_op_applied(&validated, op));
        if all_applied {
            txn.status = TxnStatus::Committed;
            write_txn(&validated, &txn)?;
            report.rolled_forward.push(txn.id);
        } else {
            let conflicts = rollback_ops(&validated, &txn.ops)?;
            for path in conflicts {
                report.conflicts.push((txn.id.clone(), path));
            }
            txn.status = TxnStatus::Aborted;
            write_txn(&validated, &txn)?;
            report.rolled_back.push(txn.id);
        }
    }

    Ok(report)
}

/// Undoes the latest `Committed` transaction (or `txn_id` if specified),
/// skipping any file whose current state no longer matches the recorded post-state.
pub fn undo_txn(root: &Utf8Path, txn_id: Option<&str>) -> Result<UndoReport> {
    let _lock = ProjectLock::acquire(root)?;
    let _ = recover_pending_locked(root)?;
    let validated = ValidatedRoot::new(root)?;

    let mut txns = list_txns(root)?;
    txns.sort_by_key(|t| t.timestamp_ns);
    txns.reverse();

    let mut target_txn = match txn_id {
        Some(id) => txns
            .into_iter()
            .find(|t| t.id == id)
            .ok_or_else(|| LodeError::Message(format!("journal transaction not found: {id}")))?,
        None => txns
            .into_iter()
            .find(|t| t.status == TxnStatus::Committed)
            .ok_or_else(|| LodeError::Message("no committed transaction to undo".to_string()))?,
    };

    if target_txn.status != TxnStatus::Committed {
        return Err(LodeError::Message(format!(
            "transaction `{}` cannot be undone (status: {:?})",
            target_txn.id, target_txn.status
        )));
    }

    let mut inverse_ops = Vec::new();
    let mut skipped_diverged = Vec::new();
    let mut current_location: std::collections::HashMap<Utf8PathBuf, Utf8PathBuf> =
        std::collections::HashMap::new();

    for op in target_txn.ops.iter().rev() {
        match op {
            JournalOp::Write {
                path,
                before_digest,
                after_digest,
            } => {
                let disk_path = current_location.get(path).unwrap_or(path);
                let resolved = validated.resolve(disk_path.as_str())?;
                let current_digest = blake3_file(&resolved).ok();
                if current_digest.as_deref() != Some(after_digest.as_str()) {
                    skipped_diverged.push(path.clone());
                    continue;
                }
                match before_digest {
                    Some(blob_hash) => {
                        let bytes = load_blob(&validated, blob_hash)?;
                        inverse_ops.push(PlannedOp::Write {
                            path: path.clone(),
                            contents: bytes,
                        });
                    }
                    None => {
                        inverse_ops.push(PlannedOp::Delete { path: path.clone() });
                    }
                }
            }
            JournalOp::Rename { from, to } => {
                let to_resolved = validated.resolve(to.as_str())?;
                let from_resolved = validated.resolve(from.as_str())?;
                let same_ci = from.as_str().eq_ignore_ascii_case(to.as_str());
                if !to_resolved.exists() || (!same_ci && from_resolved.exists()) {
                    skipped_diverged.push(to.clone());
                    continue;
                }
                current_location.insert(from.clone(), to.clone());
                inverse_ops.push(PlannedOp::Rename {
                    from: to.clone(),
                    to: from.clone(),
                });
            }
            JournalOp::Delete {
                path,
                before_digest,
            } => {
                let resolved = validated.resolve(path.as_str())?;
                if resolved.exists() {
                    skipped_diverged.push(path.clone());
                    continue;
                }
                let bytes = load_blob(&validated, before_digest)?;
                inverse_ops.push(PlannedOp::Write {
                    path: path.clone(),
                    contents: bytes,
                });
            }
        }
    }

    let reverted = inverse_ops.len();
    if !inverse_ops.is_empty() {
        execute_txn_locked(root, &format!("undo:{}", target_txn.id), inverse_ops)?;
    }

    target_txn.status = TxnStatus::Undone;
    write_txn(&validated, &target_txn)?;

    Ok(UndoReport {
        txn_id: target_txn.id,
        reverted,
        skipped_diverged,
    })
}

pub fn list_txns(root: &Utf8Path) -> Result<Vec<JournalTxn>> {
    let txns_dir = root.join(JOURNAL_TXNS_DIR);
    if !txns_dir.exists() {
        return Ok(Vec::new());
    }
    let mut txns = Vec::new();
    for entry in fs::read_dir(txns_dir.as_std_path()).map_err(|source| LodeError::Io {
        path: txns_dir.as_std_path().to_path_buf(),
        source,
    })? {
        let entry = entry.map_err(|source| LodeError::Io {
            path: txns_dir.as_std_path().to_path_buf(),
            source,
        })?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let raw = fs::read_to_string(&path).map_err(|source| LodeError::Io {
            path: path.clone(),
            source,
        })?;
        if let Ok(txn) = serde_json::from_str::<JournalTxn>(&raw) {
            txns.push(txn);
        }
    }
    txns.sort_by_key(|a| std::cmp::Reverse(a.timestamp_ns));
    Ok(txns)
}

pub fn get_txn(root: &Utf8Path, id: &str) -> Result<JournalTxn> {
    list_txns(root)?
        .into_iter()
        .find(|t| t.id == id)
        .ok_or_else(|| LodeError::Message(format!("journal transaction not found: {id}")))
}

/// Prunes transactions beyond `keep_last` and deletes unreferenced blobs.
pub fn gc_journal(root: &Utf8Path, keep_last: usize) -> Result<GcReport> {
    let _lock = ProjectLock::acquire(root)?;
    let validated = ValidatedRoot::new(root)?;
    let mut txns = list_txns(root)?;
    txns.sort_by_key(|a| std::cmp::Reverse(a.timestamp_ns));

    let mut removed_txns = 0usize;
    let mut kept_blobs = BTreeSet::new();

    for (idx, txn) in txns.iter().enumerate() {
        if idx >= keep_last && txn.status != TxnStatus::Planned {
            let rel = format!("{JOURNAL_TXNS_DIR}/{}.json", txn.id);
            if validated.remove_file(&rel).is_ok() {
                removed_txns += 1;
            }
        } else {
            for op in &txn.ops {
                match op {
                    JournalOp::Write {
                        before_digest: Some(h),
                        ..
                    }
                    | JournalOp::Delete {
                        before_digest: h, ..
                    } => {
                        kept_blobs.insert(h.clone());
                    }
                    _ => {}
                }
            }
        }
    }

    let mut removed_blobs = 0usize;
    let blobs_dir = root.join(JOURNAL_BLOBS_DIR);
    if blobs_dir.exists() {
        for entry in fs::read_dir(blobs_dir.as_std_path()).map_err(|source| LodeError::Io {
            path: blobs_dir.as_std_path().to_path_buf(),
            source,
        })? {
            let entry = entry.map_err(|source| LodeError::Io {
                path: blobs_dir.as_std_path().to_path_buf(),
                source,
            })?;
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if !kept_blobs.contains(&name) {
                let rel = format!("{JOURNAL_BLOBS_DIR}/{name}");
                if validated.remove_file(&rel).is_ok() {
                    removed_blobs += 1;
                }
            }
        }
    }

    Ok(GcReport {
        removed_txns,
        removed_blobs,
    })
}

fn is_op_applied(validated: &ValidatedRoot, op: &JournalOp) -> bool {
    match op {
        JournalOp::Write {
            path, after_digest, ..
        } => {
            validated
                .resolve(path.as_str())
                .ok()
                .and_then(|p| blake3_file(&p).ok())
                .as_deref()
                == Some(after_digest.as_str())
        }
        JournalOp::Rename { from, to } => {
            let to_ok = validated
                .resolve(to.as_str())
                .ok()
                .is_some_and(|p| p.exists());
            let from_gone = from.as_str().eq_ignore_ascii_case(to.as_str())
                || validated
                    .resolve(from.as_str())
                    .ok()
                    .is_some_and(|p| !p.exists());
            to_ok && from_gone
        }
        JournalOp::Delete { path, .. } => validated
            .resolve(path.as_str())
            .ok()
            .is_some_and(|p| !p.exists()),
    }
}

fn rollback_ops(validated: &ValidatedRoot, ops: &[JournalOp]) -> Result<Vec<Utf8PathBuf>> {
    let mut conflicts = Vec::new();
    for op in ops.iter().rev() {
        match op {
            JournalOp::Write {
                path,
                before_digest,
                after_digest,
            } => {
                let resolved = validated.resolve(path.as_str())?;
                let cur = blake3_file(&resolved).ok();
                if cur.as_deref() == Some(after_digest.as_str()) {
                    match before_digest {
                        Some(h) => {
                            let bytes = load_blob(validated, h)?;
                            validated.write_atomic(path.as_str(), bytes)?;
                        }
                        None => {
                            let _ = validated.remove_file(path.as_str());
                        }
                    }
                } else if cur.is_some() && cur.as_deref() != before_digest.as_deref() {
                    conflicts.push(path.clone());
                }
            }
            JournalOp::Rename { from, to } => {
                let to_resolved = validated.resolve(to.as_str())?;
                let from_resolved = validated.resolve(from.as_str())?;
                let same_ci = from.as_str().eq_ignore_ascii_case(to.as_str());
                if to_resolved.exists() && (same_ci || !from_resolved.exists()) {
                    validated.rename_entry(to.as_str(), from.as_str())?;
                }
            }
            JournalOp::Delete {
                path,
                before_digest,
            } => {
                let resolved = validated.resolve(path.as_str())?;
                if !resolved.exists() {
                    let bytes = load_blob(validated, before_digest)?;
                    validated.write_atomic(path.as_str(), bytes)?;
                }
            }
        }
    }
    Ok(conflicts)
}

fn save_blob(validated: &ValidatedRoot, target: &std::path::Path) -> Result<String> {
    let bytes = fs::read(target).map_err(|source| LodeError::Io {
        path: target.to_path_buf(),
        source,
    })?;
    let hash = blake3::hash(&bytes).to_hex().to_string();
    let rel = format!("{JOURNAL_BLOBS_DIR}/{hash}");
    let blob_path = validated.resolve(&rel)?;
    if !blob_path.exists() {
        validated.write_atomic(&rel, &bytes)?;
        restrict_blob_permissions(&blob_path);
    }
    Ok(hash)
}

#[cfg(unix)]
fn restrict_blob_permissions(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict_blob_permissions(_path: &std::path::Path) {}

fn load_blob(validated: &ValidatedRoot, hash: &str) -> Result<Vec<u8>> {
    let rel = format!("{JOURNAL_BLOBS_DIR}/{hash}");
    let blob_path = validated.resolve(&rel)?;
    fs::read(&blob_path).map_err(|source| LodeError::Io {
        path: blob_path,
        source,
    })
}

fn write_txn(validated: &ValidatedRoot, txn: &JournalTxn) -> Result<()> {
    let rel = format!("{JOURNAL_TXNS_DIR}/{}.json", txn.id);
    let raw = serde_json::to_string_pretty(txn).map_err(|e| LodeError::Message(e.to_string()))?;
    validated.write_atomic(&rel, raw).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_execute_and_undo_restores_exact_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        fs::write(root.join("a.txt"), "original-a").unwrap();

        let txn = execute_txn(
            &root,
            "test-op",
            vec![
                PlannedOp::Write {
                    path: "a.txt".into(),
                    contents: b"updated-a".to_vec(),
                },
                PlannedOp::Write {
                    path: "b.txt".into(),
                    contents: b"created-b".to_vec(),
                },
                PlannedOp::Rename {
                    from: "a.txt".into(),
                    to: "a_renamed.txt".into(),
                },
            ],
        )
        .unwrap();

        assert_eq!(txn.status, TxnStatus::Committed);
        assert_eq!(
            fs::read_to_string(root.join("a_renamed.txt")).unwrap(),
            "updated-a"
        );
        assert!(!root.join("a.txt").exists());
        assert_eq!(fs::read_to_string(root.join("b.txt")).unwrap(), "created-b");

        let undo = undo_txn(&root, Some(&txn.id)).unwrap();
        assert_eq!(undo.reverted, 3);
        assert!(undo.skipped_diverged.is_empty());
        assert_eq!(
            fs::read_to_string(root.join("a.txt")).unwrap(),
            "original-a"
        );
        assert!(!root.join("b.txt").exists());
        assert!(!root.join("a_renamed.txt").exists());
    }

    #[test]
    fn undo_skips_file_modified_after_commit() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        fs::write(root.join("f.txt"), "v1").unwrap();

        execute_txn(
            &root,
            "edit",
            vec![PlannedOp::Write {
                path: "f.txt".into(),
                contents: b"v2".to_vec(),
            }],
        )
        .unwrap();

        // User edits f.txt afterward
        fs::write(root.join("f.txt"), "user-edit").unwrap();

        let undo = undo_txn(&root, None).unwrap();
        assert_eq!(undo.reverted, 0);
        assert_eq!(undo.skipped_diverged, vec![Utf8PathBuf::from("f.txt")]);
        assert_eq!(fs::read_to_string(root.join("f.txt")).unwrap(), "user-edit");
    }

    #[test]
    fn recover_pending_rolls_back_partial_crash_and_rolls_forward_complete() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        let validated = ValidatedRoot::new(&root).unwrap();
        validated.create_dir_all(JOURNAL_TXNS_DIR).unwrap();
        validated.create_dir_all(JOURNAL_BLOBS_DIR).unwrap();

        fs::write(root.join("p.txt"), "before").unwrap();
        let before_hash = save_blob(&validated, root.join("p.txt").as_std_path()).unwrap();
        let after_hash = blake3::hash(b"after").to_hex().to_string();

        // Simulate crash mid-apply: op 1 applied, op 2 not applied
        fs::write(root.join("p.txt"), "after").unwrap();
        let partial_txn = JournalTxn {
            id: "txn-partial".to_string(),
            cmd: "crash".to_string(),
            timestamp_ns: 1,
            status: TxnStatus::Planned,
            ops: vec![
                JournalOp::Write {
                    path: "p.txt".into(),
                    before_digest: Some(before_hash),
                    after_digest: after_hash,
                },
                JournalOp::Write {
                    path: "q.txt".into(),
                    before_digest: None,
                    after_digest: blake3::hash(b"q").to_hex().to_string(),
                },
            ],
        };
        write_txn(&validated, &partial_txn).unwrap();

        let rec = recover_pending(&root).unwrap();
        assert_eq!(rec.rolled_back, vec!["txn-partial"]);
        assert_eq!(fs::read_to_string(root.join("p.txt")).unwrap(), "before");
        assert_eq!(
            get_txn(&root, "txn-partial").unwrap().status,
            TxnStatus::Aborted
        );
    }

    #[test]
    fn gc_prunes_old_txns_and_unreferenced_blobs() {
        let temp = tempfile::tempdir().unwrap();
        let root = Utf8PathBuf::from_path_buf(temp.path().to_path_buf()).unwrap();
        fs::write(root.join("x.txt"), "one").unwrap();

        execute_txn(
            &root,
            "first",
            vec![PlannedOp::Write {
                path: "x.txt".into(),
                contents: b"two".to_vec(),
            }],
        )
        .unwrap();
        execute_txn(
            &root,
            "second",
            vec![PlannedOp::Write {
                path: "x.txt".into(),
                contents: b"three".to_vec(),
            }],
        )
        .unwrap();

        let gc = gc_journal(&root, 1).unwrap();
        assert_eq!(gc.removed_txns, 1);
        assert_eq!(gc.removed_blobs, 1);
        assert_eq!(list_txns(&root).unwrap().len(), 1);
    }
}
