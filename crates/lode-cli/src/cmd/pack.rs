#![deny(unsafe_code)]

use std::collections::BTreeMap;
use std::fs;

use camino::Utf8PathBuf;
use lode_core::{
    apply_pack, capability_diff, lint_pack, organization, render_pack_dry_run, test_pack,
    LodeError, PackManifest,
};

use crate::{OutputFormat, PackCommand};

pub(crate) fn pack_command(command: PackCommand) -> lode_core::Result<()> {
    match command {
        PackCommand::List { output } => pack_list(output),
        PackCommand::Use { id, dry_run } => pack_use(&id, dry_run),
        PackCommand::Layer { id, dry_run } => pack_layer(&id, dry_run),
        PackCommand::Export { out } => pack_export(out),
        PackCommand::Lint { path, output } => {
            let dir = path.unwrap_or(crate::current_dir()?);
            let report = lint_pack(&dir)?;
            let summary = if report.is_ok() {
                format!(
                    "pack `{}` lint ok ({} warning(s))",
                    report.pack_id,
                    report.warnings.len()
                )
            } else {
                format!(
                    "pack `{}` lint failed: {}",
                    report.pack_id,
                    report.errors.join("; ")
                )
            };
            crate::print_output("pack lint", &report, output, || summary.clone());
            if !report.is_ok() {
                return Err(LodeError::Message(report.errors.join("; ")));
            }
            Ok(())
        }
        PackCommand::Test { path, output } => {
            let dir = path.unwrap_or(crate::current_dir()?);
            let report = test_pack(&dir)?;
            let summary = format!(
                "pack `{}`: {} passed, {} failed",
                report.pack_id, report.passed, report.failed
            );
            crate::print_output("pack test", &report, output, || summary.clone());
            if report.failed > 0 {
                return Err(LodeError::Message(report.mismatches.join("; ")));
            }
            Ok(())
        }
        PackCommand::DryRun {
            pack_dir,
            target,
            answers,
            output,
        } => {
            let target_dir = target.unwrap_or(crate::current_dir()?);
            let answer_map: BTreeMap<String, String> = if let Some(ans_path) = answers {
                let raw =
                    fs::read_to_string(ans_path.as_std_path()).map_err(|source| LodeError::Io {
                        path: ans_path.as_std_path().to_path_buf(),
                        source,
                    })?;
                toml::from_str(&raw).map_err(|e| LodeError::Message(e.to_string()))?
            } else {
                BTreeMap::new()
            };
            let report = render_pack_dry_run(&pack_dir, &target_dir, &answer_map)?;
            let mut text = format!(
                "Pack `{}` dry-run ({} file(s), {} secret warning(s)):\n",
                report.pack_id,
                report.files.len(),
                report.secret_warnings
            );
            for f in &report.files {
                text.push_str(&format!("  [{}] {}\n", f.status, f.path));
                if !f.diff.is_empty() {
                    text.push_str(&f.diff);
                }
            }
            crate::print_output("pack dry-run", &report, output, || text.clone());
            Ok(())
        }
        PackCommand::DiffCaps {
            old_pack,
            new_pack,
            output,
        } => {
            let old_m = PackManifest::load(&old_pack)?;
            let new_m = PackManifest::load(&new_pack)?;
            let delta = capability_diff(&old_m.capabilities, &new_m.capabilities);
            let summary = if delta.is_escalation() {
                format!(
                    "ESCALATION: +write={:?}, +exec={:?}, +network={}",
                    delta.added_fs_write, delta.added_exec, delta.network_escalated
                )
            } else {
                "no capability escalation".to_string()
            };
            crate::print_output("pack diff-caps", &delta, output, || summary.clone());
            Ok(())
        }
        PackCommand::Apply {
            pack_dir,
            target,
            answers,
            dry_run,
            approve,
            output,
        } => {
            let target_dir = target.unwrap_or(crate::current_dir()?);
            let answer_map: BTreeMap<String, String> = if let Some(ans_path) = answers {
                let raw =
                    fs::read_to_string(ans_path.as_std_path()).map_err(|source| LodeError::Io {
                        path: ans_path.as_std_path().to_path_buf(),
                        source,
                    })?;
                toml::from_str(&raw).map_err(|e| LodeError::Message(e.to_string()))?
            } else {
                BTreeMap::new()
            };
            let report = apply_pack(&pack_dir, &target_dir, &answer_map, dry_run, approve)?;
            let summary = format!(
                "pack `{}` v{}: {} file(s) {}{}",
                report.pack_id,
                report.version,
                report.files_written.len(),
                if report.dry_run { "planned" } else { "applied" },
                report
                    .txn_id
                    .as_deref()
                    .map(|id| format!(" (txn: {id})"))
                    .unwrap_or_default()
            );
            crate::print_output("pack apply", &report, output, || summary.clone());
            Ok(())
        }
    }
}

fn pack_list(output: OutputFormat) -> lode_core::Result<()> {
    let packs = organization::builtin_packs();
    let table = packs
        .iter()
        .map(|p| format!("  {:26} v{:8} {}", p.id, p.version, p.description))
        .collect::<Vec<_>>()
        .join("\n");
    crate::print_output("pack list", packs, output, || table.clone());
    Ok(())
}

fn pack_use(id: &str, _dry_run: bool) -> lode_core::Result<()> {
    let packs = organization::builtin_packs();
    let pack = packs
        .iter()
        .find(|p| p.id == id)
        .ok_or_else(|| LodeError::Message(format!("pack not found: {id}")))?;
    println!("  activated pack: {} v{}", pack.name, pack.version);
    if !pack.policies.is_empty() {
        println!("  policies: {}", pack.policies.join(", "));
    }
    if !pack.recipes.is_empty() {
        println!("  recipes: {}", pack.recipes.join(", "));
    }
    if !pack.profiles.is_empty() {
        println!("  profiles: {}", pack.profiles.join(", "));
    }
    Ok(())
}

fn pack_layer(id: &str, _dry_run: bool) -> lode_core::Result<()> {
    let packs = organization::builtin_packs();
    let pack = packs
        .iter()
        .find(|p| p.id == id)
        .ok_or_else(|| LodeError::Message(format!("pack not found: {id}")))?;
    println!("  layered pack: {} v{}", pack.name, pack.version);
    Ok(())
}

fn pack_export(_out: Option<Utf8PathBuf>) -> lode_core::Result<()> {
    println!("  export not yet implemented");
    Ok(())
}
