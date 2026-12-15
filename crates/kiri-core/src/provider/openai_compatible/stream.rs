//! A streamed reply: SSE events read as provider events, and how the reply ended.

use std::collections::VecDeque;

use eventsource_stream::{Event, EventStreamError, Eventsource};
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use reqwest::Response;
use serde_json::Value;

use super::{clean, error_text};
use crate::provider::{ProviderError, ProviderEvent, ReplyEnd};

const DONE: &str = "[DONE]";

/// A reply being streamed.
pub(crate) struct Reply {
    events: BoxStream<'static, Result<Event, EventStreamError<reqwest::Error>>>,
    pending: VecDeque<ProviderEvent>,
    end: Option<ReplyEnd>,
    api_key: String,
    idle_seconds: u64,
}

impl Reply {
    /// A reply read from a successful response's body.
    pub(super) fn new(response: Response, api_key: String, idle_seconds: u64) -> Self {
        Self {
            events: response.bytes_stream().eventsource().boxed(),
            pending: VecDeque::new(),
            end: None,
            api_key,
            idle_seconds,
        }
    }

    /// The reply's next event, or `None` once it ended.
    pub(crate) async fn next_event(&mut self) -> Result<Option<ProviderEvent>, ProviderError> {
        loop {
            if let Some(event) = self.pending.pop_front() {
                return Ok(Some(event));
            }
            if self.end.is_some() {
                return Ok(None);
            }
            let event = match self.events.next().await {
                Some(Ok(event)) => event,
                Some(Err(EventStreamError::Transport(cause))) if cause.is_timeout() => {
                    return Err(ProviderError::Silent(self.idle_seconds));
                }
                Some(Err(EventStreamError::Transport(_))) | None => {
                    return Err(ProviderError::StreamClosed);
                }
                Some(Err(cause)) => {
                    return Err(ProviderError::UnreadableChunk(clean(
                        &cause.to_string(),
                        &self.api_key,
                    )));
                }
            };
            let (events, end) = read_chunk(&event.data, &self.api_key)?;
            self.end = end;
            self.pending.extend(events);
        }
    }

    /// How the reply ended, once `next_event` returned `None`.
    pub(crate) fn end(&self) -> ReplyEnd {
        self.end.unwrap_or(ReplyEnd::Complete)
    }
}

fn read_chunk(
    data: &str,
    api_key: &str,
) -> Result<(Vec<ProviderEvent>, Option<ReplyEnd>), ProviderError> {
    if data == DONE {
        return Ok((Vec::new(), Some(ReplyEnd::Complete)));
    }
    let chunk: Value = serde_json::from_str(data)
        .map_err(|cause| ProviderError::UnreadableChunk(clean(&cause.to_string(), api_key)))?;
    if let Some(error) = chunk.get("error").filter(|error| !error.is_null()) {
        return Err(ProviderError::StreamFailed(clean(
            &error_text(error),
            api_key,
        )));
    }
    let Some(choice) = chunk.pointer("/choices/0") else {
        return Ok((Vec::new(), None));
    };
    let delta = &choice["delta"];
    let mut events = Vec::new();
    if let Some(reasoning) =
        non_empty_text(&delta["reasoning_content"]).or_else(|| non_empty_text(&delta["reasoning"]))
    {
        events.push(ProviderEvent::Reasoning(reasoning));
    }
    if let Some(text) = non_empty_text(&delta["content"]) {
        events.push(ProviderEvent::Text(text));
    }
    let tool_calls = delta["tool_calls"].as_array().into_iter().flatten();
    for (position, tool_call) in tool_calls.enumerate() {
        events.push(ProviderEvent::ToolCallFragment {
            index: tool_call["index"].as_u64().unwrap_or(position as u64),
            id: non_empty_text(&tool_call["id"]),
            name: non_empty_text(&tool_call["function"]["name"]),
            arguments: non_empty_text(&tool_call["function"]["arguments"]),
        });
    }
    let end = choice
        .get("finish_reason")
        .and_then(Value::as_str)
        .map(|reason| match reason {
            "length" => ReplyEnd::OutputLimit,
            "content_filter" => ReplyEnd::Refused,
            _ => ReplyEnd::Complete,
        });
    Ok((events, end))
}

fn non_empty_text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> ProviderEvent {
        ProviderEvent::Text(text.to_owned())
    }

    fn reasoning(text: &str) -> ProviderEvent {
        ProviderEvent::Reasoning(text.to_owned())
    }

    #[test]
    fn a_chunk_gives_its_events_and_how_the_stream_ended() {
        let cases = [
            (
                r#"{"choices":[{"delta":{"content":"hi"},"finish_reason":null}]}"#,
                vec![text("hi")],
                None,
            ),
            (
                r#"{"choices":[{"delta":{"content":"end"},"finish_reason":"stop"}]}"#,
                vec![text("end")],
                Some(ReplyEnd::Complete),
            ),
            (
                r#"{"choices":[{"delta":{},"finish_reason":"length"}]}"#,
                vec![],
                Some(ReplyEnd::OutputLimit),
            ),
            (
                r#"{"choices":[{"delta":{},"finish_reason":"content_filter"}]}"#,
                vec![],
                Some(ReplyEnd::Refused),
            ),
            (
                r#"{"choices":[{"delta":{},"finish_reason":"something_new"}]}"#,
                vec![],
                Some(ReplyEnd::Complete),
            ),
            (r#"{"choices":[],"usage":{}}"#, vec![], None),
            ("[DONE]", vec![], Some(ReplyEnd::Complete)),
            (
                r#"{"choices":[{"delta":{"reasoning_content":"a"}}]}"#,
                vec![reasoning("a")],
                None,
            ),
            (
                r#"{"choices":[{"delta":{"reasoning":"b"}}]}"#,
                vec![reasoning("b")],
                None,
            ),
            (
                r#"{"choices":[{"delta":{"reasoning_content":null,"reasoning":"c"}}]}"#,
                vec![reasoning("c")],
                None,
            ),
            (
                r#"{"choices":[{"delta":{"reasoning_content":"","reasoning":"d"}}]}"#,
                vec![reasoning("d")],
                None,
            ),
            (
                r#"{"choices":[{"delta":{"reasoning_content":"e","reasoning":"f"}}]}"#,
                vec![reasoning("e")],
                None,
            ),
        ];
        for (data, events, end) in cases {
            let (read_events, read_end) = read_chunk(data, "key").unwrap();
            assert_eq!(read_events, events, "{data}");
            assert_eq!(read_end, end, "{data}");
        }
    }

    #[test]
    fn a_chunk_with_every_part_gives_reasoning_then_text_then_tool_calls() {
        let data = r#"{"choices":[{"delta":{
            "tool_calls":[
                {"id":"x","function":{"name":"first","arguments":"{"}},
                {"index":7,"function":{"arguments":"}"}}
            ],
            "content":"t",
            "reasoning":"r"
        },"finish_reason":"tool_calls"}]}"#;
        let (events, end) = read_chunk(data, "key").unwrap();
        assert_eq!(
            events,
            vec![
                reasoning("r"),
                text("t"),
                ProviderEvent::ToolCallFragment {
                    index: 0,
                    id: Some("x".to_owned()),
                    name: Some("first".to_owned()),
                    arguments: Some("{".to_owned()),
                },
                ProviderEvent::ToolCallFragment {
                    index: 7,
                    id: None,
                    name: None,
                    arguments: Some("}".to_owned()),
                },
            ]
        );
        assert_eq!(end, Some(ReplyEnd::Complete));
    }

    #[test]
    fn a_chunk_that_is_not_json_is_an_error() {
        assert!(matches!(
            read_chunk("{oops", "key"),
            Err(ProviderError::UnreadableChunk(_))
        ));
    }

    #[test]
    fn an_error_in_a_chunk_is_masked_and_wins_over_its_choices() {
        let data = r#"{"choices":[{"delta":{"content":"x"}}],"error":{"message":"bad key"}}"#;
        assert_eq!(
            read_chunk(data, "key"),
            Err(ProviderError::StreamFailed("bad ***".to_owned()))
        );
        assert!(read_chunk(r#"{"choices":[],"error":null}"#, "key").is_ok());
    }
}
