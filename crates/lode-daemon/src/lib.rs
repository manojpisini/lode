//! Background file watcher daemon for [**LODE**](https://github.com/manojpisini/lode).
//!
//! `lode-daemon` is the only crate in the LODE workspace with an async runtime
//! (`tokio`) and filesystem watcher (`notify`). It monitors registered project
//! roots with debounced change detection, serves warm state over authenticated
//! local IPC (32-byte per-session token), and shuts down cleanly via an idle
//! watchdog.
//!
//! Every `lode` command works directly without the daemon; running it is
//! optional.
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
