//! The agent loop: one turn from the prompt to the provider's reply, streamed as session updates.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_client_protocol_schema::v1::{
    ContentBlock, ContentChunk, SessionUpdate, StopReason, ToolCall, ToolCallStatus,
    ToolCallUpdate, ToolCallUpdateFields, ToolKind,
};
use serde_json::Value;
use tokio::sync::{Notify, mpsc};
use tokio::time::{Instant, sleep_until};

use crate::provider::openai_compatible::{
    OpenAiCompatible, ProviderError, ProviderEvent, ReplyEnd,
};
use crate::session::{Message, Role, SessionState, TurnEvent};

const BATCH_INTERVAL: Duration = Duration::from_millis(10);

/// Everything a turn needs to run on its own task.
pub(crate) struct Turn {
    pub(crate) session: Arc<Mutex<SessionState>>,
    pub(crate) prompt: String,
    pub(crate) cancelled: Arc<Notify>,
    pub(crate) events: mpsc::Sender<TurnEvent>,
}

enum Ending {
    Finished(ReplyEnd),
    Cancelled,
    Failed(ProviderError),
}

#[derive(Debug)]
struct ReceiverGone;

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
pub(crate) async fn run_turn(turn: Turn) {
    let (provider, mut messages) = {
        let session = turn
            .session
            .lock()
            .expect("no turn panics holding a session");
        (Arc::clone(&session.provider), session.messages.clone())
    };
    messages.push(Message {
        role: Role::User,
        text: turn.prompt,
        reasoning: None,
    });

    let mut output = TurnOutput::new(turn.events.clone());
    let ending = tokio::select! {
        biased;
        () = turn.cancelled.notified() => Ending::Cancelled,
        reply = stream_reply(&provider, &messages, &mut output) => match reply {
            Ok(end) => Ending::Finished(end),
            Err(StreamFailure::Provider(cause)) => Ending::Failed(cause),
            Err(StreamFailure::ReceiverGone) => Ending::Cancelled,
        },
    };
    output.finish().await;

    let last = {
        let mut session = turn
            .session
            .lock()
            .expect("no turn panics holding a session");
        session.running_turn = None;
        match ending {
            Ending::Finished(end) => {
                if end != ReplyEnd::Refused && !output.text.trim().is_empty() {
                    messages.push(Message {
                        role: Role::Assistant,
                        text: output.text,
                        reasoning: (!output.reasoning.is_empty()).then_some(output.reasoning),
                    });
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
    let _ = turn.events.send(last).await;
}

async fn stream_reply(
    provider: &OpenAiCompatible,
    messages: &[Message],
    output: &mut TurnOutput,
) -> Result<ReplyEnd, StreamFailure> {
    let mut reply = provider.send(messages).await?;
    loop {
        let deadline = output.run.as_ref().map(|run| run.deadline);
        let event = tokio::select! {
            () = sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => {
                output.send_run().await?;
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

#[derive(Clone, Copy, PartialEq)]
enum RunKind {
    Reasoning,
    Text,
}

struct OpenRun {
    kind: RunKind,
    text: String,
    deadline: Instant,
}

struct OpenToolCall {
    index: u64,
    id: String,
    arguments: String,
}

struct TurnOutput {
    events: mpsc::Sender<TurnEvent>,
    run: Option<OpenRun>,
    tool_calls: Vec<OpenToolCall>,
    text: String,
    reasoning: String,
}

impl TurnOutput {
    fn new(events: mpsc::Sender<TurnEvent>) -> Self {
        Self {
            events,
            run: None,
            tool_calls: Vec::new(),
            text: String::new(),
            reasoning: String::new(),
        }
    }

    async fn accept(&mut self, event: ProviderEvent) -> Result<(), ReceiverGone> {
        match event {
            ProviderEvent::Reasoning(delta) => {
                self.extend_run(RunKind::Reasoning, &delta).await?;
                self.reasoning.push_str(&delta);
                Ok(())
            }
            ProviderEvent::Text(delta) => {
                self.extend_run(RunKind::Text, &delta).await?;
                self.text.push_str(&delta);
                Ok(())
            }
            ProviderEvent::ToolCallFragment {
                index,
                id,
                name,
                arguments,
            } => {
                if !self.tool_calls.iter().any(|call| call.index == index) {
                    self.open_tool_call(index, id, name).await?;
                }
                if let Some(arguments) = arguments
                    && let Some(call) = self.tool_calls.iter_mut().find(|call| call.index == index)
                {
                    call.arguments.push_str(&arguments);
                }
                Ok(())
            }
        }
    }

    async fn extend_run(&mut self, kind: RunKind, delta: &str) -> Result<(), ReceiverGone> {
        if self.run.as_ref().is_some_and(|run| run.kind != kind) {
            self.send_run().await?;
        }
        let run = self.run.get_or_insert_with(|| OpenRun {
            kind,
            text: String::new(),
            deadline: Instant::now() + BATCH_INTERVAL,
        });
        run.text.push_str(delta);
        Ok(())
    }

    async fn open_tool_call(
        &mut self,
        index: u64,
        id: Option<String>,
        name: Option<String>,
    ) -> Result<(), ReceiverGone> {
        self.send_run().await?;
        let id = id.unwrap_or_else(|| format!("call-{index}"));
        let tool_call = ToolCall::new(id.clone(), name.unwrap_or_default())
            .kind(ToolKind::Other)
            .status(ToolCallStatus::Pending);
        self.send_update(SessionUpdate::ToolCall(tool_call)).await?;
        self.tool_calls.push(OpenToolCall {
            index,
            id,
            arguments: String::new(),
        });
        Ok(())
    }

    async fn send_run(&mut self) -> Result<(), ReceiverGone> {
        if let Some(run) = &self.run {
            let chunk = ContentChunk::new(ContentBlock::from(run.text.clone()));
            let update = match run.kind {
                RunKind::Reasoning => SessionUpdate::AgentThoughtChunk(chunk),
                RunKind::Text => SessionUpdate::AgentMessageChunk(chunk),
            };
            self.send_update(update).await?;
        }
        self.run = None;
        Ok(())
    }

    async fn finish(&mut self) {
        let _ = self.send_run().await;
        for call in &self.tool_calls {
            let fields = ToolCallUpdateFields::new()
                .status(ToolCallStatus::Failed)
                .raw_input(Value::String(call.arguments.clone()));
            let update = ToolCallUpdate::new(call.id.clone(), fields);
            let _ = self
                .send_update(SessionUpdate::ToolCallUpdate(update))
                .await;
        }
    }

    async fn send_update(&self, update: SessionUpdate) -> Result<(), ReceiverGone> {
        self.events
            .send(TurnEvent::Update(Box::new(update)))
            .await
            .map_err(|_| ReceiverGone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output() -> (TurnOutput, mpsc::Receiver<TurnEvent>) {
        let (events, received) = mpsc::channel(16);
        (TurnOutput::new(events), received)
    }

    fn next_update(received: &mut mpsc::Receiver<TurnEvent>) -> Value {
        let Ok(TurnEvent::Update(update)) = received.try_recv() else {
            panic!("no update");
        };
        serde_json::to_value(update).unwrap()
    }

    #[tokio::test]
    async fn a_change_of_kind_sends_the_open_run_and_finish_sends_the_last() {
        let (mut output, mut received) = output();
        for event in [
            ProviderEvent::Reasoning("a".to_owned()),
            ProviderEvent::Reasoning("b".to_owned()),
            ProviderEvent::Text("c".to_owned()),
        ] {
            output.accept(event).await.unwrap();
        }
        output.finish().await;

        let thought = next_update(&mut received);
        assert_eq!(thought["sessionUpdate"], "agent_thought_chunk");
        assert_eq!(thought["content"]["text"], "ab");
        let message = next_update(&mut received);
        assert_eq!(message["sessionUpdate"], "agent_message_chunk");
        assert_eq!(message["content"]["text"], "c");
        assert!(received.try_recv().is_err());
    }

    #[tokio::test]
    async fn a_tool_call_flushes_the_run_goes_out_at_once_and_fails_at_the_finish() {
        let (mut output, mut received) = output();
        for event in [
            ProviderEvent::Text("t".to_owned()),
            ProviderEvent::ToolCallFragment {
                index: 3,
                id: None,
                name: Some("lookup".to_owned()),
                arguments: Some("{\"a\"".to_owned()),
            },
            ProviderEvent::ToolCallFragment {
                index: 3,
                id: None,
                name: None,
                arguments: Some(":1}".to_owned()),
            },
        ] {
            output.accept(event).await.unwrap();
        }

        assert_eq!(next_update(&mut received)["content"]["text"], "t");
        let started = next_update(&mut received);
        assert_eq!(started["sessionUpdate"], "tool_call");
        assert_eq!(started["toolCallId"], "call-3");
        assert_eq!(started["title"], "lookup");
        let tool_call: ToolCall = serde_json::from_value(started).unwrap();
        assert_eq!(tool_call.kind, ToolKind::Other);
        assert_eq!(tool_call.status, ToolCallStatus::Pending);
        assert!(received.try_recv().is_err());

        output.finish().await;
        let finished = next_update(&mut received);
        assert_eq!(finished["sessionUpdate"], "tool_call_update");
        assert_eq!(finished["toolCallId"], "call-3");
        assert_eq!(finished["status"], "failed");
        assert_eq!(finished["rawInput"], "{\"a\":1}");
    }
}
