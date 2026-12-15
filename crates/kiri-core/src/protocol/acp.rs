//! The ACP server: reads JSON-RPC lines, runs them on the engine, and writes the answers back.

use std::collections::HashMap;

use agent_client_protocol_schema::ProtocolVersion;
use agent_client_protocol_schema::v1::{
    AGENT_METHOD_NAMES, CLIENT_METHOD_NAMES, CancelNotification, ContentBlock, Error,
    Implementation, InitializeRequest, InitializeResponse, NewSessionRequest, NewSessionResponse,
    PromptRequest, PromptResponse, Request, RequestId, SessionId, SessionNotification, StopReason,
};
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use super::framing;
use super::jsonrpc::{self, Incoming};
use crate::env::ConfigError;
use crate::session::{Engine, Session, Turn, TurnEvent};

const INVALID_PARAMS: i32 = -32602;
const INTERNAL_ERROR: i32 = -32603;
const SESSION_NOT_FOUND: i32 = -32002;
const OUTGOING_LINES: usize = 64;

/// Serves ACP on stdin and stdout until stdin closes.
pub async fn serve_stdio(engine: Result<Engine, ConfigError>) {
    serve(
        BufReader::new(tokio::io::stdin()),
        tokio::io::stdout(),
        engine,
    )
    .await;
}

async fn serve<R, W>(mut reader: R, writer: W, engine: Result<Engine, ConfigError>)
where
    R: AsyncBufRead + Unpin,
    W: AsyncWrite + Send + 'static,
{
    let (outgoing, lines) = mpsc::channel(OUTGOING_LINES);
    let writing = tokio::spawn(write_lines(writer, lines));
    let mut server = Server {
        engine,
        outgoing,
        sessions: HashMap::new(),
        turns: JoinSet::new(),
    };
    loop {
        let line = match framing::read_line(&mut reader).await {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(cause) => {
                tracing::warn!(%cause, "closing the ACP connection");
                break;
            }
        };
        if server.handle(&line).await.is_err() {
            break;
        }
    }
    drop(server);
    let _ = writing.await;
}

async fn write_lines<W: AsyncWrite>(writer: W, mut lines: mpsc::Receiver<Vec<u8>>) {
    let mut writer = std::pin::pin!(writer);
    while let Some(line) = lines.recv().await {
        if let Err(cause) = writer.write_all(&line).await {
            tracing::warn!(%cause, "closing the ACP connection");
            return;
        }
        let _ = writer.flush().await;
    }
}

struct ConnectionClosed;

struct Server {
    engine: Result<Engine, ConfigError>,
    outgoing: mpsc::Sender<Vec<u8>>,
    sessions: HashMap<SessionId, Session>,
    turns: JoinSet<()>,
}

impl Server {
    async fn handle(&mut self, line: &[u8]) -> Result<(), ConnectionClosed> {
        while self.turns.try_join_next().is_some() {}
        match jsonrpc::decode(line) {
            Incoming::Malformed(error) => self.answer(RequestId::Null, Err(error)).await,
            Incoming::Notification { method, params } => {
                if method == AGENT_METHOD_NAMES.session_cancel {
                    self.cancel(params);
                }
                Ok(())
            }
            Incoming::Request(request) => self.handle_request(request).await,
        }
    }

    async fn handle_request(&mut self, request: Request<Value>) -> Result<(), ConnectionClosed> {
        let Request { id, method, params } = request;
        let params = params.unwrap_or_default();
        if &*method == AGENT_METHOD_NAMES.session_prompt {
            return match self.start_turn(id.clone(), params) {
                Ok(()) => Ok(()),
                Err(error) => self.answer(id, Err(error)).await,
            };
        }
        let result = if &*method == AGENT_METHOD_NAMES.initialize {
            initialize(params)
        } else if &*method == AGENT_METHOD_NAMES.session_new {
            self.new_session(params)
        } else {
            Err(Error::method_not_found())
        };
        self.answer(id, result).await
    }

    async fn answer(
        &self,
        id: RequestId,
        result: Result<Value, Error>,
    ) -> Result<(), ConnectionClosed> {
        self.outgoing
            .send(jsonrpc::response_line(id, result))
            .await
            .map_err(|_| ConnectionClosed)
    }

    fn new_session(&mut self, params: Value) -> Result<Value, Error> {
        let engine = self
            .engine
            .as_ref()
            .map_err(|cause| Error::new(INTERNAL_ERROR, cause.to_string()))?;
        let request: NewSessionRequest =
            serde_json::from_value(params).map_err(|_| Error::invalid_params())?;
        if !request.cwd.is_absolute() {
            return Err(Error::new(INVALID_PARAMS, "cwd must be an absolute path."));
        }
        let session = engine.new_session();
        let session_id = session.id().clone();
        self.sessions.insert(session_id.clone(), session);
        serde_json::to_value(NewSessionResponse::new(session_id))
            .map_err(|_| Error::internal_error())
    }

    fn start_turn(&mut self, id: RequestId, params: Value) -> Result<(), Error> {
        if holds_a_refused_block(&params) {
            return Err(Error::new(
                INVALID_PARAMS,
                "Kiri accepts only text and resource links in a prompt.",
            ));
        }
        let request: PromptRequest =
            serde_json::from_value(params).map_err(|_| Error::invalid_params())?;
        let session = self.sessions.get(&request.session_id).ok_or_else(|| {
            Error::new(
                SESSION_NOT_FOUND,
                format!("Unknown session: {}.", request.session_id),
            )
        })?;
        let turn = session
            .prompt(prompt_text(&request.prompt))
            .map_err(|cause| Error::new(INVALID_PARAMS, cause.to_string()))?;
        self.turns.spawn(forward_turn(
            turn,
            request.session_id,
            id,
            self.outgoing.clone(),
        ));
        Ok(())
    }

    fn cancel(&self, params: Option<Value>) {
        let request =
            params.and_then(|params| serde_json::from_value::<CancelNotification>(params).ok());
        if let Some(session) = request.and_then(|request| self.sessions.get(&request.session_id)) {
            session.cancel();
        }
    }
}

async fn forward_turn(
    mut turn: Turn,
    session_id: SessionId,
    request_id: RequestId,
    outgoing: mpsc::Sender<Vec<u8>>,
) {
    while let Some(event) = turn.next_event().await {
        let line = match event {
            TurnEvent::Update(update) => jsonrpc::notification_line(
                CLIENT_METHOD_NAMES.session_update,
                SessionNotification::new(session_id.clone(), *update),
            ),
            TurnEvent::Ended(stop_reason) => {
                jsonrpc::response_line(request_id.clone(), stop_reason_result(stop_reason))
            }
            TurnEvent::Failed(message) => {
                jsonrpc::response_line(request_id.clone(), Err(Error::new(INTERNAL_ERROR, message)))
            }
        };
        if outgoing.send(line).await.is_err() {
            return;
        }
    }
}

/// Answers `initialize` with protocol version 1 and Kiri's name and version.
pub(crate) fn initialize(params: Value) -> Result<Value, Error> {
    serde_json::from_value::<InitializeRequest>(params).map_err(|_| Error::invalid_params())?;
    let response = InitializeResponse::new(ProtocolVersion::V1)
        .agent_info(Implementation::new("kiri", env!("CARGO_PKG_VERSION")));
    serde_json::to_value(response).map_err(|_| Error::internal_error())
}

fn stop_reason_result(stop_reason: StopReason) -> Result<Value, Error> {
    serde_json::to_value(PromptResponse::new(stop_reason)).map_err(|_| Error::internal_error())
}

fn holds_a_refused_block(params: &Value) -> bool {
    params
        .get("prompt")
        .and_then(Value::as_array)
        .is_some_and(|blocks| {
            blocks.iter().any(|block| {
                !matches!(
                    block.get("type").and_then(Value::as_str),
                    Some("text" | "resource_link")
                )
            })
        })
}

fn prompt_text(blocks: &[ContentBlock]) -> String {
    let parts: Vec<&str> = blocks
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Text(text) => Some(text.text.as_str()),
            ContentBlock::ResourceLink(link) => Some(link.uri.as_str()),
            _ => None,
        })
        .collect();
    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn initialize_answers_version_one_and_kiri() {
        let answer = initialize(json!({"protocolVersion": 99})).unwrap();

        assert_eq!(answer["protocolVersion"], 1);
        assert_eq!(answer["authMethods"], json!([]));
        assert_eq!(answer["agentInfo"]["name"], "kiri");
        assert_eq!(answer["agentInfo"]["version"], env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn initialize_without_a_version_is_invalid_params() {
        let error = initialize(json!({})).unwrap_err();
        assert_eq!(i32::from(error.code), -32602);
    }
}
