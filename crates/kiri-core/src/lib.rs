//! Kiri's engine: sessions, the agent loop, providers, and the ACP server for IDEs.

#![warn(missing_docs)]
#![deny(clippy::print_stdout, clippy::print_stderr)]

mod agent;
mod env;
mod home;
mod log;
mod protocol;
mod provider;
mod session;

pub use agent_client_protocol_schema::v1 as acp;
pub use env::ConfigError;
pub use home::HomeError;
pub use log::{LogWarning, start as start_log};
pub use protocol::serve_stdio as serve_acp;
pub use session::{Engine, PromptError, Session, Turn, TurnEvent};
