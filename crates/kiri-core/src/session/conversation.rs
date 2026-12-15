//! The conversation a session keeps: its messages and who wrote each.

/// Who wrote a message of the conversation.
#[derive(Clone, Copy)]
pub(crate) enum Role {
    User,
    Assistant,
}

impl Role {
    /// The role's name in the Chat Completions API.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

/// One message of the conversation, as the provider receives it.
#[derive(Clone)]
pub(crate) struct Message {
    pub(crate) role: Role,
    pub(crate) text: String,
    pub(crate) reasoning: Option<String>,
}

impl Message {
    /// A message the user wrote.
    pub(crate) fn user(text: String) -> Self {
        Self {
            role: Role::User,
            text,
            reasoning: None,
        }
    }
}
