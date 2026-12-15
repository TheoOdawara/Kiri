//! Sessions: the engine that opens them, and the conversation each keeps between its turns.

mod conversation;
mod turn;

use std::sync::{Arc, Mutex, MutexGuard};

use agent_client_protocol_schema::v1::SessionId;
use thiserror::Error;
use tokio::sync::{Notify, mpsc};
use uuid::Uuid;

pub(crate) use conversation::{Message, Role};
pub use turn::{Turn, TurnEvent};

use crate::agent::{self, TurnInput};
use crate::env::{self, ConfigError};
use crate::provider::openai_compatible::OpenAiCompatible;

const TURN_EVENTS: usize = 64;

/// What a session holds between turns, shared with the turn that runs.
pub(crate) struct SessionState {
    pub(crate) provider: Arc<OpenAiCompatible>,
    pub(crate) messages: Vec<Message>,
    pub(crate) running_turn: Option<Arc<Notify>>,
}

/// A session's state, shared between the session and its running turn.
#[derive(Clone)]
pub(crate) struct SharedState(Arc<Mutex<SessionState>>);

impl SharedState {
    /// Locks the state; no code panics while holding it.
    pub(crate) fn lock(&self) -> MutexGuard<'_, SessionState> {
        self.0.lock().expect("no code panics holding a session")
    }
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
            id: SessionId::new(Uuid::now_v7().to_string()),
            state: SharedState(Arc::new(Mutex::new(SessionState {
                provider: Arc::clone(&self.provider),
                messages: Vec::new(),
                running_turn: None,
            }))),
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
    state: SharedState,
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
            let mut state = self.state.lock();
            if state.running_turn.is_some() {
                return Err(PromptError::TurnRunning);
            }
            state.running_turn = Some(Arc::clone(&cancelled));
        }
        let (events, received) = mpsc::channel(TURN_EVENTS);
        tokio::spawn(agent::run_turn(TurnInput {
            session: self.state.clone(),
            prompt,
            cancelled: Arc::clone(&cancelled),
            events,
        }));
        Ok(Turn::new(received, cancelled))
    }

    /// Cancels the running turn, if there is one.
    pub fn cancel(&self) {
        if let Some(cancelled) = &self.state.lock().running_turn {
            cancelled.notify_one();
        }
    }
}
