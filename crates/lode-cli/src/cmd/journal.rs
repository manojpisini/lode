#![deny(unsafe_code)]

use camino::Utf8PathBuf;
use lode_core::{gc_journal, get_txn, list_txns, recover_pending, undo_txn};

use crate::cmd::output as out;
use crate::{JournalCommand, OutputFormat};

pub(crate) fn undo(
    txn_id: Option<String>,
    path: Option<Utf8PathBuf>,
    format: OutputFormat,
) -> lode_core::Result<()> {
    let root = path.unwrap_or(crate::current_dir()?);
    let report = undo_txn(&root, txn_id.as_deref())?;
    if format.should_use_json() {
        println!(
            "{}",
            serde_json::to_string_pretty(&report)
                .map_err(|e| lode_core::LodeError::Message(e.to_string()))?
        );
    } else {
        println!("{}", out::section("Undo Transaction"));
        println!(
            "  {} {} (reverted {} op(s))",
            out::ok("undone"),
            out::cyan(&report.txn_id),
            report.reverted
        );
        for skipped in &report.skipped_diverged {
            println!(
                "  {} skipped modified file: {}",
                out::warn("diverged"),
                skipped
            );
        }
    }
    Ok(())
}

pub(crate) fn journal(command: JournalCommand) -> lode_core::Result<()> {
    match command {
        JournalCommand::List { path, format } => {
            let root = path.unwrap_or(crate::current_dir()?);
            let txns = list_txns(&root)?;
            if format.should_use_json() {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&txns)
                        .map_err(|e| lode_core::LodeError::Message(e.to_string()))?
                );
            } else {
                println!("{}", out::section("Journal Transactions"));
                if txns.is_empty() {
                    println!("  {} no journal transactions", out::dim("empty"));
                } else {
                    for txn in &txns {
                        println!(
                            "  {} {:?} ({} ops) {}",
                            out::cyan(&txn.id),
                            txn.status,
                            txn.ops.len(),
                            out::dim(&txn.cmd)
                        );
                    }
                }
            }
        }
        JournalCommand::Show { id, path, format } => {
            let root = path.unwrap_or(crate::current_dir()?);
            let txn = get_txn(&root, &id)?;
            if format.should_use_json() {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&txn)
                        .map_err(|e| lode_core::LodeError::Message(e.to_string()))?
                );
            } else {
                println!("{}", out::section(&format!("Journal {}", txn.id)));
                println!("  cmd: {}", txn.cmd);
                println!("  status: {:?}", txn.status);
                println!("  ops: {}", txn.ops.len());
            }
        }
        JournalCommand::Gc { keep, path, format } => {
            let root = path.unwrap_or(crate::current_dir()?);
            let report = gc_journal(&root, keep)?;
            if format.should_use_json() {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report)
                        .map_err(|e| lode_core::LodeError::Message(e.to_string()))?
                );
            } else {
                println!("{}", out::section("Journal GC"));
                println!(
                    "  {} removed {} txn(s), {} blob(s)",
                    out::ok("done"),
                    report.removed_txns,
                    report.removed_blobs
                );
            }
        }
        JournalCommand::Recover { path, format } => {
            let root = path.unwrap_or(crate::current_dir()?);
            let report = recover_pending(&root)?;
            if format.should_use_json() {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report)
                        .map_err(|e| lode_core::LodeError::Message(e.to_string()))?
                );
            } else {
                println!("{}", out::section("Journal Recovery"));
                println!(
                    "  {} rolled forward: {}, rolled back: {}, conflicts: {}",
                    out::ok("ok"),
                    report.rolled_forward.len(),
                    report.rolled_back.len(),
                    report.conflicts.len()
                );
            }
        }
    }
    Ok(())
}
