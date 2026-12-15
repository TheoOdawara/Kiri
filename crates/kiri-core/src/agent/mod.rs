//! The agent loop: one turn from the prompt to the provider's reply, streamed as session updates.

mod batching;

use std::sync::Arc;

use agent_client_protocol_schema::v1::StopReason;
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, sleep_until};

use crate::provider::openai_compatible::OpenAiCompatible;
use crate::provider::{ProviderError, ReplyEnd};
use crate::session::{Message, SharedState, TurnEvent};
use batching::{ReceiverGone, TurnOutput};

/// Everything a turn needs to run on its own task.
pub(crate) struct TurnInput {
    pub(crate) session: SharedState,
    pub(crate) prompt: String,
    pub(crate) cancelled: Arc<Notify>,
    pub(crate) events: mpsc::Sender<TurnEvent>,
}

enum Ending {
    Finished(ReplyEnd),
    Cancelled,
    Failed(ProviderError),
}

/// Why streaming the reply stopped before its end.
enum StreamFailure {
    Provider(ProviderError),
    ReceiverGone,
}

impl From<ProviderError> for StreamFailure {
    fn from(cause: ProviderError) -> Self {
        Self::Provider(cause)
    }
}

impl From<ReceiverGone> for StreamFailure {
    fn from(_: ReceiverGone) -> Self {
        Self::ReceiverGone
    }
}

/// Runs a turn to its end and reports it through the turn's events.
pub(crate) async fn run_turn(input: TurnInput) {
    let (provider, mut messages) = {
        let session = input.session.lock();
        (Arc::clone(&session.provider), session.messages.clone())
    };
    messages.push(Message::user(input.prompt));

    let mut output = TurnOutput::new(input.events.clone());
    let ending = tokio::select! {
        biased;
        () = input.cancelled.notified() => Ending::Cancelled,
        reply = stream_reply(&provider, &messages, &mut output) => match reply {
            Ok(end) => Ending::Finished(end),
            Err(StreamFailure::Provider(cause)) => Ending::Failed(cause),
            Err(StreamFailure::ReceiverGone) => Ending::Cancelled,
        },
    };
    output.finish().await;

    // The conversation is updated and `running_turn` cleared before the last event goes out, so the
    // client's next prompt never finds the turn still running.
    let last = {
        let mut session = input.session.lock();
        session.running_turn = None;
        match ending {
            Ending::Finished(end) => {
                if end != ReplyEnd::Refused
                    && let Some(reply) = output.into_message()
                {
                    messages.push(reply);
                    session.messages = messages;
                }
                TurnEvent::Ended(match end {
                    ReplyEnd::Complete => StopReason::EndTurn,
                    ReplyEnd::OutputLimit => StopReason::MaxTokens,
                    ReplyEnd::Refused => StopReason::Refusal,
                })
            }
            Ending::Cancelled => TurnEvent::Ended(StopReason::Cancelled),
            Ending::Failed(cause) => {
                let (failure, status) = cause.log_fields();
                tracing::warn!(failure, status, "a turn failed");
                TurnEvent::Failed(cause.to_string())
            }
        }
    };
    let _ = input.events.send(last).await;
}

async fn stream_reply(
    provider: &OpenAiCompatible,
    messages: &[Message],
    output: &mut TurnOutput,
) -> Result<ReplyEnd, StreamFailure> {
    let mut reply = provider.send(messages).await?;
    loop {
        let deadline = output.deadline();
        let event = tokio::select! {
            () = sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => {
                output.flush().await?;
                continue;
            }
            event = reply.next_event() => event?,
        };
        let Some(event) = event else {
            return Ok(reply.end());
        };
        output.accept(event).await?;
    }
}
