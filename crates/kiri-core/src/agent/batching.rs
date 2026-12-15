//! A turn's output: provider events gathered into batches of about 10 ms and sent as session updates.

use std::time::Duration;

use agent_client_protocol_schema::v1::{
    ContentBlock, ContentChunk, SessionUpdate, ToolCall, ToolCallStatus, ToolCallUpdate,
    ToolCallUpdateFields, ToolKind,
};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::provider::ProviderEvent;
use crate::session::{Message, Role, TurnEvent};

const BATCH_INTERVAL: Duration = Duration::from_millis(10);

/// The turn's client stopped listening.
#[derive(Debug)]
pub(super) struct ReceiverGone;

#[derive(Clone, Copy, PartialEq)]
enum RunKind {
    Reasoning,
    Text,
}

/// Consecutive deltas of one kind, held until the batch interval ends or the kind changes.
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

/// What a turn has sent so far, and the batch it still holds.
pub(super) struct TurnOutput {
    events: mpsc::Sender<TurnEvent>,
    run: Option<OpenRun>,
    tool_calls: Vec<OpenToolCall>,
    text: String,
    reasoning: String,
}

impl TurnOutput {
    pub(super) fn new(events: mpsc::Sender<TurnEvent>) -> Self {
        Self {
            events,
            run: None,
            tool_calls: Vec::new(),
            text: String::new(),
            reasoning: String::new(),
        }
    }

    /// When the held batch must go out, if one is held.
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.run.as_ref().map(|run| run.deadline)
    }

    /// Adds a provider event, sending what it closes.
    pub(super) async fn accept(&mut self, event: ProviderEvent) -> Result<(), ReceiverGone> {
        match event {
            ProviderEvent::Reasoning(delta) => {
                self.extend_run(RunKind::Reasoning, &delta).await?;
                self.reasoning.push_str(&delta);
            }
            ProviderEvent::Text(delta) => {
                self.extend_run(RunKind::Text, &delta).await?;
                self.text.push_str(&delta);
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
            }
        }
        Ok(())
    }

    /// Sends the held batch, if there is one.
    // The batch is cleared only after its send returns: `run_turn`'s `select!` can drop this future
    // mid-send, and `finish` then sends what is still held.
    pub(super) async fn flush(&mut self) -> Result<(), ReceiverGone> {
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

    /// Sends what is still held and fails every tool call, which Kiri cannot run yet.
    pub(super) async fn finish(&mut self) {
        let _ = self.flush().await;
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

    /// The assistant's message for the conversation, unless the reply had no text.
    pub(super) fn into_message(self) -> Option<Message> {
        (!self.text.trim().is_empty()).then(|| Message {
            role: Role::Assistant,
            text: self.text,
            reasoning: (!self.reasoning.is_empty()).then_some(self.reasoning),
        })
    }

    async fn extend_run(&mut self, kind: RunKind, delta: &str) -> Result<(), ReceiverGone> {
        if self.run.as_ref().is_some_and(|run| run.kind != kind) {
            self.flush().await?;
        }
        let run = self.run.get_or_insert_with(|| OpenRun {
            kind,
            text: String::new(),
            deadline: Instant::now() + BATCH_INTERVAL,
        });
        run.text.push_str(delta);
        Ok(())
    }

    // A tool call is recorded only after its own send returns, for the same reason as `flush`.
    async fn open_tool_call(
        &mut self,
        index: u64,
        id: Option<String>,
        name: Option<String>,
    ) -> Result<(), ReceiverGone> {
        self.flush().await?;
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
