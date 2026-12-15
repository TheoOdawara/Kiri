use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::fake_endpoint::Part;

pub(crate) const NO_TOOLS_YET: &str = "Kiri has no tools yet, so this call did not run.\n";

static NEXT_HOME: AtomicU32 = AtomicU32::new(0);
const READ_TIMEOUT: Duration = Duration::from_secs(10);

const KIRI_VARIABLES: [&str; 6] = [
    "KIRI_BASE_URL",
    "KIRI_API_KEY",
    "KIRI_MODEL",
    "KIRI_REASONING_EFFORT",
    "KIRI_THINKING",
    "KIRI_REQUEST_PARAMS",
];

pub(crate) struct TestHome {
    pub(crate) path: PathBuf,
}

impl TestHome {
    pub(crate) fn new() -> Self {
        let unique = NEXT_HOME.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("k-{}-{unique}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }

    pub(crate) fn kiri(&self, arguments: &[&str]) -> Command {
        self.kiri_on("http://127.0.0.1:1", arguments)
    }

    pub(crate) fn kiri_on(&self, base_url: &str, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_kiri"));
        for variable in KIRI_VARIABLES {
            command.env_remove(variable);
        }
        command
            .args(arguments)
            .env("HOME", &self.path)
            .env("USERPROFILE", &self.path)
            .env("NO_PROXY", "*")
            .env("KIRI_BASE_URL", base_url)
            .env("KIRI_API_KEY", "test-key")
            .env("KIRI_MODEL", "test-model")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    pub(crate) fn kiri_dir(&self) -> PathBuf {
        self.path.join(".kiri")
    }

    pub(crate) fn log_path(&self) -> PathBuf {
        self.kiri_dir().join("logs").join("kiri.jsonl")
    }

    pub(crate) fn log(&self) -> String {
        fs::read_to_string(self.log_path()).unwrap_or_default()
    }

    pub(crate) fn acp_client(&self, base_url: &str) -> AcpClient {
        AcpClient::start(self.kiri_on(base_url, &["acp"]))
    }
}

impl Drop for TestHome {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub(crate) fn wait_until(condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "condition not met in 10 seconds");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub(crate) struct AcpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
}

impl AcpClient {
    pub(crate) fn start(mut command: Command) -> Self {
        let mut child = command.spawn().unwrap();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (lines, received) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if lines.send(line).is_err() {
                    return;
                }
            }
        });
        let mut client = Self {
            child,
            stdin,
            lines: received,
        };
        let answer = client.call(0, "initialize", json!({"protocolVersion": 1}));
        assert_eq!(answer["result"]["protocolVersion"], 1);
        client
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.stdin.as_mut().unwrap().write_all(bytes)
    }

    pub(crate) fn send(&mut self, message: Value) {
        let mut line = serde_json::to_vec(&message).unwrap();
        line.push(b'\n');
        self.write(&line).unwrap();
    }

    pub(crate) fn request(&mut self, id: i64, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
    }

    pub(crate) fn read(&mut self) -> Option<Value> {
        let line = self.lines.recv_timeout(READ_TIMEOUT).ok()?;
        Some(serde_json::from_str(&line).unwrap())
    }

    pub(crate) fn read_answer_to(&mut self, id: i64) -> Value {
        loop {
            let message = self
                .read()
                .expect("the connection closed before the answer");
            if message["id"] == id {
                return message;
            }
        }
    }

    pub(crate) fn call(&mut self, id: i64, method: &str, params: Value) -> Value {
        self.request(id, method, params);
        self.read_answer_to(id)
    }

    pub(crate) fn new_session(&mut self, id: i64) -> String {
        let answer = self.call(
            id,
            "session/new",
            json!({"cwd": absolute_path(), "mcpServers": []}),
        );
        answer["result"]["sessionId"].as_str().unwrap().to_owned()
    }

    pub(crate) fn end(mut self) {
        drop(self.stdin.take());
        assert_eq!(self.child.wait().unwrap().code(), Some(0));
    }
}

impl Drop for AcpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(crate) fn absolute_path() -> PathBuf {
    std::env::temp_dir()
}

pub(crate) struct LineClient {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: Receiver<u8>,
}

impl LineClient {
    pub(crate) fn start(mut command: Command) -> Self {
        let mut child = command.spawn().unwrap();
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (bytes, received) = mpsc::channel();
        std::thread::spawn(move || {
            for byte in BufReader::new(stdout).bytes().map_while(Result::ok) {
                if bytes.send(byte).is_err() {
                    return;
                }
            }
        });
        Self {
            child,
            stdin,
            stdout: received,
        }
    }

    pub(crate) fn read_until(&mut self, expected: &str) -> String {
        self.read_until_within(expected, READ_TIMEOUT)
    }

    pub(crate) fn read_until_within(&mut self, expected: &str, limit: Duration) -> String {
        let mut seen = Vec::new();
        while !seen.ends_with(expected.as_bytes()) {
            match self.stdout.recv_timeout(limit) {
                Ok(byte) => seen.push(byte),
                Err(cause) => panic!(
                    "no {expected:?} on stdout ({cause}), got {:?}",
                    String::from_utf8_lossy(&seen)
                ),
            }
        }
        String::from_utf8(seen).unwrap()
    }

    pub(crate) fn send_line(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().unwrap();
        stdin.write_all(line.as_bytes()).unwrap();
        stdin.write_all(b"\n").unwrap();
    }

    pub(crate) fn end(mut self) {
        drop(self.stdin.take());
        assert_eq!(self.child.wait().unwrap().code(), Some(0));
    }

    pub(crate) fn finish(mut self) -> (Option<i32>, String) {
        drop(self.stdin.take());
        let output = self.child.wait_with_output().unwrap();
        (
            output.status.code(),
            String::from_utf8(output.stderr).unwrap(),
        )
    }
}

pub(crate) fn text_prompt(session: &str, text: &str) -> Value {
    json!({"sessionId": session, "prompt": [{"type": "text", "text": text}]})
}

pub(crate) fn tool_call_start(id: &str, name: &str, arguments: &str) -> Part {
    Part::Delta(json!({"tool_calls": [{
        "index": 0,
        "id": id,
        "type": "function",
        "function": {"name": name, "arguments": arguments},
    }]}))
}

pub(crate) fn tool_call_arguments(arguments: &str) -> Part {
    Part::Delta(json!({"tool_calls": [{"index": 0, "function": {"arguments": arguments}}]}))
}

pub(crate) fn updates_until_answer(client: &mut AcpClient, id: i64) -> (Vec<Value>, Value) {
    let mut updates = Vec::new();
    loop {
        let message = client
            .read()
            .expect("the connection closed before the answer");
        if message["id"] == id {
            return (updates, message);
        }
        updates.push(message["params"]["update"].clone());
    }
}

pub(crate) fn chunk_texts(updates: &[Value], kind: &str) -> Vec<String> {
    updates
        .iter()
        .filter(|update| update["sessionUpdate"] == kind)
        .map(|update| update["content"]["text"].as_str().unwrap().to_owned())
        .collect()
}

pub(crate) fn error_of(answer: &Value) -> (i64, &str) {
    (
        answer["error"]["code"].as_i64().unwrap(),
        answer["error"]["message"].as_str().unwrap(),
    )
}
