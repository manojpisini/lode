//! LSP (Language Server Protocol) protocol handler for LODE (transport-free).
#![deny(unsafe_code)]

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Deserialize)]
struct JsonRpcMessage {
    #[serde(rename = "jsonrpc")]
    _jsonrpc: Option<String>,
    id: Option<Value>,
    method: Option<String>,
    params: Option<Value>,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
struct JsonRpcError {
    code: i32,
    message: String,
}

#[derive(Debug, Serialize)]
struct JsonRpcNotification {
    jsonrpc: &'static str,
    method: String,
    params: Value,
}

#[derive(Debug, Default)]
pub struct LspStep {
    pub messages: Vec<Value>,
    pub exit: bool,
}

pub struct LspState {
    documents: HashMap<String, String>,
    last_secret_scan: HashMap<String, (String, Vec<Value>)>,
    redact_diagnostics: bool,
}

impl Default for LspState {
    fn default() -> Self {
        Self {
            documents: HashMap::new(),
            last_secret_scan: HashMap::new(),
            redact_diagnostics: true,
        }
    }
}

const RUST_KEYWORDS: &[&str] = &[
    "fn", "let", "pub", "struct", "enum", "impl", "match", "if", "for", "while", "return", "use",
    "mod", "trait", "const", "static", "mut", "ref", "self", "super", "crate", "where", "as", "in",
    "type", "async", "await", "unsafe", "dyn", "move", "break", "continue", "else", "extern",
    "false", "true", "loop",
];

pub fn capabilities() -> Value {
    json!({
        "textDocumentSync": {
            "openClose": true,
            "change": 2,
            "save": { "includeText": true }
        },
        "diagnosticProvider": {
            "interFileDependencies": false,
            "workspaceDiagnostics": false
        },
        "completionProvider": { "triggerCharacters": [".", "/"] },
        "codeActionProvider": true,
        "documentSymbolProvider": true,
        "hoverProvider": true
    })
}

impl LspState {
    pub fn handle_value(&mut self, raw: &Value) -> LspStep {
        let Ok(msg) = serde_json::from_value::<JsonRpcMessage>(raw.clone()) else {
            return LspStep::default();
        };
        let Some(method) = msg.method.as_deref() else {
            return LspStep::default();
        };
        let id = msg.id.clone().unwrap_or(Value::Null);
        let mut step = LspStep::default();

        match method {
            "initialize" => {
                if let Some(redact) = msg
                    .params
                    .as_ref()
                    .and_then(|p| p.get("initializationOptions"))
                    .and_then(|o| o.get("redactDiagnostics"))
                    .and_then(|v| v.as_bool())
                {
                    self.redact_diagnostics = redact;
                }
                step.messages.push(response_value(
                    id,
                    Some(json!({
                        "serverInfo": {
                            "name": "lode-lsp",
                            "version": env!("CARGO_PKG_VERSION")
                        },
                        "capabilities": capabilities()
                    })),
                    None,
                ));
            }
            "initialized" => {}
            "shutdown" => {
                step.messages
                    .push(response_value(id, Some(Value::Null), None));
            }
            "exit" => {
                step.exit = true;
            }
            "textDocument/didOpen" | "textDocument/didChange" => {
                if let Some(params) = &msg.params {
                    if let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) {
                        let text = if method == "textDocument/didOpen" {
                            params
                                .pointer("/textDocument/text")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string()
                        } else {
                            params
                                .get("contentChanges")
                                .and_then(Value::as_array)
                                .and_then(|c| c.last())
                                .and_then(|last| last.get("text"))
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string()
                        };
                        self.documents.insert(uri.to_string(), text.clone());
                        step.messages
                            .push(self.publish_diagnostics_value(uri, &text));
                    }
                }
            }
            "textDocument/didSave" => {
                if let Some(params) = &msg.params {
                    if let Some(uri) = params.pointer("/textDocument/uri").and_then(Value::as_str) {
                        let text = params
                            .pointer("/textDocument/text")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .or_else(|| self.documents.get(uri).cloned());
                        if let Some(text) = text {
                            self.documents.insert(uri.to_string(), text.clone());
                            step.messages
                                .push(self.publish_diagnostics_value(uri, &text));
                        }
                    }
                }
            }
            "textDocument/documentSymbol" => {
                let symbols = msg
                    .params
                    .as_ref()
                    .and_then(|p| p.pointer("/textDocument/uri"))
                    .and_then(Value::as_str)
                    .and_then(|uri| self.documents.get(uri).map(|t| document_symbols(uri, t)))
                    .unwrap_or_default();
                step.messages
                    .push(response_value(id, Some(json!(symbols)), None));
            }
            "textDocument/completion" => {
                let uri = msg
                    .params
                    .as_ref()
                    .and_then(|p| p.pointer("/textDocument/uri"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                step.messages.push(response_value(
                    id,
                    Some(json!({
                        "isIncomplete": false,
                        "items": completion_items(uri)
                    })),
                    None,
                ));
            }
            "textDocument/hover" => {
                let hover = msg.params.as_ref().and_then(|params| {
                    let uri = params
                        .pointer("/textDocument/uri")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let line = params
                        .pointer("/position/line")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let character = params
                        .pointer("/position/character")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    hover_info(self, uri, line, character)
                });
                step.messages
                    .push(response_value(id, Some(json!(hover)), None));
            }
            "textDocument/codeAction" => {
                let uri = msg
                    .params
                    .as_ref()
                    .and_then(|p| p.pointer("/textDocument/uri"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let mut actions = Vec::new();
                let text = self.documents.get(uri).cloned().unwrap_or_default();
                let diags = self.diagnostics_for(uri, &text);

                for diag in &diags {
                    let message = diag.get("message").and_then(Value::as_str).unwrap_or("");
                    if message.contains("missing a lode signature") {
                        let filename = uri.rsplit('/').next().unwrap_or("file");
                        actions.push(json!({
                            "title": "Insert @file signature header",
                            "kind": "quickfix",
                            "diagnostics": [diag],
                            "edit": {
                                "changes": {
                                    uri: [{
                                        "range": {
                                            "start": { "line": 0, "character": 0 },
                                            "end": { "line": 0, "character": 0 }
                                        },
                                        "newText": format!("// @file {filename}\n")
                                    }]
                                }
                            }
                        }));
                    } else if message.contains("Filename '") {
                        if let Some(expected) = message
                            .split("should be '")
                            .nth(1)
                            .and_then(|s| s.strip_suffix('\''))
                        {
                            if let Some(parent_uri) = uri.rsplit_once('/').map(|(p, _)| p) {
                                let new_uri = format!("{parent_uri}/{expected}");
                                actions.push(json!({
                                    "title": format!("Rename file to `{expected}`"),
                                    "kind": "quickfix",
                                    "diagnostics": [diag],
                                    "edit": {
                                        "documentChanges": [{
                                            "kind": "rename",
                                            "oldUri": uri,
                                            "newUri": new_uri
                                        }]
                                    }
                                }));
                            }
                        }
                    } else if message.to_ascii_lowercase().contains("secret") {
                        if let Some(range) = diag.get("range") {
                            actions.push(json!({
                                "title": "Redact secret placeholder",
                                "kind": "quickfix",
                                "diagnostics": [diag],
                                "edit": {
                                    "changes": {
                                        uri: [{
                                            "range": range,
                                            "newText": "SECRET_REDACTED=changeme"
                                        }]
                                    }
                                }
                            }));
                        }
                    }
                }
                step.messages
                    .push(response_value(id, Some(json!(actions)), None));
            }
            _ => {
                step.messages.push(response_value(
                    id,
                    None,
                    Some(JsonRpcError {
                        code: -32601,
                        message: format!("Method not found: {method}"),
                    }),
                ));
            }
        }
        step
    }

    pub fn diagnostics_for(&mut self, uri: &str, text: &str) -> Vec<Value> {
        let mut diagnostics = Vec::new();

        if should_require_signature(uri)
            && !text
                .lines()
                .take(20)
                .any(|line| line.contains("@file") || line.contains("@project"))
        {
            diagnostics.push(json!({
                "range": {
                    "start": { "line": 0, "character": 0 },
                    "end": { "line": 0, "character": 1 }
                },
                "severity": 3,
                "source": "lode",
                "message": "file is missing a lode signature header"
            }));
        }

        let secret_diagnostics =
            if self.last_secret_scan.get(uri).map(|(t, _)| t.as_str()) != Some(text) {
                let result = scan_secrets_via_core(text);
                self.last_secret_scan
                    .insert(uri.to_string(), (text.to_string(), result.clone()));
                result
            } else {
                self.last_secret_scan
                    .get(uri)
                    .map(|(_, d)| d.clone())
                    .unwrap_or_default()
            };
        diagnostics.extend(secret_diagnostics);

        if self.redact_diagnostics {
            for diag in &mut diagnostics {
                if let Some(msg) = diag.get("message").and_then(Value::as_str) {
                    let redacted = crate::redact(msg);
                    if redacted != msg {
                        diag["message"] = json!(redacted);
                    }
                }
            }
        }

        if let Some(convention_diag) = check_filename_convention(uri) {
            diagnostics.push(convention_diag);
        }

        diagnostics
    }

    fn publish_diagnostics_value(&mut self, uri: &str, text: &str) -> Value {
        let diagnostics = self.diagnostics_for(uri, text);
        serde_json::to_value(JsonRpcNotification {
            jsonrpc: "2.0",
            method: "textDocument/publishDiagnostics".to_string(),
            params: json!({
                "uri": uri,
                "diagnostics": diagnostics
            }),
        })
        .unwrap_or(Value::Null)
    }
}

fn response_value(id: Value, result: Option<Value>, error: Option<JsonRpcError>) -> Value {
    serde_json::to_value(JsonRpcResponse {
        jsonrpc: "2.0",
        id,
        result,
        error,
    })
    .unwrap_or(Value::Null)
}

fn should_require_signature(uri: &str) -> bool {
    ["rs", "ts", "js", "py", "go", "java", "c", "cpp", "h", "hpp"]
        .iter()
        .any(|ext| uri.ends_with(&format!(".{ext}")))
}

fn scan_secrets_via_core(text: &str) -> Vec<Value> {
    let mut diagnostics: Vec<Value> = crate::scan_content(text)
        .iter()
        .map(|finding| {
            let message = if finding.kind == "suspicious credential assignment" {
                "Potential secret detected: suspicious credential assignment".to_string()
            } else {
                format!("Potential secret detected: {}", finding.kind)
            };
            json!({
                "range": {
                    "start": { "line": (finding.line - 1) as u32, "character": 0 },
                    "end": { "line": (finding.line - 1) as u32, "character": 0 }
                },
                "severity": 2,
                "message": message,
                "source": "lode"
            })
        })
        .collect();

    if diagnostics.is_empty() {
        for (line_index, line) in text.lines().enumerate() {
            if line.contains("ghp_") || line.contains("github_pat_") {
                diagnostics.push(json!({
                    "range": {
                        "start": { "line": line_index, "character": 0 },
                        "end": { "line": line_index, "character": line.len() }
                    },
                    "severity": 1,
                    "source": "lode",
                    "message": "possible secret token"
                }));
            }
        }
    }

    diagnostics
}

fn check_filename_convention(uri: &str) -> Option<Value> {
    if !uri.starts_with("file://") {
        return None;
    }
    let filename = uri.rsplit('/').next().or_else(|| uri.rsplit('\\').next())?;
    let expected = crate::normalize_name(filename, &crate::default_config());
    if expected != filename {
        return Some(json!({
            "range": {
                "start": { "line": 0, "character": 0 },
                "end": { "line": 0, "character": 1 }
            },
            "severity": 3,
            "message": format!("Filename '{filename}' should be '{expected}'"),
            "source": "lode"
        }));
    }
    None
}

fn document_symbols(uri: &str, text: &str) -> Vec<Value> {
    let mut symbols = Vec::new();
    if uri.ends_with(".rs") {
        for (line_index, line) in text.lines().enumerate() {
            let trimmed = line.trim();
            let (kind_char, name) = if let Some(name) = trimmed.strip_prefix("pub fn ") {
                ("Function", name)
            } else if let Some(name) = trimmed.strip_prefix("fn ") {
                ("Function", name)
            } else if let Some(name) = trimmed.strip_prefix("pub struct ") {
                ("Struct", name)
            } else if let Some(name) = trimmed.strip_prefix("struct ") {
                ("Struct", name)
            } else if let Some(name) = trimmed.strip_prefix("pub enum ") {
                ("Enum", name)
            } else if let Some(name) = trimmed.strip_prefix("enum ") {
                ("Enum", name)
            } else if let Some(name) = trimmed.strip_prefix("pub trait ") {
                ("Interface", name)
            } else if let Some(name) = trimmed.strip_prefix("trait ") {
                ("Interface", name)
            } else if trimmed.starts_with("impl") {
                let rest = trimmed.strip_prefix("impl").unwrap_or("").trim();
                let name = rest.split_whitespace().next().unwrap_or("impl");
                ("Method", name)
            } else if let Some(name) = trimmed.strip_prefix("pub mod ") {
                ("Module", name)
            } else if let Some(name) = trimmed.strip_prefix("mod ") {
                ("Module", name)
            } else {
                continue;
            };
            let symbol_name = name
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .next()
                .unwrap_or(name)
                .to_string();
            symbols.push(json!({
                "name": symbol_name,
                "kind": kind_char,
                "location": {
                    "uri": uri,
                    "range": {
                        "start": { "line": line_index as u32, "character": 0 },
                        "end": { "line": line_index as u32, "character": line.len() as u32 }
                    }
                }
            }));
        }
    }
    symbols
}

fn completion_items(uri: &str) -> Vec<Value> {
    if uri.ends_with(".rs") {
        RUST_KEYWORDS
            .iter()
            .map(|kw| {
                json!({
                    "label": kw,
                    "kind": 14,
                    "detail": "Rust keyword",
                    "insertText": kw
                })
            })
            .collect()
    } else if uri.ends_with(".toml") {
        vec![
            json!({ "label": "schema_version", "detail": "Config schema version", "insertText": "schema_version = 3" }),
            json!({ "label": "active_profile", "detail": "Active profile name", "insertText": "active_profile = \"\"" }),
            json!({ "label": "[identity]", "detail": "Identity section" }),
            json!({ "label": "[convention]", "detail": "Convention rules section" }),
            json!({ "label": "[git]", "detail": "Git configuration section" }),
            json!({ "label": "lode init", "detail": "Initialize project" }),
            json!({ "label": "lode check", "detail": "Check conventions" }),
            json!({ "label": "lode scan", "detail": "Scan secrets" }),
        ]
    } else {
        Vec::new()
    }
}

fn hover_info(state: &LspState, uri: &str, line: usize, character: usize) -> Option<Value> {
    let text = state.documents.get(uri)?;
    let line_content = text.lines().nth(line)?;
    let word = line_content
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .find(|w| {
            let start = line_content.find(w).unwrap_or(0);
            character >= start && character <= start + w.len()
        })?;
    if word.is_empty() {
        return None;
    }
    let detail = if RUST_KEYWORDS.contains(&word) {
        format!("Rust keyword: `{word}`")
    } else if word.chars().next().is_some_and(char::is_uppercase) {
        format!("Type or struct: `{word}`")
    } else if word.ends_with("()") || line_content.trim().starts_with("fn ") {
        format!("Function: `{word}`")
    } else {
        format!("Identifier: `{word}`")
    };
    Some(json!({
        "contents": {
            "kind": "markdown",
            "value": detail
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_diagnostics_use_core_scanner() {
        let diagnostics = scan_secrets_via_core("API_KEY=real-value\n");
        assert_eq!(diagnostics.len(), 1);
    }

    #[test]
    fn filename_diagnostics_use_core_normalization() {
        let diagnostic = check_filename_convention("file:///tmp/bad-name.rs").unwrap();
        assert!(diagnostic["message"]
            .as_str()
            .unwrap()
            .contains("bad_name.rs"));
        assert!(check_filename_convention("file:///tmp/README.md").is_none());
    }

    #[test]
    fn scan_secrets_detects_multiple_secrets() {
        let token = format!("ghp_{}", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8");
        let text = format!("API_KEY=secret1234\nGITHUB_TOKEN={token}\n");
        let diagnostics = scan_secrets_via_core(&text);
        assert!(diagnostics.len() >= 2);
    }

    #[test]
    fn check_filename_convention_handles_windows_paths() {
        assert!(check_filename_convention("file:///C:/project/bad-name.rs").is_some());
        assert!(check_filename_convention("file:///C:/project/README.md").is_none());
    }
}
