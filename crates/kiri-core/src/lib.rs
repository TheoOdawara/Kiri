//! Kiri's engine: sessions, the agent loop, providers, and the ACP server for IDEs.

#![warn(missing_docs)]
#![deny(clippy::print_stdout, clippy::print_stderr)]

mod agent;
mod env;
mod home;
pub mod log;
pub mod protocol;
mod provider;
pub mod session;

pub use env::ConfigError;
pub use home::HomeError;
