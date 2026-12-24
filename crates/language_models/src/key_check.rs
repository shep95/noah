//! Checks each provider's API key as soon as it is saved, again every so often
//! while it stays saved, and says in plain words why a key doesn't work.
//!
//! Results for every provider live in one place, so the rest of noah can tell
//! when any key has stopped working without asking each provider in turn.

use std::sync::Arc;
use std::time::{Duration, Instant};

use collections::HashMap;
use futures::AsyncReadExt as _;
use gpui::{App, AppContext as _, Context, Entity, EntityId, Global, SharedString, Task};
use http_client::{AsyncBody, HttpClient, Method, Request as HttpRequest};
use language_model::ApiKeyStatus;
use settings::{Settings as _, SettingsStore};

/// Keys go bad when they are revoked or an account runs dry, which nobody
/// announces, so a saved key is checked again this often.
const RECHECK_EVERY: Duration = Duration::from_secs(30 * 60);

/// A request that succeeds only with a working key.
#[derive(Clone)]
pub(crate) struct KeyProbe {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub key: Arc<str>,
    pub key_page: &'static str,
}

impl KeyProbe {
    pub fn bearer(url: String, key: Arc<str>, key_page: &'static str) -> Self {
        Self {
            url,
            headers: vec![("Authorization", format!("Bearer {key}"))],
            key,
            key_page,
        }
    }

    fn same_target(&self, other: &KeyProbe) -> bool {
        self.key == other.key && self.url == other.url
    }
}

struct Entry {
    status: ApiKeyStatus,
    /// What to ask the provider, for providers noah checks itself; the rest
    /// report what they learned on their own.
    probe: Option<KeyProbe>,
    /// The provider's state, told whenever the result changes so its
    /// settings redraw.
    owner: Option<EntityId>,
    /// When the provider last gave an answer, for showing how fresh the
    /// status is.
    checked_at: Option<Instant>,
    _task: Option<Task<()>>,
}

pub struct KeyChecks {
    http_client: Arc<dyn HttpClient>,
    entries: HashMap<SharedString, Entry>,
}

struct GlobalKeyChecks(Entity<KeyChecks>);

impl Global for GlobalKeyChecks {}

fn is_offline(cx: &App) -> bool {
    crate::AllLanguageModelSettings::get_global(cx).offline
}

pub(crate) fn init(http_client: Arc<dyn HttpClient>, cx: &mut App) {
    let key_checks = cx.new(|cx| {
        cx.observe_global::<SettingsStore>({
            let mut was_offline = is_offline(cx);
            move |key_checks: &mut KeyChecks, cx| {
                let offline = is_offline(cx);
                if offline != was_offline {
                    was_offline = offline;
                    let providers: Vec<_> = key_checks
                        .entries
                        .iter()
                        .filter(|(_, entry)| entry.probe.is_some())
                        .map(|(provider, _)| provider.clone())
                        .collect();
                    for provider in providers {
                        key_checks.start(provider, cx);
                    }
                }
            }
        })
        .detach();
        KeyChecks {
            http_client,
            entries: HashMap::default(),
        }
    });
    cx.set_global(GlobalKeyChecks(key_checks));
}

/// What noah knows about every provider's key, to observe for changes.
pub fn key_checks(cx: &App) -> Option<Entity<KeyChecks>> {
    cx.try_global::<GlobalKeyChecks>()
        .map(|global| global.0.clone())
}

impl KeyChecks {
    /// Providers whose key was refused or whose account can't pay, with why.
    pub fn failing(&self) -> Vec<(SharedString, SharedString)> {
        let mut failing: Vec<_> = self
            .entries
            .iter()
            .filter_map(|(provider, entry)| match &entry.status {
                ApiKeyStatus::Failed(message) => Some((provider.clone(), message.clone())),
                _ => None,
            })
            .collect();
        failing.sort();
        failing
    }

    /// Checks a provider's key now, and keeps checking it.
    fn start(&mut self, provider: SharedString, cx: &mut Context<Self>) {
        let offline = is_offline(cx);
        let http_client = self.http_client.clone();
        let Some(entry) = self.entries.get_mut(&provider) else {
            return;
        };
        let Some(probe) = entry.probe.clone() else {
            return;
        };
        if offline {
            entry.status = ApiKeyStatus::Unsure(
                format!("Offline mode is on, so noah doesn't contact {provider}.").into(),
            );
            entry.checked_at = None;
            entry._task = None;
        } else {
            entry.status = ApiKeyStatus::Checking;
            entry._task = Some(spawn_check(provider, probe, http_client, cx));
        }
        if let Some(owner) = entry.owner {
            notify_owner(owner, cx);
        }
        cx.notify();
    }
}

/// Starts checking a provider's key, or stops when it has none. The owner is
/// notified whenever the result changes, so its settings redraw.
pub(crate) fn watch(
    provider: &'static str,
    probe: Option<KeyProbe>,
    owner: EntityId,
    cx: &mut App,
) {
    let Some(key_checks) = key_checks(cx) else {
        return;
    };
    key_checks.update(cx, |key_checks, cx| {
        let provider = SharedString::new_static(provider);
        let Some(probe) = probe else {
            if key_checks.entries.remove(&provider).is_some() {
                cx.notify();
                notify_owner(owner, cx);
            }
            return;
        };
        let already_checking = key_checks.entries.get(&provider).is_some_and(|entry| {
            entry
                .probe
                .as_ref()
                .is_some_and(|checked| checked.same_target(&probe))
        });
        if already_checking {
            return;
        }
        key_checks.entries.insert(
            provider.clone(),
            Entry {
                status: ApiKeyStatus::Checking,
                probe: Some(probe),
                owner: Some(owner),
                checked_at: None,
                _task: None,
            },
        );
        key_checks.start(provider, cx);
    });
}

/// Records what a provider that checks its own key learned, so it counts
/// with the others.
pub(crate) fn report(provider: &'static str, status: Option<ApiKeyStatus>, cx: &mut App) {
    let Some(key_checks) = key_checks(cx) else {
        return;
    };
    key_checks.update(cx, |key_checks, cx| {
        let provider_name = SharedString::new_static(provider);
        let changed = match status {
            Some(status) => {
                let previous = key_checks.entries.get(&provider_name);
                let changed = previous.is_none_or(|entry| !same_status(&entry.status, &status));
                let checked_at = if matches!(status, ApiKeyStatus::Checking) {
                    previous.and_then(|entry| entry.checked_at)
                } else {
                    Some(Instant::now())
                };
                key_checks.entries.insert(
                    provider_name,
                    Entry {
                        status,
                        probe: None,
                        owner: None,
                        checked_at,
                        _task: None,
                    },
                );
                // A fresh answer that says the same still moves the time on.
                changed || checked_at.is_some()
            }
            None => key_checks.entries.remove(&provider_name).is_some(),
        };
        if changed {
            cx.notify();
        }
    });
}

/// What noah last learned about a provider's key, and when, by the
/// provider's name.
pub fn summary(provider: &str, cx: &App) -> Option<(ApiKeyStatus, Option<Instant>)> {
    let key_checks = key_checks(cx)?;
    key_checks
        .read(cx)
        .entries
        .get(provider)
        .map(|entry| (entry.status.clone(), entry.checked_at))
}

pub(crate) fn status(provider: &'static str, cx: &App) -> Option<ApiKeyStatus> {
    let key_checks = key_checks(cx)?;
    key_checks
        .read(cx)
        .entries
        .get(provider)
        .map(|entry| entry.status.clone())
}

/// The provider's own state is a different entity from these checks, and a
/// check's context only notifies itself.
fn notify_owner(owner: EntityId, cx: &mut App) {
    cx.notify(owner);
}

fn same_status(left: &ApiKeyStatus, right: &ApiKeyStatus) -> bool {
    match (left, right) {
        (ApiKeyStatus::Checking, ApiKeyStatus::Checking) => true,
        (ApiKeyStatus::Working(left), ApiKeyStatus::Working(right))
        | (ApiKeyStatus::Failed(left), ApiKeyStatus::Failed(right))
        | (ApiKeyStatus::Unsure(left), ApiKeyStatus::Unsure(right)) => left == right,
        _ => false,
    }
}

fn spawn_check(
    provider: SharedString,
    probe: KeyProbe,
    http_client: Arc<dyn HttpClient>,
    cx: &mut Context<KeyChecks>,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            let status = run_probe(&provider, &probe, http_client.as_ref()).await;
            let updated = this.update(cx, |key_checks, cx| {
                if let Some(entry) = key_checks.entries.get_mut(&provider) {
                    entry.status = status;
                    entry.checked_at = Some(Instant::now());
                    if let Some(owner) = entry.owner {
                        notify_owner(owner, cx);
                    }
                }
                cx.notify();
            });
            if updated.is_err() {
                return;
            }
            cx.background_executor().timer(RECHECK_EVERY).await;
        }
    })
}

async fn run_probe(provider: &str, probe: &KeyProbe, http_client: &dyn HttpClient) -> ApiKeyStatus {
    if let Some(problem) = key_shape_problem(&probe.key) {
        return ApiKeyStatus::Failed(format!("{problem} Paste it again.").into());
    }
    let mut request = HttpRequest::builder()
        .method(Method::GET)
        .uri(probe.url.as_str())
        .header("Accept", "application/json");
    for (name, value) in &probe.headers {
        request = request.header(*name, value.as_str());
    }
    let request = match request.body(AsyncBody::default()) {
        Ok(request) => request,
        Err(error) => {
            return ApiKeyStatus::Unsure(
                format!("noah couldn't build a request to {}: {error}", probe.url).into(),
            );
        }
    };
    let mut response = match http_client.send(request).await {
        Ok(response) => response,
        Err(error) => {
            log::warn!("checking the {provider} API key: {error:#}");
            return ApiKeyStatus::Unsure(unreachable_message(&probe.url).into());
        }
    };
    let mut body = String::new();
    if let Err(error) = response.body_mut().read_to_string(&mut body).await {
        log::warn!("reading {provider}'s answer about its API key: {error:#}");
    }
    explain_answer(
        provider,
        response.status().as_u16(),
        &body,
        &probe.key,
        probe.key_page,
        &probe.url,
    )
}

/// Turns a provider's answer to a request made with a key into what it means
/// for that key, in plain words.
pub(crate) fn explain_answer(
    provider: &str,
    status: u16,
    body: &str,
    key: &str,
    key_page: &str,
    url: &str,
) -> ApiKeyStatus {
    let message = provider_message(body);
    let said = message
        .as_ref()
        .map(|message| format!(" {provider} said: \u{201c}{message}\u{201d}"))
        .unwrap_or_default();
    // Some providers, Google among them, answer a bad key with a plain
    // "bad request" that names the key.
    let names_the_key = message.as_ref().is_some_and(|message| {
        let message = message.to_lowercase();
        message.contains("api key") || message.contains("api_key")
    });
    let status = if status == 400 && names_the_key {
        401
    } else {
        status
    };
    match status {
        200..=299 => match listed_count(body) {
            Some(count) => ApiKeyStatus::Working(
                format!(
                    "Connected to {provider} · {count} model{}",
                    if count == 1 { "" } else { "s" }
                )
                .into(),
            ),
            None => ApiKeyStatus::Working(format!("Connected to {provider}").into()),
        },
        401 | 403 => {
            let advice = match looks_like_key_for(key) {
                Some(other) if !provider.contains(other) => {
                    format!(
                        "This looks like {} {other} key, not {} {provider} one.",
                        article(other),
                        article(provider)
                    )
                }
                _ => format!(
                    "It may be mistyped, revoked or expired; you can make a new one at {key_page}."
                ),
            };
            ApiKeyStatus::Failed(
                format!("{provider} didn't accept this key. {advice}{said}").into(),
            )
        }
        402 => ApiKeyStatus::Failed(
            format!(
                "{provider} accepted the key, but the account needs credit or billing set up.{said}"
            )
            .into(),
        ),
        429 => ApiKeyStatus::Unsure(
            format!(
                "{provider} is limiting this key right now (too many requests, or its quota is \
                 used up). noah will check again later.{said}"
            )
            .into(),
        ),
        404 => ApiKeyStatus::Unsure(
            format!(
                "{provider} has nothing at {url}. If you changed its API address in settings, \
                 check it.{said}"
            )
            .into(),
        ),
        500..=599 => ApiKeyStatus::Unsure(
            format!(
                "{provider}'s servers had a problem (error {status}), so the key couldn't be \
                 checked. noah will try again later."
            )
            .into(),
        ),
        _ => ApiKeyStatus::Unsure(format!("{provider} answered with error {status}.{said}").into()),
    }
}

/// Why a provider's list couldn't be used, in plain words, for answers that
/// say nothing about the key.
pub(crate) fn plain_status_reason(status: u16) -> String {
    match status {
        404 => "it has nothing at that address".to_string(),
        429 => "it is limiting requests right now".to_string(),
        500..=599 => format!("its servers had a problem (error {status})"),
        _ => format!("it answered with error {status}"),
    }
}

/// What to say when a provider couldn't be reached at all.
pub(crate) fn unreachable_message(url: &str) -> String {
    format!(
        "noah couldn't reach {}. Check the internet connection, proxy or firewall; noah will \
         try again later.",
        host_of(url)
    )
}

fn article(name: &str) -> &'static str {
    // "xAI" is said "ex-AI".
    let starts_with_vowel_sound = name
        .chars()
        .next()
        .is_some_and(|first| "AEIOUaeiou".contains(first))
        || name.starts_with("xAI");
    if starts_with_vowel_sound { "an" } else { "a" }
}

/// Catches the usual slips when pasting a key, before asking the provider.
fn key_shape_problem(key: &str) -> Option<&'static str> {
    if key.trim().is_empty() {
        return Some("The key is empty.");
    }
    if key.chars().any(char::is_whitespace) {
        return Some("The key has a space or line break in it.");
    }
    if key.starts_with(['"', '\'']) || key.ends_with(['"', '\'']) {
        return Some("The key has quote marks around it.");
    }
    None
}

/// Who most likely issued a key, going by the prefix each company puts on its
/// keys.
fn looks_like_key_for(key: &str) -> Option<&'static str> {
    const PREFIXES: &[(&str, &str)] = &[
        ("sk-ant-", "Anthropic"),
        ("sk-or-", "OpenRouter"),
        ("AIza", "Google"),
        ("xai-", "xAI"),
        ("gsk_", "Groq"),
        ("pplx-", "Perplexity"),
        ("hf_", "Hugging Face"),
        ("nvapi-", "NVIDIA"),
        ("csk-", "Cerebras"),
        ("fw_", "Fireworks"),
        ("sk-proj-", "OpenAI"),
    ];
    PREFIXES
        .iter()
        .find(|(prefix, _)| key.starts_with(prefix))
        .map(|(_, provider)| *provider)
}

/// The human-readable message in a provider's error answer, shortened.
fn provider_message(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let message = value
        .pointer("/error/message")
        .or_else(|| value.get("message"))
        .or_else(|| value.pointer("/detail"))
        .or_else(|| value.get("error"))?
        .as_str()?
        .trim();
    if message.is_empty() {
        return None;
    }
    const LIMIT: usize = 160;
    if message.chars().count() > LIMIT {
        let shortened: String = message.chars().take(LIMIT).collect();
        Some(format!("{shortened}…"))
    } else {
        Some(message.to_string())
    }
}

/// How many models a model list holds, for answers that are one.
fn listed_count(body: &str) -> Option<usize> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let list = value
        .get("data")
        .or_else(|| value.get("models"))?
        .as_array()?;
    Some(list.len())
}

fn host_of(url: &str) -> &str {
    let without_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    without_scheme
        .split(['/', '?'])
        .next()
        .unwrap_or(without_scheme)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(status: ApiKeyStatus) -> (&'static str, String) {
        match status {
            ApiKeyStatus::Checking => ("checking", String::new()),
            ApiKeyStatus::Working(message) => ("working", message.to_string()),
            ApiKeyStatus::Failed(message) => ("failed", message.to_string()),
            ApiKeyStatus::Unsure(message) => ("unsure", message.to_string()),
        }
    }

    fn explain(status: u16, body: &str, key: &str) -> (&'static str, String) {
        message(explain_answer(
            "OpenAI",
            status,
            body,
            key,
            "https://platform.openai.com/api-keys",
            "https://api.openai.com/v1/models",
        ))
    }

    #[test]
    fn a_working_key_counts_the_models() {
        assert_eq!(
            explain(200, r#"{"data":[{"id":"a"},{"id":"b"}]}"#, "sk-abc"),
            ("working", "Connected to OpenAI · 2 models".to_string())
        );
        assert_eq!(
            explain(200, "{}", "sk-abc"),
            ("working", "Connected to OpenAI".to_string())
        );
    }

    #[test]
    fn a_refused_key_says_whose_key_it_looks_like() {
        let (kind, text) = explain(401, "", "sk-ant-abc");
        assert_eq!(kind, "failed");
        assert!(
            text.contains("looks like an Anthropic key, not an OpenAI one"),
            "{text}"
        );

        let (kind, text) = explain(
            401,
            r#"{"error":{"message":"Incorrect API key provided"}}"#,
            "sk-abc",
        );
        assert_eq!(kind, "failed");
        assert!(text.contains("make a new one"), "{text}");
        assert!(text.contains("Incorrect API key provided"), "{text}");
    }

    #[test]
    fn a_bad_request_about_the_key_is_a_refusal() {
        let (kind, text) = explain(
            400,
            r#"{"error":{"code":400,"message":"API key not valid. Please pass a valid API key."}}"#,
            "AIzaWrong",
        );
        assert_eq!(kind, "failed");
        assert!(text.contains("looks like a Google key"), "{text}");
        assert_eq!(
            explain(400, r#"{"error":{"message":"bad json"}}"#, "sk-abc").0,
            "unsure"
        );
    }

    #[test]
    fn money_problems_fail_and_rate_limits_are_unsure() {
        assert_eq!(explain(402, "", "sk-abc").0, "failed");
        assert_eq!(explain(429, "", "sk-abc").0, "unsure");
        assert_eq!(explain(503, "", "sk-abc").0, "unsure");
        assert_eq!(explain(404, "", "sk-abc").0, "unsure");
    }

    #[test]
    fn pasting_slips_are_caught() {
        assert!(key_shape_problem("sk-abc def").is_some());
        assert!(key_shape_problem("\"sk-abc\"").is_some());
        assert!(key_shape_problem("sk-abc").is_none());
    }

    #[test]
    fn hosts_are_read_from_addresses() {
        assert_eq!(
            host_of("https://api.openai.com/v1/models"),
            "api.openai.com"
        );
        assert_eq!(host_of("https://example.com?key=1"), "example.com");
    }
}
