#![cfg_attr(docsrs, feature(doc_cfg))]

//! # lode-daemon
//!
//! Optional background file-watcher daemon for
//! [**LODE**](https://github.com/manojpisini/lode), built on `tokio`, `notify`,
//! and [`lode_core`].
//!
//! `lode-daemon` is the only crate in the LODE workspace that pulls in an async
//! runtime (`tokio`) and filesystem watcher (`notify`). Every `lode` CLI
//! command works directly without the daemon; when running, `lode-daemon`
//! keeps warm watch state and handles authenticated local IPC requests.
//!
//! ## Architecture
//!
//! | Module | Role |
//! |---|---|
//! | [`watcher`] | Debounced recursive filesystem watcher (`notify`) with ring-buffered events |
//! | [`ipc`] | Authenticated local IPC server (Unix socket / Windows named pipe + TCP fallback) |
//! | [`handlers`] | Event handlers for signature headers, secret checks, and convention stamps |
//! | [`state`] | Persistent watcher state and counters across restarts |
//! | [`idle`] | Configurable idle watchdog for automatic clean shutdown |
//!
//! ## Security
//!
//! - Enforces `#![deny(unsafe_code)]`.
//! - Local IPC requests require a 32-byte per-session authentication token.
//! - File writes and path resolution route through [`lode_core::ValidatedRoot`].

#![deny(unsafe_code)]

pub mod handlers;
pub mod idle;
pub mod ipc;
pub mod state;
pub mod watcher;

pub use handlers::*;
pub use idle::*;
pub use ipc::*;
pub use state::*;
pub use watcher::*;
