//! Transport-agnostic protocol handlers for MCP and LSP.
//!
//! [`mcp`] and [`lsp`] implement the Model Context Protocol and Language Server
//! Protocol message handlers without coupling to stdio or socket I/O, so
//! `lode-cli` (`lode mcp`, `lode lsp`) and in-process tests share one dispatch
//! table.

#![deny(unsafe_code)]

pub mod lsp;
pub mod mcp;
