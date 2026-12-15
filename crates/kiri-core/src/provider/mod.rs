//! Model providers, one file each, and what the agent receives from them.

pub(crate) mod catalog;
pub(crate) mod openai_compatible;

use thiserror::Error;

/// Why a request or its stream failed; the message is the user's.
#[derive(Debug, Error, PartialEq)]
pub(crate) enum ProviderError {
    #[error("The endpoint rejected the API key (HTTP {0}).")]
    KeyRejected(u16),
    #[error("The endpoint is limiting requests (HTTP 429): {0}")]
    Limiting(String),
    #[error("The endpoint rejected the request (HTTP {status}): {text}")]
    Rejected { status: u16, text: String },
    #[error("The endpoint failed (HTTP {status}): {text}")]
    Failed { status: u16, text: String },
    #[error("Could not reach {base_url}: {cause}")]
    Unreachable { base_url: String, cause: String },
    #[error("The endpoint sent nothing for {0} seconds.")]
    Silent(u64),
    #[error("The endpoint closed the stream before the turn finished.")]
    StreamClosed,
    #[error("The endpoint failed during the stream: {0}")]
    StreamFailed(String),
    #[error("The endpoint sent a chunk Kiri cannot read: {0}")]
    UnreadableChunk(String),
}

impl ProviderError {
    /// The failure's name and HTTP status, for a log line with no content.
    pub(crate) fn log_fields(&self) -> (&'static str, Option<u16>) {
        match self {
            Self::KeyRejected(status) => ("key rejected", Some(*status)),
            Self::Limiting(_) => ("limiting requests", Some(429)),
            Self::Rejected { status, .. } => ("request rejected", Some(*status)),
            Self::Failed { status, .. } => ("endpoint failed", Some(*status)),
            Self::Unreachable { .. } => ("unreachable", None),
            Self::Silent(_) => ("silent", None),
            Self::StreamClosed => ("stream closed", None),
            Self::StreamFailed(_) => ("stream failed", None),
            Self::UnreadableChunk(_) => ("unreadable chunk", None),
        }
    }
}

/// How a reply ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ReplyEnd {
    Complete,
    OutputLimit,
    Refused,
}

/// One piece of a streamed reply.
#[derive(Debug, PartialEq)]
pub(crate) enum ProviderEvent {
    Reasoning(String),
    Text(String),
    ToolCallFragment {
        index: u64,
        id: Option<String>,
        name: Option<String>,
        arguments: Option<String>,
    },
}
