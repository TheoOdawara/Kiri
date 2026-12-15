use serde_json::json;

use crate::fake_endpoint::{FakeEndpoint, Part};
use crate::support::{LineClient, NO_TOOLS_YET, TestHome, tool_call_arguments, tool_call_start};

#[test]
fn a_prompt_streams_the_reply_in_pieces() {
    let home = TestHome::new();
    let endpoint =
        FakeEndpoint::answering(vec![Part::Text("first "), Part::Hold, Part::Text("second")]);
    let mut client = LineClient::start(home.kiri_on(&endpoint.base_url, &[]));

    client.read_until("> ");
    client.send_line("hello");
    client.read_until("first ");
    endpoint.wait_for_holding(1);
    endpoint.release();
    client.read_until("second\n> ");

    assert_eq!(
        endpoint.request_line(0),
        "POST /v1/chat/completions HTTP/1.1"
    );
    assert_eq!(endpoint.authorization(0), "Bearer test-key");
    assert_eq!(
        endpoint.body(0),
        json!({
            "model": "test-model",
            "messages": [{"role": "user", "content": "hello"}],
            "stream": true,
        })
    );
    client.end();
}

#[test]
fn a_later_prompt_carries_the_conversation() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![Part::Text("reply")]);
    let mut client = LineClient::start(home.kiri_on(&endpoint.base_url, &[]));
    client.read_until("> ");

    client.send_line("first prompt");
    client.read_until("reply\n> ");
    client.send_line("second prompt");
    client.read_until("reply\n> ");

    assert_eq!(
        endpoint.body(1)["messages"],
        json!([
            {"role": "user", "content": "first prompt"},
            {"role": "assistant", "content": "reply"},
            {"role": "user", "content": "second prompt"},
        ])
    );
    client.end();
}

#[test]
fn reasoning_text_and_a_tool_call_show_in_arrival_order_before_the_turn_ends() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![
        Part::Delta(json!({"reasoning_content": "thinking"})),
        Part::Hold,
        Part::Text("answer"),
        Part::Hold,
        tool_call_start("call_a", "lookup", ""),
        Part::Hold,
    ]);
    let mut client = LineClient::start(home.kiri_on(&endpoint.base_url, &[]));

    client.read_until("> ");
    client.send_line("hello");
    assert_eq!(client.read_until("thinking"), "[reasoning] thinking");
    endpoint.wait_for_holding(1);
    endpoint.release();
    assert_eq!(client.read_until("answer"), "\nanswer");
    endpoint.wait_for_holding(2);
    endpoint.release();
    assert_eq!(
        client.read_until("[tool call] lookup\n"),
        "\n[tool call] lookup\n"
    );
    endpoint.wait_for_holding(3);
    endpoint.release();
    assert_eq!(
        client.read_until("> "),
        format!("[tool call] lookup\n{NO_TOOLS_YET}> ")
    );

    client.end();
}

#[test]
fn a_tool_call_in_fragments_shows_joined_and_stays_out_of_the_history() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![
        Part::Text("before"),
        tool_call_start("call_a", "lookup", "{\"pa"),
        tool_call_arguments("th\":\"a\"}"),
    ]);
    let mut client = LineClient::start(home.kiri_on(&endpoint.base_url, &[]));

    client.read_until("> ");
    client.send_line("first");
    assert_eq!(
        client.read_until(NO_TOOLS_YET),
        format!(
            "before\n[tool call] lookup\n[tool call] lookup {{\"path\":\"a\"}}\n{NO_TOOLS_YET}"
        )
    );
    client.read_until("> ");
    client.send_line("next");
    assert_eq!(
        endpoint.body(1)["messages"],
        json!([
            {"role": "user", "content": "first"},
            {"role": "assistant", "content": "before"},
            {"role": "user", "content": "next"},
        ])
    );
    client.read_until(NO_TOOLS_YET);

    client.end();
}

#[test]
fn a_reply_with_no_text_adds_nothing_to_the_conversation() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![
        Part::Delta(json!({"reasoning": "thought"})),
        tool_call_start("call_a", "lookup", "{}"),
    ]);
    let mut client = LineClient::start(home.kiri_on(&endpoint.base_url, &[]));

    client.read_until("> ");
    client.send_line("first");
    client.read_until(NO_TOOLS_YET);
    client.read_until("> ");
    client.send_line("next");
    assert_eq!(
        endpoint.body(1)["messages"],
        json!([{"role": "user", "content": "next"}])
    );
    client.read_until(NO_TOOLS_YET);

    client.end();
}
