//! A running turn, as its client sees it: the events it reports, in order.

use std::sync::Arc;

use agent_client_protocol_schema::v1::{SessionUpdate, StopReason};
use tokio::sync::{Notify, mpsc};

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
    pub(super) fn new(events: mpsc::Receiver<TurnEvent>, cancelled: Arc<Notify>) -> Self {
        Self { events, cancelled }
    }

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
