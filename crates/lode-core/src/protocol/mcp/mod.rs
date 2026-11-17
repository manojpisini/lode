#![deny(unsafe_code)]

pub mod error;
pub mod prompts;
pub mod resources;
pub mod schema;
pub mod server;
pub mod tools;
pub(crate) mod util;

pub use error::McpError;
pub use server::McpServer;
