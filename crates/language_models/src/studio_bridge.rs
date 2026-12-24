//! Lets the studio page, which opens in the web browser, chat through the AI
//! providers whose keys are saved in noah. The page asks this server on the
//! loopback address, and noah makes the call itself, so keys never reach the
//! page and are never pasted twice.

use std::io::Read as _;

use anyhow::{Context as _, Result};
use futures::{
    StreamExt as _,
    channel::{mpsc, oneshot},
};
use gpui::{App, AsyncApp};
use language_model::{
    LanguageModel, LanguageModelRegistry, LanguageModelRequest, LanguageModelRequestMessage,
    MessageContent, Role,
};
use serde_json::{Value, json};
use std::sync::Arc;

pub struct BridgeAddress {
    /// Where the page sends OpenAI-style requests, ending in `/v1`.
    pub url: String,
    /// Proves a request comes from a page noah opened. A new one is made
    /// each time noah starts.
    pub token: String,
}

enum Call {
    Models,
    Chat {
        model: String,
        messages: Vec<(Role, String)>,
    },
}

type Answer = std::result::Result<Value, (u16, String)>;

/// A chat from the studio is a few messages; anything past this is not one.
const MAX_REQUEST_BYTES: u64 = 1024 * 1024;

pub fn start(cx: &mut App) -> Result<BridgeAddress> {
    let server = tiny_http::Server::http("127.0.0.1:0")
        .map_err(|error| anyhow::anyhow!("could not open a port for the studio: {error}"))?;
    let port = server
        .server_addr()
        .to_ip()
        .context("the studio's port has no address")?
        .port();
    let token = rand::random::<[u8; 32]>()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();

    let (calls, mut incoming) = mpsc::unbounded::<(Call, oneshot::Sender<Answer>)>();
    cx.spawn(async move |cx| {
        while let Some((call, reply)) = incoming.next().await {
            let answer = answer(call, cx);
            cx.background_executor()
                .spawn(async move {
                    if reply.send(answer.await).is_err() {
                        log::debug!("studio: the page stopped waiting");
                    }
                })
                .detach();
        }
    })
    .detach();

    std::thread::Builder::new()
        .name("noah-studio-bridge".into())
        .spawn({
            let token = token.clone();
            move || {
                for request in server.incoming_requests() {
                    let calls = calls.clone();
                    let token = token.clone();
                    // A chat can take a minute; others shouldn't wait for it.
                    let spawned = std::thread::Builder::new()
                        .name("noah-studio-request".into())
                        .spawn(move || serve(request, &token, &calls));
                    if let Err(error) = spawned {
                        log::error!("studio: couldn't take a request: {error}");
                    }
                }
            }
        })
        .context("could not start the studio's server")?;

    Ok(BridgeAddress {
        url: format!("http://127.0.0.1:{port}/v1"),
        token,
    })
}

fn serve(
    mut request: tiny_http::Request,
    token: &str,
    calls: &mpsc::UnboundedSender<(Call, oneshot::Sender<Answer>)>,
) {
    let header = |name: &'static str| {
        request
            .headers()
            .iter()
            .find(|header| header.field.equiv(name))
            .map(|header| header.value.as_str().to_string())
    };
    // A web page elsewhere that rebinds its host name to 127.0.0.1 carries
    // that name in the Host header. The studio is a file on disk, so its
    // origin is "null"; any website has a real one.
    let host_ok = header("Host").is_none_or(|host| host_is_local(&host));
    let origin_ok = header("Origin").is_none_or(|origin| origin == "null");
    let authorized = header("Authorization")
        .and_then(|value| value.strip_prefix("Bearer ").map(str::to_string))
        .is_some_and(|given| same_secret(given.as_bytes(), token.as_bytes()));
    let path = request
        .url()
        .split(['?', '#'])
        .next()
        .unwrap_or("/")
        .to_string();
    let method = request.method().clone();

    let answer: Answer = if !host_ok || !origin_ok {
        Err((403, "not from here".into()))
    } else if method == tiny_http::Method::Options {
        respond(request, 204, None);
        return;
    } else if !authorized {
        Err((
            401,
            "open the studio from noah to use your saved keys".into(),
        ))
    } else {
        match (method, path.as_str()) {
            (tiny_http::Method::Get, "/v1/models") => ask(calls, Call::Models),
            (tiny_http::Method::Post, "/v1/chat/completions") => {
                let mut body = String::new();
                let read = request
                    .as_reader()
                    .take(MAX_REQUEST_BYTES + 1)
                    .read_to_string(&mut body);
                if read.is_err() {
                    Err((400, "the request couldn't be read".into()))
                } else if body.len() as u64 > MAX_REQUEST_BYTES {
                    Err((413, "the request is too large".into()))
                } else {
                    match read_chat(&body) {
                        Ok(call) => ask(calls, call),
                        Err(message) => Err((400, message)),
                    }
                }
            }
            _ => Err((404, "not here".into())),
        }
    };
    match answer {
        Ok(body) => respond(request, 200, Some(body)),
        Err((status, message)) => respond(
            request,
            status,
            Some(json!({ "error": { "message": message } })),
        ),
    }
}

fn ask(calls: &mpsc::UnboundedSender<(Call, oneshot::Sender<Answer>)>, call: Call) -> Answer {
    let (reply, answer) = oneshot::channel();
    if calls.unbounded_send((call, reply)).is_err() {
        return Err((503, "noah is closing".into()));
    }
    futures::executor::block_on(answer).unwrap_or_else(|_| Err((503, "noah is closing".into())))
}

fn respond(request: tiny_http::Request, status: u16, body: Option<Value>) {
    let mut response =
        tiny_http::Response::from_string(body.map(|body| body.to_string()).unwrap_or_default())
            .with_status_code(status);
    for (name, value) in [
        ("Content-Type", "application/json"),
        ("Cache-Control", "no-store"),
        ("Access-Control-Allow-Origin", "null"),
        ("Access-Control-Allow-Methods", "GET, POST, OPTIONS"),
        (
            "Access-Control-Allow-Headers",
            "Authorization, Content-Type",
        ),
        // Browsers ask before a page reaches the loopback address.
        ("Access-Control-Allow-Private-Network", "true"),
    ] {
        match tiny_http::Header::from_bytes(name, value) {
            Ok(header) => response.add_header(header),
            Err(()) => log::error!("studio: bad header {name}"),
        }
    }
    if let Err(error) = request.respond(response) {
        log::debug!("studio: {error}");
    }
}

fn read_chat(body: &str) -> std::result::Result<Call, String> {
    let request: Value =
        serde_json::from_str(body).map_err(|error| format!("the request isn't JSON: {error}"))?;
    let model = request
        .get("model")
        .and_then(Value::as_str)
        .ok_or("the request names no model")?
        .to_string();
    let messages = request
        .get("messages")
        .and_then(Value::as_array)
        .ok_or("the request has no messages")?
        .iter()
        .filter_map(|message| {
            let role = match message.get("role").and_then(Value::as_str)? {
                "system" => Role::System,
                "assistant" => Role::Assistant,
                _ => Role::User,
            };
            let text = match message.get("content")? {
                Value::String(text) => text.clone(),
                // Messages made of parts: only the text parts are sent on.
                Value::Array(parts) => parts
                    .iter()
                    .filter_map(|part| part.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n"),
                _ => return None,
            };
            Some((role, text))
        })
        .collect::<Vec<_>>();
    if messages.is_empty() {
        return Err("the request has no messages".into());
    }
    Ok(Call::Chat { model, messages })
}

fn model_id(model: &Arc<dyn LanguageModel>) -> String {
    format!("{}/{}", model.provider_id().0, model.id().0)
}

fn answer(call: Call, cx: &mut AsyncApp) -> futures::future::BoxFuture<'static, Answer> {
    use futures::FutureExt as _;
    match call {
        Call::Models => {
            let models = cx.update(|cx| {
                let registry = LanguageModelRegistry::read_global(cx);
                let default = registry
                    .default_model()
                    .map(|configured| model_id(&configured.model));
                let mut models = registry
                    .available_models(cx)
                    .map(|model| {
                        let id = model_id(&model);
                        let name = format!("{} · {}", model.provider_name().0, model.name().0);
                        (Some(&id) != default.as_ref(), id, name)
                    })
                    .collect::<Vec<_>>();
                // The model shepherd uses comes first.
                models.sort();
                models.dedup_by(|a, b| a.1 == b.1);
                models
            });
            let data = models
                .into_iter()
                .map(|(_, id, name)| json!({ "id": id, "name": name, "object": "model" }))
                .collect::<Vec<_>>();
            futures::future::ready(Ok(json!({ "object": "list", "data": data }))).boxed()
        }
        Call::Chat { model, messages } => {
            let found = cx.update(|cx| {
                LanguageModelRegistry::read_global(cx)
                    .available_models(cx)
                    .find(|candidate| model_id(candidate) == model)
            });
            let Some(found) = found else {
                return futures::future::ready(Err((
                    404,
                    format!("noah has no connected model called {model}"),
                )))
                .boxed();
            };
            let request = LanguageModelRequest {
                messages: messages
                    .into_iter()
                    .map(|(role, text)| LanguageModelRequestMessage {
                        role,
                        content: vec![MessageContent::Text(text)],
                        cache: false,
                        reasoning_details: None,
                    })
                    .collect(),
                ..Default::default()
            };
            let stream = found.stream_completion_text(request, cx);
            async move {
                let mut stream = stream
                    .await
                    .map_err(|error| (502, format!("{error:#}")))?
                    .stream;
                let mut reply = String::new();
                while let Some(chunk) = stream.next().await {
                    reply.push_str(&chunk.map_err(|error| (502, format!("{error:#}")))?);
                }
                Ok(json!({
                    "object": "chat.completion",
                    "model": model,
                    "choices": [{
                        "index": 0,
                        "finish_reason": "stop",
                        "message": { "role": "assistant", "content": reply },
                    }],
                }))
            }
            .boxed()
        }
    }
}

fn host_is_local(host: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(name, _port)| name);
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "127.0.0.1" | "localhost"
    )
}

/// Compares every byte, so how long the check takes doesn't give the token
/// away a byte at a time.
fn same_secret(given: &[u8], expected: &[u8]) -> bool {
    given.len() == expected.len()
        && given
            .iter()
            .zip(expected)
            .fold(0u8, |difference, (a, b)| difference | (a ^ b))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_machine_by_its_own_name() {
        assert!(host_is_local("127.0.0.1:4321"));
        assert!(host_is_local("localhost:80"));
        assert!(!host_is_local("evil.example:4321"));
        assert!(!host_is_local("127.0.0.1.evil.example"));
    }

    #[test]
    fn the_token_must_match_exactly() {
        assert!(same_secret(b"abc", b"abc"));
        assert!(!same_secret(b"abd", b"abc"));
        assert!(!same_secret(b"ab", b"abc"));
    }

    #[test]
    fn chats_are_read_from_openai_style_requests() {
        let Ok(Call::Chat { model, messages }) = read_chat(
            r#"{"model":"anthropic/claude","messages":[
                {"role":"system","content":"be brief"},
                {"role":"user","content":[{"type":"text","text":"hi"}]}
            ]}"#,
        ) else {
            panic!("not read as a chat");
        };
        assert_eq!(model, "anthropic/claude");
        assert_eq!(
            messages,
            vec![
                (Role::System, "be brief".to_string()),
                (Role::User, "hi".to_string())
            ]
        );
        assert!(read_chat(r#"{"model":"x","messages":[]}"#).is_err());
        assert!(read_chat("not json").is_err());
    }
}
