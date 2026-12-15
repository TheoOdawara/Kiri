//! Sessions: the engine that opens them, their conversation, and the turns they run.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use agent_client_protocol_schema::v1::{SessionId, SessionUpdate, StopReason};
use thiserror::Error;
use tokio::sync::{Notify, mpsc};

pub use crate::env::ConfigError;

use crate::agent;
use crate::env;
use crate::provider::openai_compatible::OpenAiCompatible;

const TURN_EVENTS: usize = 64;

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

/// What a session holds between turns, shared with the turn that runs.
pub(crate) struct SessionState {
    pub(crate) provider: Arc<OpenAiCompatible>,
    pub(crate) messages: Vec<Message>,
    pub(crate) running_turn: Option<Arc<Notify>>,
}

/// The engine, configured once from the environment, that opens sessions.
pub struct Engine {
    provider: Arc<OpenAiCompatible>,
}

impl Engine {
    /// Reads the provider's configuration from the environment.
    pub fn from_env() -> Result<Self, ConfigError> {
        let provider = env::provider_config()
            .and_then(OpenAiCompatible::new)
            .inspect_err(|cause| tracing::warn!(%cause, "the configuration is invalid"))?;
        Ok(Self {
            provider: Arc::new(provider),
        })
    }

    /// Opens a session with an empty conversation.
    pub fn new_session(&self) -> Session {
        Session {
            id: SessionId::new(new_session_id()),
            state: Arc::new(Mutex::new(SessionState {
                provider: Arc::clone(&self.provider),
                messages: Vec::new(),
                running_turn: None,
            })),
        }
    }
}

/// Why a prompt did not start a turn.
#[derive(Debug, Error, PartialEq)]
pub enum PromptError {
    /// The prompt holds only whitespace.
    #[error("The prompt is empty.")]
    Empty,
    /// The session's previous turn has not ended.
    #[error("A turn is already running in this session.")]
    TurnRunning,
}

/// One conversation, which runs one turn at a time.
pub struct Session {
    id: SessionId,
    state: Arc<Mutex<SessionState>>,
}

impl Session {
    /// The session's UUIDv7.
    pub fn id(&self) -> &SessionId {
        &self.id
    }

    /// Starts a turn on the prompt; its events arrive through the returned turn.
    pub fn prompt(&self, prompt: String) -> Result<Turn, PromptError> {
        if prompt.trim().is_empty() {
            return Err(PromptError::Empty);
        }
        let cancelled = Arc::new(Notify::new());
        {
            let mut state = self.state.lock().expect("no turn panics holding a session");
            if state.running_turn.is_some() {
                return Err(PromptError::TurnRunning);
            }
            state.running_turn = Some(Arc::clone(&cancelled));
        }
        let (events, received) = mpsc::channel(TURN_EVENTS);
        tokio::spawn(agent::run_turn(agent::Turn {
            session: Arc::clone(&self.state),
            prompt,
            cancelled: Arc::clone(&cancelled),
            events,
        }));
        Ok(Turn {
            events: received,
            cancelled,
        })
    }

    /// Cancels the running turn, if there is one.
    pub fn cancel(&self) {
        if let Some(cancelled) = &self
            .state
            .lock()
            .expect("no turn panics holding a session")
            .running_turn
        {
            cancelled.notify_one();
        }
    }
}

/// What a turn reports, in order; `Ended` or `Failed` comes last.
pub enum TurnEvent {
    /// Text, reasoning, or a tool call, as an ACP session update.
    Update(Box<SessionUpdate>),
    /// The turn ended for this reason.
    Ended(StopReason),
    /// The turn failed; the message is the user's.
    Failed(String),
}

/// A running turn. Dropping it cancels the turn.
pub struct Turn {
    events: mpsc::Receiver<TurnEvent>,
    cancelled: Arc<Notify>,
}

impl Turn {
    /// The turn's next event, or `None` after the last one.
    pub async fn next_event(&mut self) -> Option<TurnEvent> {
        self.events.recv().await
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.cancelled.notify_one();
    }
}

// shortcut: the random bits come from std's OS-seeded hasher and are not cryptographic, upgrade when std::random is stable or an ID becomes a secret.
fn new_session_id() -> String {
    let random = || RandomState::new().build_hasher().finish();
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64);
    uuid_v7(millis, random(), random())
}

fn uuid_v7(millis: u64, random_high: u64, random_low: u64) -> String {
    let variant_and_random = (random_low & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-7{:03x}-{:04x}-{:012x}",
        (millis >> 16) & 0xffff_ffff,
        millis & 0xffff,
        random_high & 0xfff,
        variant_and_random >> 48,
        variant_and_random & 0xffff_ffff_ffff,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_id_is_a_uuid_v7_with_the_time_in_front() {
        assert_eq!(
            uuid_v7(0x0190_1234_5678, u64::MAX, 0),
            "01901234-5678-7fff-8000-000000000000"
        );
        assert_eq!(
            uuid_v7(u64::MAX, 0, u64::MAX),
            "ffffffff-ffff-7000-bfff-ffffffffffff"
        );
    }

    #[test]
    fn two_session_ids_differ() {
        assert_ne!(new_session_id(), new_session_id());
    }
}
