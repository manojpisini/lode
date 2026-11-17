#![deny(unsafe_code)]

use std::io::{self, BufRead, BufReader, Read, Write};

use lode_core::protocol::lsp::LspState;
use lode_core::{LodeError, Result};
use serde_json::Value;

const MAX_CONTENT_LENGTH: usize = 4 * 1024 * 1024;

/// Runs the LSP stdio loop, supporting both standard `Content-Length` framing
/// (VS Code / Zed / Neovim) and line-delimited JSON-RPC.
pub(crate) fn run_lsp_stdio() -> Result<()> {
    let mut state = LspState::default();
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();

    loop {
        let mut first_line = String::new();
        let bytes = reader
            .read_line(&mut first_line)
            .map_err(|source| LodeError::Io {
                path: "stdin".into(),
                source,
            })?;
        if bytes == 0 {
            break;
        }
        let trimmed = first_line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let (framed, payload) =
            if let Some(len_str) = trimmed.to_ascii_lowercase().strip_prefix("content-length:") {
                let mut content_length = len_str.trim().parse::<usize>().ok();
                loop {
                    let mut header = String::new();
                    let n = reader
                        .read_line(&mut header)
                        .map_err(|source| LodeError::Io {
                            path: "stdin".into(),
                            source,
                        })?;
                    if n == 0 || header.trim().is_empty() {
                        break;
                    }
                    if let Some(rest) = header
                        .trim()
                        .to_ascii_lowercase()
                        .strip_prefix("content-length:")
                    {
                        content_length = rest.trim().parse::<usize>().ok();
                    }
                }
                let len = content_length.unwrap_or(0);
                if len == 0 || len > MAX_CONTENT_LENGTH {
                    continue;
                }
                let mut body = vec![0u8; len];
                reader
                    .read_exact(&mut body)
                    .map_err(|source| LodeError::Io {
                        path: "stdin".into(),
                        source,
                    })?;
                (true, String::from_utf8_lossy(&body).into_owned())
            } else {
                (false, trimmed.to_string())
            };

        let request: Value = serde_json::from_str(&payload)
            .map_err(|error| LodeError::Message(format!("invalid LSP request: {error}")))?;
        let step = state.handle_value(&request);
        for msg in step.messages {
            let body =
                serde_json::to_string(&msg).map_err(|e| LodeError::Message(e.to_string()))?;
            if framed {
                let header = format!("Content-Length: {}\r\n\r\n", body.len());
                writer
                    .write_all(header.as_bytes())
                    .map_err(|source| LodeError::Io {
                        path: "stdout".into(),
                        source,
                    })?;
                writer
                    .write_all(body.as_bytes())
                    .map_err(|source| LodeError::Io {
                        path: "stdout".into(),
                        source,
                    })?;
            } else {
                writeln!(writer, "{body}").map_err(|source| LodeError::Io {
                    path: "stdout".into(),
                    source,
                })?;
            }
            writer.flush().map_err(|source| LodeError::Io {
                path: "stdout".into(),
                source,
            })?;
        }
        if step.exit {
            break;
        }
    }
    Ok(())
}
