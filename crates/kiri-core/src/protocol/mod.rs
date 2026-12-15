//! ACP for IDEs: JSON-RPC over stdio, answered by the engine in this process.

mod acp;
mod framing;
mod jsonrpc;

pub use acp::serve_stdio;
pub use agent_client_protocol_schema::v1::{
    ContentBlock, ContentChunk, SessionId, SessionUpdate, StopReason, ToolCallId,
};
