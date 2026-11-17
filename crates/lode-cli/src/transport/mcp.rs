#![deny(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};

use camino::Utf8PathBuf;
use lode_core::protocol::mcp;
use lode_core::{
    command_names, default_config, global_asset_dir, load_global_config, load_metrics,
    profile_names, recipe_names, redact, LodeError, Result,
};
use serde_json::{json, Value};

static MCP_INITIALIZED: AtomicBool = AtomicBool::new(false);

pub(crate) fn mcp_command_names() -> Vec<String> {
    let mut names = command_names()
        .iter()
        .map(|name| (*name).to_string())
        .collect::<BTreeSet<_>>();
    for dir in [Utf8PathBuf::from(".lode").join("commands")]
        .into_iter()
        .chain(global_asset_dir("commands").ok())
    {
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let Ok(path) = Utf8PathBuf::from_path_buf(entry.path()) else {
                    continue;
                };
                if path.extension() == Some("toml") {
                    if let Some(stem) = path.file_stem() {
                        names.insert(stem.to_string());
                    }
                }
            }
        }
    }
    names.into_iter().collect()
}

pub(crate) fn run_mcp_stdio() -> Result<()> {
    let mut input = String::new();
    io::stdin()
        .read_to_string(&mut input)
        .map_err(|source| LodeError::Io {
            path: "stdin".into(),
            source,
        })?;
    for line in input.lines().filter(|line| !line.trim().is_empty()) {
        let request: Value = serde_json::from_str(line)
            .map_err(|error| LodeError::Message(format!("invalid MCP request: {error}")))?;
        println!("{}", mcp_handle_request(&request));
    }
    Ok(())
}

pub(crate) fn mcp_handle_request(request: &Value) -> String {
    let method = request["method"].as_str().unwrap_or("");
    let id = request.get("id").cloned().unwrap_or(json!(null));
    if method == "initialize" {
        MCP_INITIALIZED.store(true, Ordering::SeqCst);
    } else if method != "notifications/initialized" && !MCP_INITIALIZED.load(Ordering::SeqCst) {
        return json!({"jsonrpc":"2.0","error":{"code":-32000,"message":"not initialized"},"id":id}).to_string();
    }
    match method {
        "tools/list" => json!({"jsonrpc":"2.0","result":mcp_tools(),"id":id}).to_string(),
        "tools/call" => match mcp_call_tool(request) {
            Ok(v) => json!({"jsonrpc":"2.0","result":v,"id":id}).to_string(),
            Err((c, m)) => json!({"jsonrpc":"2.0","error":{"code":c,"message":m},"id":id}).to_string(),
        },
        "resources/list" => json!({"jsonrpc":"2.0","result":mcp_resources(),"id":id}).to_string(),
        "resources/read" => match mcp_read_resource(request) {
            Ok(v) => json!({"jsonrpc":"2.0","result":v,"id":id}).to_string(),
            Err((c, m)) => json!({"jsonrpc":"2.0","error":{"code":c,"message":m},"id":id}).to_string(),
        },
        "prompts/list" => json!({"jsonrpc":"2.0","result":mcp_prompts(),"id":id}).to_string(),
        "initialize" => json!({
            "jsonrpc":"2.0",
            "result":{
                "protocolVersion":"2024-11-05",
                "capabilities":{"tools":{},"resources":{"listChanged":false},"prompts":{"listChanged":false}},
                "serverInfo":{"name":"lode","version":env!("CARGO_PKG_VERSION")}
            },
            "id":id
        }).to_string(),
        _ => mcp::McpServer::new().handle_request(request).to_string(),
    }
}

pub(crate) fn mcp_tools() -> Value {
    let mut tools: Vec<Value> = mcp::tools::register_all_tools()
        .iter()
        .map(|t| json!({"name": t.name, "description": t.description, "inputSchema": t.input_schema}))
        .collect();
    tools.push(json!({"name": "lode_scan_foreign", "description": "Analyse a non-Lode project and return a local adoption/migration report.", "inputSchema": {"type": "object", "properties": {"path": {"type": "string", "description": "Project path to inspect."}},"required": ["path"]}}));
    tools.push(json!({"name": "lode_profile_list", "description": "List embedded/default profile names.", "inputSchema": {"type": "object", "properties": {}}}));
    tools.push(json!({"name": "lode_recipe_list", "description": "List embedded/default recipe names.", "inputSchema": {"type": "object", "properties": {}}}));
    tools.push(json!({"name": "lode_metrics_show", "description": "Return the latest project metrics snapshot if available.", "inputSchema": {"type": "object", "properties": {}}}));
    for slug in mcp_command_names() {
        tools.push(json!({"name": format!("lode_custom_{slug}"), "description": format!("Discover local custom command `{slug}`."), "inputSchema": {"type": "object", "properties": {}}}));
    }
    json!({"tools": tools})
}

pub(crate) fn mcp_resources() -> Value {
    json!({"resources": mcp::resources::list_resources()})
}

pub(crate) fn mcp_prompts() -> Value {
    json!({"prompts": mcp::prompts::list_prompts()})
}

pub(crate) fn mcp_call_tool(request: &Value) -> std::result::Result<Value, (i64, String)> {
    let name = request
        .pointer("/params/name")
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, "missing params.name".to_string()))?;
    let args = request
        .pointer("/params/arguments")
        .cloned()
        .unwrap_or(json!({}));
    let is_cli_tool = matches!(
        name,
        "lode_scan_foreign"
            | "lode_profile_list"
            | "lode_recipe_list"
            | "lode_metrics_show"
            | "lode_pkg_audit"
            | "lode_pkg_outdated"
            | "lode_pkg_update"
    );
    if !name.starts_with("lode_custom_") && !is_cli_tool {
        let validator = mcp::tools::ToolInputValidator::new(&mcp::tools::register_all_tools());
        validator.validate(name, &args).map_err(|e| (-32602, e))?;
    }
    let value = match name {
        "lode_scan_foreign" => {
            let path = args
                .get("path")
                .and_then(Value::as_str)
                .map(Utf8PathBuf::from)
                .map(Ok)
                .unwrap_or_else(crate::current_dir)
                .map_err(|e| (-32603, e.to_string()))?;
            serde_json::to_value(
                crate::scan_foreign_project(&path).map_err(|e| (-32603, e.to_string()))?,
            )
            .map_err(|e| (-32603, e.to_string()))?
        }
        "lode_pkg_outdated" => {
            let manager = crate::detect_package_manager().unwrap_or_else(|| "unknown".to_string());
            serde_json::to_value(crate::PackageOperationPlan::new(
                "outdated",
                &manager,
                crate::package_outdated_args(&manager).map_err(|e| (-32603, e.to_string()))?,
            ))
            .map_err(|e| (-32603, e.to_string()))?
        }
        "lode_pkg_audit" => {
            let manager = crate::detect_package_manager().unwrap_or_else(|| "unknown".to_string());
            let fail_on = args.get("fail_on").and_then(Value::as_str);
            serde_json::to_value(crate::PackageOperationPlan::new(
                "audit",
                &manager,
                crate::package_audit_args(&manager, fail_on)
                    .map_err(|e| (-32603, e.to_string()))?,
            ))
            .map_err(|e| (-32603, e.to_string()))?
        }
        "lode_pkg_update" => {
            let manager = crate::detect_package_manager().unwrap_or_else(|| "unknown".to_string());
            let pkg_name = args.get("name").and_then(Value::as_str);
            serde_json::to_value(crate::PackageOperationPlan::new(
                "update",
                &manager,
                crate::package_update_args(&manager, pkg_name)
                    .map_err(|e| (-32603, e.to_string()))?,
            ))
            .map_err(|e| (-32603, e.to_string()))?
        }
        "lode_profile_list" => json!(profile_names()),
        "lode_recipe_list" => json!(recipe_names()),
        "lode_metrics_show" => {
            let cwd = crate::current_dir().map_err(|e| (-32603, e.to_string()))?;
            serde_json::to_value(load_metrics(&cwd).map_err(|e| (-32603, e.to_string()))?)
                .map_err(|e| (-32603, e.to_string()))?
        }
        other if other.starts_with("lode_custom_") => {
            mcp_custom_command_value(other.trim_start_matches("lode_custom_"))
                .map_err(|e| (-32603, e.to_string()))?
        }
        _ => mcp::tools::dispatch_tool(name, &args).map_err(|e| (-32603, redact(&e)))?,
    };
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
    Ok(json!({"content": [{"type": "text", "text": redact(&text)}]}))
}

pub(crate) fn mcp_read_resource(request: &Value) -> std::result::Result<Value, (i64, String)> {
    let uri = request
        .pointer("/params/uri")
        .and_then(Value::as_str)
        .ok_or_else(|| (-32602, "missing params.uri".to_string()))?;
    let text = match uri {
        "lode://snippets" => serde_json::to_string_pretty(&crate::snippet_inventory())
            .map_err(|e| (-32603, e.to_string()))?,
        "lode://project/time" => {
            serde_json::to_string_pretty(&crate::load_time_log().unwrap_or_default())
                .map_err(|e| (-32603, e.to_string()))?
        }
        "lode://project/config" => {
            toml::to_string_pretty(&load_global_config().unwrap_or_else(|_| default_config()))
                .map_err(|e| (-32603, e.to_string()))?
        }
        "lode://project/conventions" => {
            let config = load_global_config().unwrap_or_else(|_| default_config());
            serde_json::to_string_pretty(&config.convention).map_err(|e| (-32603, e.to_string()))?
        }
        _ => {
            let contents =
                mcp::resources::read_resource(uri).map_err(|e| (e.code(), e.to_string()))?;
            return Ok(json!({"contents": contents}));
        }
    };
    Ok(json!({
        "contents": [{
            "uri": uri,
            "mimeType": if uri == "lode://project/config" { "application/toml" } else { "application/json" },
            "text": text
        }]
    }))
}

pub(crate) fn mcp_custom_command_value(slug: &str) -> Result<Value> {
    crate::safe_relative_path(slug)?;
    let path = crate::resolve_command_path(slug)?;
    let raw = fs::read_to_string(&path).map_err(|source| LodeError::Io {
        path: path.as_str().into(),
        source,
    })?;
    let value: toml::Value =
        toml::from_str(&raw).map_err(|error| LodeError::Message(error.to_string()))?;
    Ok(json!({
        "slug": slug,
        "path": path,
        "description": value.get("description").and_then(toml::Value::as_str),
        "steps": value.get("steps").and_then(toml::Value::as_array).map(|steps| {
            steps.iter().map(|step| json!({
                "kind": step.get("kind").and_then(toml::Value::as_str).unwrap_or("shell"),
                "run": step.get("run").and_then(toml::Value::as_str).unwrap_or_default()
            })).collect::<Vec<_>>()
        }).unwrap_or_default()
    }))
}
