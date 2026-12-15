//! Kiri's engine: sessions, the agent loop, providers, and the ACP server for IDEs.

#![warn(missing_docs)]

mod agent;
mod env;
pub mod logging;
pub mod protocol;
mod provider;
pub mod session;
