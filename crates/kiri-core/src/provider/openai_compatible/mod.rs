//! The OpenAI-compatible provider: Chat Completions with SSE streaming.

mod request;
mod stream;

use std::time::Duration;

use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::{Client, ClientBuilder, Response, StatusCode, Url, redirect};
use serde_json::{Map, Value};

use super::ProviderError;
use crate::env::{ConfigError, ProviderConfig};
use crate::session::Message;
pub(crate) use stream::Reply;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const ENDPOINT_TEXT_CHARS: usize = 500;
const ERROR_BODY_BYTES: usize = 64 * 1024;
const KEY_MASK: &str = "***";

/// A Chat Completions endpoint, with its key, model, and request parameters.
pub(crate) struct OpenAiCompatible {
    client: Client,
    url: String,
    display_url: String,
    api_key: String,
    connect_timeout: Duration,
    idle_timeout: Duration,
    model: String,
    request_params: Map<String, Value>,
    replays_reasoning: bool,
}

impl OpenAiCompatible {
    /// A provider with the default connect and idle timeouts.
    pub(crate) fn new(config: ProviderConfig) -> Result<Self, ConfigError> {
        Self::with_timeouts(config, CONNECT_TIMEOUT, IDLE_TIMEOUT)
    }

    fn with_timeouts(
        config: ProviderConfig,
        connect_timeout: Duration,
        idle_timeout: Duration,
    ) -> Result<Self, ConfigError> {
        let client = client_builder(connect_timeout, idle_timeout)
            .build()
            .map_err(|cause| ConfigError::HttpClient(cause.without_url().to_string()))?;
        let base_url = config.base_url;
        Ok(Self {
            client,
            url: format!(
                "{}/chat/completions",
                base_url.strip_suffix('/').unwrap_or(&base_url)
            ),
            display_url: without_credentials(&base_url).replace(&config.api_key, KEY_MASK),
            api_key: config.api_key,
            connect_timeout,
            idle_timeout,
            model: config.model,
            request_params: config.request_params,
            replays_reasoning: config.replays_reasoning,
        })
    }

    /// Sends the conversation and returns the streamed reply.
    pub(crate) async fn send(&self, messages: &[Message]) -> Result<Reply, ProviderError> {
        let body = serde_json::to_string(&self.request(messages))
            .expect("a request of strings and JSON values always serializes");
        let response = self
            .client
            .post(&self.url)
            .bearer_auth(&self.api_key)
            .header(ACCEPT, "text/event-stream")
            .header(CONTENT_TYPE, "application/json")
            .body(body)
            .send()
            .await
            .map_err(|cause| self.send_failure(&cause))?;
        let status = response.status();
        if !status.is_success() {
            let text = clean(&body_text(&read_error_body(response).await), &self.api_key);
            return Err(refusal(status, text));
        }
        Ok(Reply::new(
            response,
            self.api_key.clone(),
            self.idle_timeout.as_secs(),
        ))
    }

    fn send_failure(&self, cause: &reqwest::Error) -> ProviderError {
        if cause.is_timeout() {
            let limit = if cause.is_connect() {
                self.connect_timeout
            } else {
                self.idle_timeout
            };
            return ProviderError::Silent(limit.as_secs());
        }
        ProviderError::Unreachable {
            base_url: self.display_url.clone(),
            cause: clean(&deepest_cause(cause), &self.api_key),
        }
    }
}

fn client_builder(connect_timeout: Duration, idle_timeout: Duration) -> ClientBuilder {
    Client::builder()
        .redirect(redirect::Policy::none())
        .connect_timeout(connect_timeout)
        .read_timeout(idle_timeout)
        .user_agent(concat!("kiri/", env!("CARGO_PKG_VERSION")))
}

fn without_credentials(base_url: &str) -> String {
    match Url::parse(base_url) {
        Ok(mut url) if !url.username().is_empty() || url.password().is_some() => {
            let _ = url.set_username("");
            let _ = url.set_password(None);
            url.to_string()
        }
        _ => base_url.to_owned(),
    }
}

fn deepest_cause(error: &reqwest::Error) -> String {
    let mut deepest: &dyn std::error::Error = error;
    while let Some(cause) = deepest.source() {
        deepest = cause;
    }
    deepest.to_string()
}

fn refusal(status: StatusCode, text: String) -> ProviderError {
    let status = status.as_u16();
    match status {
        401 | 403 => ProviderError::KeyRejected(status),
        429 => ProviderError::Limiting(text),
        500..=599 => ProviderError::Failed { status, text },
        _ => ProviderError::Rejected { status, text },
    }
}

async fn read_error_body(mut response: Response) -> String {
    let mut body = Vec::new();
    while body.len() < ERROR_BODY_BYTES
        && let Ok(Some(chunk)) = response.chunk().await
    {
        body.extend_from_slice(&chunk);
    }
    String::from_utf8_lossy(&body).into_owned()
}

fn body_text(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|parsed| parsed.get("error").map(error_text))
        .unwrap_or_else(|| body.to_owned())
}

/// The text of an endpoint's `error` field: its message, or the field itself.
fn error_text(error: &Value) -> String {
    error
        .get("message")
        .and_then(Value::as_str)
        .or_else(|| error.as_str())
        .map_or_else(|| error.to_string(), str::to_owned)
}

/// Endpoint text fit to show: the key masked, trimmed, and cut to 500 characters.
fn clean(text: &str, api_key: &str) -> String {
    text.replace(api_key, KEY_MASK)
        .trim()
        .chars()
        .take(ENDPOINT_TEXT_CHARS)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use reqwest::dns::{Name, Resolve, Resolving};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    #[test]
    fn endpoint_text_prefers_the_error_message_and_falls_back_to_the_body() {
        let cases = [
            (r#"{"error":{"message":"nope","code":1}}"#, "nope"),
            (r#"{"error":"nope"}"#, "nope"),
            (r#"{"error":{"code":1}}"#, r#"{"code":1}"#),
            (r#"{"detail":"nope"}"#, r#"{"detail":"nope"}"#),
            ("<html>", "<html>"),
        ];
        for (body, text) in cases {
            assert_eq!(body_text(body), text);
        }
    }

    #[test]
    fn cleaning_masks_the_key_before_it_cuts_by_characters() {
        let at_the_cut = format!("{}secret-key", "é".repeat(495));
        let cleaned = clean(&at_the_cut, "secret-key");
        assert_eq!(cleaned, format!("{}***", "é".repeat(495)));

        let long = "é".repeat(600);
        assert_eq!(clean(&long, "secret-key").chars().count(), 500);
    }

    #[test]
    fn the_displayed_base_url_has_no_credentials_and_no_key() {
        assert_eq!(
            without_credentials("https://user:pass@example.com/v1"),
            "https://example.com/v1"
        );
        assert_eq!(without_credentials("http://a"), "http://a");

        let provider = provider_on("http://a/v1?token=the-key", SHORT, SHORT);
        assert_eq!(provider.display_url, "http://a/v1?token=***");
    }

    const SHORT: Duration = Duration::from_secs(1);

    fn provider_on(base_url: &str, connect: Duration, idle: Duration) -> OpenAiCompatible {
        OpenAiCompatible::with_timeouts(
            ProviderConfig {
                base_url: base_url.to_owned(),
                api_key: "the-key".to_owned(),
                model: "model".to_owned(),
                request_params: Map::new(),
                replays_reasoning: false,
            },
            connect,
            idle,
        )
        .unwrap_or_else(|_| panic!("no client"))
    }

    fn prompt() -> Vec<Message> {
        vec![Message::user("hello".to_owned())]
    }

    #[tokio::test]
    async fn an_endpoint_silent_before_its_headers_fails_at_the_idle_timeout() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let _accepted = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            std::future::pending::<()>().await;
            drop(stream);
        });

        let failure = provider_on(&base_url, SHORT, SHORT)
            .send(&prompt())
            .await
            .err();

        assert_eq!(failure, Some(ProviderError::Silent(1)));
    }

    #[tokio::test]
    async fn an_endpoint_silent_after_its_headers_fails_at_the_idle_timeout() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let _accepted = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).await.unwrap();
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n")
                .await
                .unwrap();
            std::future::pending::<()>().await;
            drop(stream);
        });

        let mut reply = provider_on(&base_url, SHORT, SHORT)
            .send(&prompt())
            .await
            .unwrap_or_else(|_| panic!("no reply"));

        assert_eq!(reply.next_event().await, Err(ProviderError::Silent(1)));
    }

    struct NeverResolves;

    impl Resolve for NeverResolves {
        fn resolve(&self, _: Name) -> Resolving {
            Box::pin(std::future::pending())
        }
    }

    #[tokio::test]
    async fn a_connection_never_made_fails_at_the_connect_timeout() {
        let idle = Duration::from_secs(30);
        let mut provider = provider_on("http://kiri.invalid", SHORT, idle);
        provider.client = client_builder(SHORT, idle)
            .dns_resolver(Arc::new(NeverResolves))
            .build()
            .unwrap();

        let failure = provider.send(&prompt()).await.err();

        assert_eq!(failure, Some(ProviderError::Silent(1)));
    }

    #[test]
    fn one_trailing_slash_of_the_base_url_is_removed() {
        let url_of = |base_url: &str| {
            OpenAiCompatible::new(ProviderConfig {
                base_url: base_url.to_owned(),
                api_key: "key".to_owned(),
                model: "model".to_owned(),
                request_params: Map::new(),
                replays_reasoning: false,
            })
            .unwrap_or_else(|_| panic!("no client"))
            .url
        };
        assert_eq!(url_of("http://a/v1"), "http://a/v1/chat/completions");
        assert_eq!(url_of("http://a/v1/"), "http://a/v1/chat/completions");
        assert_eq!(url_of("http://a/v1//"), "http://a/v1//chat/completions");
    }
}
