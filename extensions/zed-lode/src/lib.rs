use zed_extension_api::{self as zed, LanguageServerId, SlashCommand, SlashCommandOutput, Worktree};

struct LodeExtension;

impl zed::Extension for LodeExtension {
    fn new() -> Self {
        LodeExtension
    }

    fn language_server_command(
        &mut self,
        _language_server_id: &LanguageServerId,
        worktree: &Worktree,
    ) -> Result<zed::Command, String> {
        let bin = worktree
            .which("lode")
            .unwrap_or_else(|| "lode".to_string());
        Ok(zed::Command {
            command: bin,
            args: vec!["lsp".to_string(), "--stdio".to_string()],
            env: worktree.shell_env(),
        })
    }

    fn complete_slash_command_argument(
        &self,
        command: SlashCommand,
        _args: Vec<String>,
    ) -> Result<Vec<zed::SlashCommandArgumentCompletion>, String> {
        let completions = match command.name.as_str() {
            "journal" => vec!["list", "gc", "recover"],
            "pack" => vec!["list", "lint", "test", "dry-run", "apply"],
            _ => Vec::new(),
        };
        Ok(completions
            .into_iter()
            .map(|label| zed::SlashCommandArgumentCompletion {
                label: label.to_string(),
                new_text: label.to_string(),
                run_command: true,
            })
            .collect())
    }

    fn run_slash_command(
        &self,
        command: SlashCommand,
        args: Vec<String>,
        worktree: Option<&Worktree>,
    ) -> Result<SlashCommandOutput, String> {
        let root = worktree.map(|wt| wt.root_path()).unwrap_or_default();
        let bin = worktree
            .and_then(|wt| wt.which("lode"))
            .unwrap_or_else(|| "lode".to_string());

        let mut cmd = zed::process::Command::new(bin);

        match command.name.as_str() {
            "check" => {
                cmd = cmd.arg("check");
                if let Some(path) = args.first().filter(|p| !p.is_empty()) {
                    cmd = cmd.arg(path);
                } else if !root.is_empty() {
                    cmd = cmd.arg(&root);
                }
            }
            "fix" => {
                cmd = cmd.arg("check").arg("--fix");
                if !root.is_empty() {
                    cmd = cmd.arg(&root);
                }
            }
            "scan" => {
                cmd = cmd.arg("scan").arg("secrets");
                if !root.is_empty() {
                    cmd = cmd.arg(&root);
                }
                for arg in &args {
                    cmd = cmd.arg(arg.as_str());
                }
            }
            "audit" => {
                cmd = cmd.arg("audit");
                if !root.is_empty() {
                    cmd = cmd.arg(&root);
                }
            }
            "undo" => {
                cmd = cmd.arg("undo");
                if let Some(txn) = args.first().filter(|a| !a.is_empty()) {
                    cmd = cmd.arg(txn);
                }
                if !root.is_empty() {
                    cmd = cmd.arg("--path").arg(&root);
                }
            }
            "journal" => {
                let sub = args.first().map(String::as_str).unwrap_or("list");
                cmd = cmd.arg("journal").arg(sub);
                if !root.is_empty() {
                    cmd = cmd.arg("--path").arg(&root);
                }
            }
            "pack" => {
                let sub = args.first().map(String::as_str).unwrap_or("list");
                cmd = cmd.arg("pack").arg(sub);
                for arg in args.iter().skip(1) {
                    cmd = cmd.arg(arg.as_str());
                }
            }
            "config-origin" => {
                cmd = cmd.arg("config").arg("show").arg("--origin");
            }
            "status" => {
                cmd = cmd.arg("health").arg("--json");
                if !root.is_empty() {
                    cmd = cmd.arg(&root);
                }
            }
            "init" => {
                cmd = cmd.arg("init");
                if let Some(name) = args.first() {
                    cmd = cmd.arg(name);
                    if !root.is_empty() {
                        cmd = cmd.arg("--path").arg(&root);
                    }
                }
            }
            other => {
                cmd = cmd.arg(other);
                for arg in &args {
                    cmd = cmd.arg(arg.as_str());
                }
            }
        }

        let output = cmd.output()?;
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        let text = if stderr.is_empty() {
            stdout
        } else if stdout.is_empty() {
            stderr
        } else {
            format!("{stdout}\n{stderr}")
        };

        Ok(SlashCommandOutput {
            text,
            sections: Vec::new(),
        })
    }
}

zed::register_extension!(LodeExtension);
