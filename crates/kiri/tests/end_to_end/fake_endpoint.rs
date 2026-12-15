use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::support::wait_until;

#[derive(Clone)]
pub(crate) enum Part {
    Text(&'static str),
    Delta(Value),
    Event(&'static str),
    Comment,
    Refuse(u16, &'static str),
    Wait(Duration),
    UntilElapsed(Duration),
    Hold,
    BreakStream,
}

pub(crate) const FINISHED: [&str; 2] = [
    r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
    "[DONE]",
];

#[derive(Default)]
struct State {
    request_lines: Vec<String>,
    authorizations: Vec<String>,
    bodies: Vec<Value>,
    releases: usize,
    holding: usize,
    closed: usize,
}

pub(crate) struct FakeEndpoint {
    pub(crate) base_url: String,
    state: Arc<Mutex<State>>,
}

impl FakeEndpoint {
    pub(crate) fn answering(script: Vec<Part>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}/v1", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(State::default()));
        let shared = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let state = Arc::clone(&shared);
                let script = script.clone();
                std::thread::spawn(move || answer(stream, &script, &state));
            }
        });
        Self { base_url, state }
    }

    pub(crate) fn refusing(status: u16, body: &'static str) -> Self {
        Self::answering(vec![Part::Refuse(status, body)])
    }

    pub(crate) fn body(&self, request: usize) -> Value {
        wait_until(|| self.state.lock().unwrap().bodies.len() > request);
        self.state.lock().unwrap().bodies[request].clone()
    }

    pub(crate) fn request_count(&self) -> usize {
        self.state.lock().unwrap().bodies.len()
    }

    pub(crate) fn request_line(&self, request: usize) -> String {
        self.body(request);
        self.state.lock().unwrap().request_lines[request].clone()
    }

    pub(crate) fn authorization(&self, request: usize) -> String {
        self.body(request);
        self.state.lock().unwrap().authorizations[request].clone()
    }

    pub(crate) fn wait_for_holding(&self, requests: usize) {
        wait_until(|| self.state.lock().unwrap().holding >= requests);
    }

    pub(crate) fn release(&self) {
        self.state.lock().unwrap().releases += 1;
    }

    pub(crate) fn wait_for_closed_connections(&self, requests: usize) {
        wait_until(|| self.state.lock().unwrap().closed >= requests);
    }
}

fn answer(stream: TcpStream, script: &[Part], state: &Mutex<State>) {
    let mut writer = stream.try_clone().unwrap();
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    reader.read_line(&mut request_line).unwrap();
    let mut content_length = 0;
    let mut authorization = String::new();
    loop {
        let mut header = String::new();
        reader.read_line(&mut header).unwrap();
        if header.trim().is_empty() {
            break;
        }
        let Some((name, value)) = header.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("content-length") {
            content_length = value.trim().parse().unwrap();
        } else if name.eq_ignore_ascii_case("authorization") {
            authorization = value.trim().to_owned();
        }
    }
    let mut body = vec![0; content_length];
    reader.read_exact(&mut body).unwrap();
    {
        let mut locked = state.lock().unwrap();
        locked.request_lines.push(request_line.trim().to_owned());
        locked.authorizations.push(authorization);
        locked.bodies.push(serde_json::from_slice(&body).unwrap());
    }

    if let [Part::Refuse(status, body)] = script {
        let response = format!(
            "HTTP/1.1 {status} Refused\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = writer.write_all(response.as_bytes());
        return;
    }

    writer
        .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
        )
        .unwrap();
    let started = Instant::now();
    for part in script {
        match part {
            Part::Text(text) => {
                if write_delta(&mut writer, &json!({"content": text})).is_err() {
                    break;
                }
            }
            Part::Delta(delta) => {
                if write_delta(&mut writer, delta).is_err() {
                    break;
                }
            }
            Part::Event(data) => {
                if write_event(&mut writer, data).is_err() {
                    break;
                }
            }
            Part::Comment => {
                if writer.write_all(b": keep-alive\n\n").is_err() {
                    break;
                }
            }
            Part::Refuse(..) => unreachable!("a refusal is the whole script"),
            Part::Wait(duration) => std::thread::sleep(*duration),
            Part::UntilElapsed(elapsed) => {
                std::thread::sleep(elapsed.saturating_sub(started.elapsed()));
            }
            Part::BreakStream => return,
            Part::Hold => {
                if !hold(&reader, state) {
                    state.lock().unwrap().closed += 1;
                    return;
                }
            }
        }
    }
    for event in FINISHED {
        let _ = write_event(&mut writer, event);
    }
}

fn write_delta(writer: &mut TcpStream, delta: &Value) -> std::io::Result<()> {
    let chunk = json!({"choices": [{"delta": delta, "finish_reason": null}]});
    write_event(writer, &chunk.to_string())
}

fn write_event(writer: &mut TcpStream, data: &str) -> std::io::Result<()> {
    writer.write_all(format!("data: {data}\n\n").as_bytes())?;
    writer.flush()
}

fn hold(reader: &BufReader<TcpStream>, state: &Mutex<State>) -> bool {
    let seen_releases = {
        let mut locked = state.lock().unwrap();
        locked.holding += 1;
        locked.releases
    };
    let stream = reader.get_ref();
    stream
        .set_read_timeout(Some(Duration::from_millis(10)))
        .unwrap();
    loop {
        if state.lock().unwrap().releases > seen_releases {
            return true;
        }
        match stream.peek(&mut [0]) {
            Err(cause) if matches!(cause.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            _ => return false,
        }
    }
}
