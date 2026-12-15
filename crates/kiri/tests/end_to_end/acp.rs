use std::time::Duration;

use serde_json::json;

use crate::fake_endpoint::{FakeEndpoint, Part};
use crate::support::{
    AcpClient, TestHome, chunk_texts, error_of, text_prompt, tool_call_start, updates_until_answer,
};

#[test]
fn closing_stdin_ends_kiri_acp_and_its_request() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![Part::Text("first "), Part::Hold]);
    let mut client = home.acp_client(&endpoint.base_url);
    let session = client.new_session(1);

    client.request(2, "session/prompt", text_prompt(&session, "hello"));
    endpoint.wait_for_holding(1);
    client.end();

    endpoint.wait_for_closed_connections(1);
}

#[test]
fn protocol_misuse_gets_the_specified_answers() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![Part::Hold]);
    let mut client = home.acp_client(&endpoint.base_url);
    let session = client.new_session(1);

    let relative_cwd = client.call(
        2,
        "session/new",
        json!({"cwd": "relative/path", "mcpServers": []}),
    );
    assert_eq!(
        error_of(&relative_cwd),
        (-32602, "cwd must be an absolute path.")
    );

    let blank = client.call(3, "session/prompt", text_prompt(&session, " \n "));
    assert_eq!(error_of(&blank), (-32602, "The prompt is empty."));

    let image = client.call(
        4,
        "session/prompt",
        json!({"sessionId": session, "prompt": [
            {"type": "image", "data": "", "mimeType": "image/png"},
        ]}),
    );
    assert_eq!(
        error_of(&image),
        (
            -32602,
            "Kiri accepts only text and resource links in a prompt."
        )
    );

    let unknown_method = client.call(5, "session/unknown", json!({}));
    assert_eq!(unknown_method["error"]["code"], -32601);

    client.request(6, "session/prompt", text_prompt(&session, "hello"));
    endpoint.wait_for_holding(1);
    let during_a_turn = client.call(7, "session/prompt", text_prompt(&session, "again"));
    assert_eq!(
        error_of(&during_a_turn),
        (-32602, "A turn is already running in this session.")
    );

    let mut other = home.acp_client(&endpoint.base_url);
    let foreign = other.call(1, "session/prompt", text_prompt(&session, "hello"));
    assert_eq!(
        error_of(&foreign),
        (-32002, format!("Unknown session: {session}.").as_str())
    );

    drop_after_an_oversized_line(other);
    let still_up = client.call(8, "session/unknown", json!({}));
    assert_eq!(still_up["error"]["code"], -32601);

    client.end();
}

fn drop_after_an_oversized_line(mut client: AcpClient) {
    let _ = client.write(&vec![b'x'; 16 * 1024 * 1024 + 1]);
    assert_eq!(client.read(), None);
}

#[test]
fn a_resource_link_reaches_the_endpoint_as_its_uri() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![Part::Text("reply")]);
    let mut client = home.acp_client(&endpoint.base_url);
    let session = client.new_session(1);

    let answer = client.call(
        2,
        "session/prompt",
        json!({"sessionId": session, "prompt": [
            {"type": "text", "text": "Read this"},
            {"type": "resource_link", "name": "notes", "uri": "file:///tmp/notes.md"},
        ]}),
    );

    assert_eq!(answer["result"]["stopReason"], "end_turn");
    assert_eq!(
        endpoint.body(0)["messages"],
        json!([{"role": "user", "content": "Read this\nfile:///tmp/notes.md"}])
    );
    client.end();
}

#[test]
fn both_reasoning_fields_arrive_as_thought_chunks() {
    for field in ["reasoning_content", "reasoning"] {
        let home = TestHome::new();
        let endpoint = FakeEndpoint::answering(vec![
            Part::Delta(json!({ field: "thought" })),
            Part::Text("reply"),
        ]);
        let mut client = home.acp_client(&endpoint.base_url);
        let session = client.new_session(1);

        client.request(2, "session/prompt", text_prompt(&session, "hello"));
        let (updates, _) = updates_until_answer(&mut client, 2);

        assert_eq!(
            chunk_texts(&updates, "agent_thought_chunk"),
            ["thought"],
            "{field}"
        );
        assert_eq!(
            chunk_texts(&updates, "agent_message_chunk"),
            ["reply"],
            "{field}"
        );
        client.end();
    }
}

#[test]
fn batching_reduces_the_events_and_keeps_the_text() {
    let home = TestHome::new();
    let mut script = Vec::new();
    let mut expected = String::new();
    for number in 0..1000 {
        let text = number.to_string();
        expected.push_str(&text);
        script.push(Part::Delta(json!({"content": text})));
        script.push(Part::UntilElapsed(Duration::from_millis(number)));
    }
    let endpoint = FakeEndpoint::answering(script);
    let mut client = home.acp_client(&endpoint.base_url);
    let session = client.new_session(1);

    client.request(2, "session/prompt", text_prompt(&session, "hello"));
    let (updates, _) = updates_until_answer(&mut client, 2);

    let chunks = chunk_texts(&updates, "agent_message_chunk");
    assert!(chunks.len() < 500, "{} events", chunks.len());
    assert_eq!(chunks.concat(), expected);
    client.end();
}

#[test]
fn a_cancel_sends_the_open_text_and_fails_the_open_tool_call_before_the_answer() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![
        tool_call_start("call_a", "lookup", "{}"),
        Part::Text("partial"),
        Part::Hold,
    ]);
    let mut client = home.acp_client(&endpoint.base_url);
    let session = client.new_session(1);

    client.request(2, "session/prompt", text_prompt(&session, "hello"));
    endpoint.wait_for_holding(1);
    client.send(json!({
        "jsonrpc": "2.0",
        "method": "session/cancel",
        "params": {"sessionId": session},
    }));
    let (updates, answer) = updates_until_answer(&mut client, 2);

    assert_eq!(answer["result"]["stopReason"], "cancelled");
    assert_eq!(chunk_texts(&updates, "agent_message_chunk"), ["partial"]);
    let last = updates.last().unwrap();
    assert_eq!(last["sessionUpdate"], "tool_call_update");
    assert_eq!(last["toolCallId"], "call_a");
    assert_eq!(last["status"], "failed");
    assert_eq!(last["rawInput"], "{}");

    client.end();
}

#[test]
fn a_broken_stream_sends_the_open_text_and_fails_the_open_tool_call_before_the_error() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![
        tool_call_start("call_a", "lookup", "{}"),
        Part::Text("partial"),
        Part::BreakStream,
    ]);
    let mut client = home.acp_client(&endpoint.base_url);
    let session = client.new_session(1);

    client.request(2, "session/prompt", text_prompt(&session, "hello"));
    let (updates, answer) = updates_until_answer(&mut client, 2);

    assert_eq!(
        error_of(&answer),
        (
            -32603,
            "The endpoint closed the stream before the turn finished."
        )
    );
    assert_eq!(chunk_texts(&updates, "agent_message_chunk"), ["partial"]);
    let last = updates.last().unwrap();
    assert_eq!(last["sessionUpdate"], "tool_call_update");
    assert_eq!(last["status"], "failed");

    client.end();
}

#[test]
fn a_cancel_closes_the_request_and_leaves_the_conversation_unchanged() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![Part::Hold, Part::Text("reply")]);
    let mut client = home.acp_client(&endpoint.base_url);
    let session = client.new_session(1);

    client.request(
        2,
        "session/prompt",
        text_prompt(&session, "cancelled prompt"),
    );
    endpoint.wait_for_holding(1);
    client.send(json!({
        "jsonrpc": "2.0",
        "method": "session/cancel",
        "params": {"sessionId": session},
    }));

    endpoint.wait_for_closed_connections(1);
    assert_eq!(
        client.read_answer_to(2)["result"]["stopReason"],
        "cancelled"
    );

    client.request(3, "session/prompt", text_prompt(&session, "next prompt"));
    endpoint.wait_for_holding(2);
    assert_eq!(
        endpoint.body(1)["messages"],
        json!([{"role": "user", "content": "next prompt"}])
    );
    endpoint.release();
    assert_eq!(client.read_answer_to(3)["result"]["stopReason"], "end_turn");

    client.end();
}
