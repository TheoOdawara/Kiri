use std::time::Duration;

use serde_json::json;

use crate::fake_endpoint::{FakeEndpoint, Part};
use crate::support::{LineClient, TestHome};

fn stderr_of_one_prompt(base_url: &str) -> String {
    let home = TestHome::new();
    let mut client = LineClient::start(home.kiri_on(base_url, &[]));
    client.read_until("> ");
    client.send_line("hello");
    client.read_until("> ");
    let (code, stderr) = client.finish();
    assert_eq!(code, Some(0));
    stderr
}

#[test]
fn an_endpoint_refusal_prints_its_message_and_returns_to_the_prompt() {
    let cases = [
        (
            401,
            "ignored",
            "The endpoint rejected the API key (HTTP 401).",
        ),
        (
            403,
            "ignored",
            "The endpoint rejected the API key (HTTP 403).",
        ),
        (
            429,
            "slow down",
            "The endpoint is limiting requests (HTTP 429): slow down",
        ),
        (302, "", "The endpoint rejected the request (HTTP 302): "),
        (
            503,
            "overloaded",
            "The endpoint failed (HTTP 503): overloaded",
        ),
        (
            400,
            r#"{"error":{"message":"unknown parameter"}}"#,
            "The endpoint rejected the request (HTTP 400): unknown parameter",
        ),
    ];
    for (status, body, message) in cases {
        let endpoint = FakeEndpoint::refusing(status, body);
        assert_eq!(
            stderr_of_one_prompt(&endpoint.base_url),
            format!("error: {message}\n")
        );
    }
}

#[test]
fn a_refused_prompt_stays_out_of_the_next_request() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::refusing(400, "unknown parameter");
    let mut client = LineClient::start(home.kiri_on(&endpoint.base_url, &[]));
    client.read_until("> ");

    client.send_line("first prompt");
    client.read_until("> ");
    client.send_line("second prompt");
    client.read_until("> ");

    assert_eq!(
        endpoint.body(1)["messages"],
        json!([{"role": "user", "content": "second prompt"}])
    );
    client.end();
}

#[test]
fn a_closed_port_prints_the_cause_and_kiri_stays_up() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base_url = format!("http://{}/v1", listener.local_addr().unwrap());
    drop(listener);
    let home = TestHome::new();
    let mut client = LineClient::start(home.kiri_on(&base_url, &[]));
    client.read_until("> ");

    client.send_line("first");
    client.read_until("> ");
    client.send_line("second");
    client.read_until("> ");

    let (code, stderr) = client.finish();
    assert_eq!(code, Some(0));
    let start = format!("error: Could not reach {base_url}: ");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 2, "{stderr}");
    for line in lines {
        let cause = line
            .strip_prefix(&start)
            .unwrap_or_else(|| panic!("{line}"));
        assert!(!cause.is_empty());
        assert!(!cause.contains("error sending request"), "{cause}");
    }
}

#[test]
fn a_broken_stream_prints_what_broke_it() {
    let cases: [(Part, &str); 3] = [
        (
            Part::BreakStream,
            "error: The endpoint closed the stream before the turn finished.\n",
        ),
        (
            Part::Event(r#"{"error":{"message":"overloaded"}}"#),
            "error: The endpoint failed during the stream: overloaded\n",
        ),
        (
            Part::Event("{oops"),
            "error: The endpoint sent a chunk Kiri cannot read: ",
        ),
    ];
    for (part, message) in cases {
        let endpoint = FakeEndpoint::answering(vec![part]);
        let stderr = stderr_of_one_prompt(&endpoint.base_url);
        assert!(stderr.starts_with(message), "{stderr}");
        assert_eq!(stderr.lines().count(), 1, "{stderr}");
    }
}

#[test]
fn the_output_limit_keeps_the_partial_reply_and_a_refusal_keeps_nothing() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![
        Part::Text("partial"),
        Part::Event(r#"{"choices":[{"delta":{},"finish_reason":"length"}]}"#),
        Part::BreakStream,
    ]);
    let mut client = LineClient::start(home.kiri_on(&endpoint.base_url, &[]));
    client.read_until("> ");
    client.send_line("first");
    client.read_until("partial\nThe model reached its output limit.\n> ");
    client.send_line("second");
    client.read_until("> ");
    assert_eq!(
        endpoint.body(1)["messages"],
        json!([
            {"role": "user", "content": "first"},
            {"role": "assistant", "content": "partial"},
            {"role": "user", "content": "second"},
        ])
    );
    client.end();
    drop(home);

    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![
        Part::Text("partial"),
        Part::Event(r#"{"choices":[{"delta":{},"finish_reason":"content_filter"}]}"#),
        Part::BreakStream,
    ]);
    let mut client = LineClient::start(home.kiri_on(&endpoint.base_url, &[]));
    client.read_until("> ");
    client.send_line("first");
    client.read_until("partial\nThe model refused to answer.\n> ");
    client.send_line("second");
    client.read_until("> ");
    assert_eq!(
        endpoint.body(1)["messages"],
        json!([{"role": "user", "content": "second"}])
    );
    client.end();
}

#[test]
fn the_key_is_masked_and_the_log_holds_no_content() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![
        Part::Delta(json!({"reasoning_content": "reasoning-marker"})),
        Part::Text("reply-marker"),
        Part::Event(r#"{"error":{"message":"bad key test-key"}}"#),
    ]);
    let mut command = home.kiri_on(&endpoint.base_url, &[]);
    command.env("KIRI_REQUEST_PARAMS", r#"{"note":"params-marker"}"#);
    let mut client = LineClient::start(command);
    client.read_until("> ");
    client.send_line("prompt-marker");
    client.read_until("> ");
    let (_, stderr) = client.finish();
    assert_eq!(
        stderr,
        "error: The endpoint failed during the stream: bad key ***\n"
    );
    let log = home.log();
    assert!(log.contains("a turn failed"), "{log}");
    for secret in [
        "test-key",
        "prompt-marker",
        "reply-marker",
        "reasoning-marker",
        "params-marker",
    ] {
        assert!(!log.contains(secret), "{secret} in {log}");
    }
    drop(home);

    let home = TestHome::new();
    let endpoint = FakeEndpoint::refusing(500, "bad key test-key");
    let mut client = LineClient::start(home.kiri_on(&endpoint.base_url, &[]));
    client.read_until("> ");
    client.send_line("hello");
    client.read_until("> ");
    let (_, stderr) = client.finish();
    assert_eq!(
        stderr,
        "error: The endpoint failed (HTTP 500): bad key ***\n"
    );
    assert!(home.log().contains("\"status\":500"), "{}", home.log());
    assert!(!home.log().contains("test-key"));
}

#[test]
#[ignore = "waits 60 seconds on the real clock; run by hand"]
fn real_clock_an_idle_endpoint_fails_after_sixty_seconds() {
    let home = TestHome::new();
    let endpoint = FakeEndpoint::answering(vec![Part::Hold]);
    let mut client = LineClient::start(home.kiri_on(&endpoint.base_url, &[]));
    client.read_until("> ");
    client.send_line("hello");
    client.read_until_within("> ", Duration::from_secs(70));
    assert_eq!(
        client.finish(),
        (
            Some(0),
            "error: The endpoint sent nothing for 60 seconds.\n".to_owned()
        )
    );
}

#[test]
#[ignore = "waits about 100 seconds on the real clock; run by hand"]
fn real_clock_keep_alive_comments_hold_a_turn_past_the_idle_timeout() {
    let home = TestHome::new();
    let mut script = Vec::new();
    for _ in 0..5 {
        script.extend([Part::Comment, Part::Wait(Duration::from_secs(20))]);
    }
    script.push(Part::Text("reply"));
    let endpoint = FakeEndpoint::answering(script);
    let mut client = LineClient::start(home.kiri_on(&endpoint.base_url, &[]));
    client.read_until("> ");
    client.send_line("hello");
    client.read_until_within("reply\n> ", Duration::from_secs(120));
    client.end();
}
