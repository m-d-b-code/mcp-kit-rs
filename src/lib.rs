//! What every Rust MCP server behind a gateway needs and used to copy: the guarded HTTP
//! surface, the settings read at startup, the log lines, the arguments of a tool. With the `fetch`
//! feature, pages of sites that turn plain HTTP clients away. Counterpart of the Node
//! `@m-d-b-code/mcp-kit`: same HTTP contract, keep them aligned.

pub mod args;
pub mod config;
#[cfg(feature = "fetch")]
pub mod fetch;
pub mod http;
pub mod log;
pub mod run;
