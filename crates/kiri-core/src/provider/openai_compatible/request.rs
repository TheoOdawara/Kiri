//! The Chat Completions request body.

use serde::Serialize;
use serde_json::{Map, Value};

use super::OpenAiCompatible;
use crate::session::Message;

/// A request that streams a reply; the configured parameters sit beside Kiri's own keys.
#[derive(Serialize)]
pub(super) struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    stream: bool,
    #[serde(flatten)]
    params: &'a Map<String, Value>,
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'static str,
    content: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_content: Option<&'a str>,
}

impl OpenAiCompatible {
    /// The request for a reply to the conversation.
    pub(super) fn request<'a>(&'a self, messages: &'a [Message]) -> ChatRequest<'a> {
        let messages = messages
            .iter()
            .map(|message| ChatMessage {
                role: message.role.as_str(),
                content: &message.text,
                reasoning_content: message
                    .reasoning
                    .as_deref()
                    .filter(|_| self.replays_reasoning),
            })
            .collect();
        ChatRequest {
            model: &self.model,
            messages,
            stream: true,
            params: &self.request_params,
        }
    }
}
