//! OpenCode's free models, listed by name in the cloud model menu.
//!
//! The source of truth is OpenCode's own Zen model list. The relay reads it on a
//! bounded schedule and keeps the last good answer, so a failed, empty or
//! oversized reply never empties the menu. The one model the machine image pins
//! (`boot::OPENCODE_FREE_MODEL`) is always present, so the menu is never empty
//! of OpenCode even before the first fetch lands. Nothing here runs at startup
//! time: the refresher is a spawned task and the first fetch happens in it.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use buzz_core::agent_placement::is_valid_cloud_model;
use serde_json::Value;
use tokio::task::JoinHandle;

use super::boot::OPENCODE_FREE_MODEL;

/// Prefix of a cloud model value that names an OpenCode model.
pub const MODEL_PREFIX: &str = "opencode/";
/// OpenCode's public Zen model list.
pub const ZEN_MODELS_URL: &str = "https://opencode.ai/zen/v1/models";
/// Time between successful refreshes.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// Time before trying again after a failed or empty refresh.
pub const RETRY_INTERVAL: Duration = Duration::from_secs(15 * 60);
/// Longest a fetch may take, connect and body together.
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
/// Most bytes of a list reply that are read. The live list is about 140 KB.
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Most live models kept besides the pinned one.
const MAX_LIVE_MODELS: usize = 32;

/// Whether a cloud model value names an OpenCode model.
pub fn is_opencode_model(model: &str) -> bool {
    model.starts_with(MODEL_PREFIX)
}

/// Why a list could not be read.
#[derive(Debug, PartialEq, Eq)]
pub struct FetchError(pub String);

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a refresh did.
#[derive(Debug, PartialEq, Eq)]
pub enum RefreshOutcome {
    /// The list was replaced; carries how many live models it holds.
    Updated(usize),
    /// The fetch failed or answered nothing usable; the previous list stays.
    Kept,
}

/// The live OpenCode free models, shared by every request.
#[derive(Debug, Default)]
pub struct OpenCodeModels {
    live: RwLock<Vec<String>>,
}

impl OpenCodeModels {
    /// A list holding only the pinned model.
    pub fn new() -> Self {
        Self::default()
    }

    /// Every OpenCode cloud model that may be chosen, as `opencode/<id>`: the
    /// pinned model first, then the live free models in OpenCode's own order.
    pub fn models(&self) -> Vec<String> {
        let live = self
            .live
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        std::iter::once(OPENCODE_FREE_MODEL.to_owned())
            .chain(
                live.iter()
                    .filter(|model| model.as_str() != OPENCODE_FREE_MODEL)
                    .cloned(),
            )
            .collect()
    }

    /// Whether `model` is a listed OpenCode model (the pinned one always is).
    pub fn contains(&self, model: &str) -> bool {
        model == OPENCODE_FREE_MODEL
            || self
                .live
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .any(|listed| listed == model)
    }

    /// The model a machine should run for a stored cloud model value. An
    /// OpenCode model OpenCode no longer lists falls back to the pinned one, so
    /// a retired model never leaves an agent unable to boot.
    pub fn resolve(&self, model: &str) -> String {
        if is_opencode_model(model) && !self.contains(model) {
            tracing::warn!(
                model,
                "OpenCode no longer lists this model; booting the pinned one"
            );
            return OPENCODE_FREE_MODEL.to_owned();
        }
        model.to_owned()
    }

    fn replace(&self, models: Vec<String>) {
        *self
            .live
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = models;
    }

    /// Applies one fetch result. A failure or an empty list keeps the previous
    /// list: the menu only ever changes to a list that was read in full.
    pub async fn refresh_with<F>(&self, fetch: F) -> RefreshOutcome
    where
        F: std::future::Future<Output = Result<Vec<String>, FetchError>>,
    {
        match fetch.await {
            Ok(models) if !models.is_empty() => {
                let count = models.len();
                self.replace(models);
                RefreshOutcome::Updated(count)
            }
            Ok(_) => {
                tracing::warn!("OpenCode model list had no free models; keeping the last list");
                RefreshOutcome::Kept
            }
            Err(error) => {
                tracing::warn!(%error, "OpenCode model list not refreshed; keeping the last list");
                RefreshOutcome::Kept
            }
        }
    }

    /// Fetches `url` and applies the result.
    pub async fn refresh(&self, client: &reqwest::Client, url: &str) -> RefreshOutcome {
        self.refresh_with(fetch_free_models(client, url)).await
    }
}

/// Extracts the free chat models from a Zen list reply, as `opencode/<id>`.
///
/// Free means the id ends in `-free`, or the list prices both input and output
/// at zero. Non-chat entries (embeddings, images, decisions) are skipped, and an
/// entry whose id could not be a model value is skipped on its own.
pub fn parse_free_models(body: &[u8]) -> Result<Vec<String>, FetchError> {
    let listing: Value = serde_json::from_slice(body)
        .map_err(|error| FetchError(format!("list is not JSON: {error}")))?;
    let entries = listing
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| FetchError("list has no data array".to_owned()))?;
    let mut models: Vec<String> = Vec::new();
    for entry in entries {
        let Some(id) = entry.get("id").and_then(Value::as_str) else {
            continue;
        };
        let kind = entry.get("type").and_then(Value::as_str);
        if kind.is_some_and(|kind| kind != "chat") {
            continue;
        }
        if !id.ends_with("-free") && !priced_at_zero(entry) {
            continue;
        }
        let model = format!("{MODEL_PREFIX}{id}");
        if !is_valid_cloud_model(&model) || models.contains(&model) {
            continue;
        }
        models.push(model);
        if models.len() == MAX_LIVE_MODELS {
            break;
        }
    }
    Ok(models)
}

/// Whether the entry lists a price of exactly zero for both input and output.
fn priced_at_zero(entry: &Value) -> bool {
    let price = |direction: &str| {
        entry
            .pointer(&format!("/cost/text/{direction}/price"))
            .and_then(Value::as_f64)
    };
    price("input") == Some(0.0) && price("output") == Some(0.0)
}

/// Reads `url` with a bounded body and returns its free models.
pub async fn fetch_free_models(
    client: &reqwest::Client,
    url: &str,
) -> Result<Vec<String>, FetchError> {
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|error| FetchError(format!("request failed: {error}")))?;
    if !response.status().is_success() {
        return Err(FetchError(format!(
            "list answered {}",
            response.status().as_u16()
        )));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_BODY_BYTES as u64)
    {
        return Err(FetchError("list is larger than the size cap".to_owned()));
    }
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| FetchError(format!("body failed: {error}")))?
    {
        if body.len() + chunk.len() > MAX_BODY_BYTES {
            return Err(FetchError("list is larger than the size cap".to_owned()));
        }
        body.extend_from_slice(&chunk);
    }
    parse_free_models(&body)
}

/// The client for list fetches: bounded time, no redirects.
pub fn build_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(FETCH_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("static OpenCode model list HTTP client configuration")
}

/// Time to wait after a refresh before the next one.
pub fn next_delay(outcome: &RefreshOutcome) -> Duration {
    match outcome {
        RefreshOutcome::Updated(_) => REFRESH_INTERVAL,
        RefreshOutcome::Kept => RETRY_INTERVAL,
    }
}

/// Starts the refresher. The first fetch runs inside the task, so startup never
/// waits on OpenCode.
pub fn spawn_refresher(models: Arc<OpenCodeModels>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let client = build_client();
        loop {
            let outcome = models.refresh(&client, ZEN_MODELS_URL).await;
            if let RefreshOutcome::Updated(count) = &outcome {
                tracing::info!(count, "OpenCode free model list refreshed");
            }
            tokio::time::sleep(next_delay(&outcome)).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::{routing::get, Router};

    use super::*;

    /// Shaped like the live Zen list: free and paid chat models, plus entries of
    /// other kinds.
    fn zen_body() -> String {
        serde_json::json!({
            "object": "list",
            "data": [
                {"id": "big-pickle", "type": "chat",
                 "cost": {"text": {"input": {"price": 0}, "output": {"price": 0}}}},
                {"id": "mimo-v2.6-flash-free", "type": "chat",
                 "cost": {"text": {"input": {"price": 0}, "output": {"price": 0}}}},
                {"id": "deepseek-v4.1-flash-free", "type": "chat"},
                {"id": "claude-sonnet-5-5", "type": "chat",
                 "cost": {"text": {"input": {"price": 2}, "output": {"price": 10}}}},
                {"id": "jev-1.13-free", "type": "decision"},
                {"id": "text-embedding-3-small", "type": "embedding",
                 "cost": {"text": {"input": {"price": 0.02}, "output": {"price": 0}}}},
                {"id": "gpt-live-1", "type": "realtime"},
                {"id": "bad id with spaces-free", "type": "chat"},
                {"no_id": true},
                {"id": "mimo-v2.6-flash-free", "type": "chat"},
            ]
        })
        .to_string()
    }

    #[test]
    fn only_free_chat_models_are_listed_by_name() {
        let models = parse_free_models(zen_body().as_bytes()).expect("parse");
        assert_eq!(
            models,
            vec![
                "opencode/big-pickle",
                "opencode/mimo-v2.6-flash-free",
                "opencode/deepseek-v4.1-flash-free",
            ],
            "free by price or by -free, chat only, no paid, no duplicates, no bad ids"
        );
    }

    #[test]
    fn the_live_list_shape_is_read_without_trusting_extra_fields() {
        assert!(parse_free_models(b"not json").is_err());
        assert!(parse_free_models(br#"{"data": "nope"}"#).is_err());
        assert_eq!(
            parse_free_models(br#"{"data": []}"#).expect("empty list"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_list_is_capped() {
        let data: Vec<Value> = (0..100)
            .map(|n| serde_json::json!({"id": format!("m{n}-free"), "type": "chat"}))
            .collect();
        let body = serde_json::json!({ "data": data }).to_string();
        assert_eq!(
            parse_free_models(body.as_bytes()).expect("parse").len(),
            MAX_LIVE_MODELS
        );
    }

    #[tokio::test]
    async fn the_pinned_model_is_always_listed_even_before_a_fetch() {
        let models = OpenCodeModels::new();
        assert_eq!(models.models(), vec![OPENCODE_FREE_MODEL]);
        assert!(models.contains(OPENCODE_FREE_MODEL));
        assert!(!models.contains("opencode/big-pickle"));
        models
            .refresh_with(async { Ok(vec!["opencode/big-pickle".to_owned()]) })
            .await;
        assert_eq!(
            models.models(),
            vec![OPENCODE_FREE_MODEL, "opencode/big-pickle"]
        );
        // A list that drops the pinned model still shows it, once, first.
        models
            .refresh_with(async {
                Ok(vec![
                    "opencode/big-pickle".to_owned(),
                    OPENCODE_FREE_MODEL.to_owned(),
                ])
            })
            .await;
        assert_eq!(
            models.models(),
            vec![OPENCODE_FREE_MODEL, "opencode/big-pickle"]
        );
    }

    #[tokio::test]
    async fn a_model_opencode_dropped_boots_the_pinned_one() {
        let models = OpenCodeModels::new();
        models
            .refresh_with(async { Ok(vec!["opencode/big-pickle".to_owned()]) })
            .await;
        assert_eq!(models.resolve("opencode/big-pickle"), "opencode/big-pickle");
        assert_eq!(models.resolve("opencode/gone-free"), OPENCODE_FREE_MODEL);
        assert_eq!(models.resolve("colony-free"), "colony-free");
        assert_eq!(
            models.resolve("deepseek/deepseek-v4.1-flash"),
            "deepseek/deepseek-v4.1-flash"
        );
    }

    /// What the server answers, switched by the test between fetches.
    #[derive(Clone, Copy)]
    enum Reply {
        Good,
        ServerError,
        Garbage,
        Empty,
        TooBig,
    }

    async fn serve(reply: Arc<AtomicUsize>) -> String {
        let app = Router::new().route(
            "/zen/v1/models",
            get(move || {
                let reply = Arc::clone(&reply);
                async move {
                    match reply.load(Ordering::SeqCst) {
                        0 => (axum::http::StatusCode::OK, zen_body()),
                        1 => (axum::http::StatusCode::INTERNAL_SERVER_ERROR, String::new()),
                        2 => (
                            axum::http::StatusCode::OK,
                            "<html>not json</html>".to_owned(),
                        ),
                        3 => (axum::http::StatusCode::OK, r#"{"data":[]}"#.to_owned()),
                        _ => (
                            axum::http::StatusCode::OK,
                            format!(r#"{{"data":[],"pad":"{}"}}"#, "x".repeat(MAX_BODY_BYTES)),
                        ),
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move {
            axum::serve(listener, app).await.expect("serve");
        });
        format!("http://{address}/zen/v1/models")
    }

    fn set(reply: &AtomicUsize, to: Reply) {
        reply.store(to as usize, Ordering::SeqCst);
    }

    /// The production fetch and apply path: after a good list, every kind of bad
    /// answer leaves that list in place.
    #[tokio::test]
    async fn failed_model_list_fetch_keeps_the_last_good_list() {
        let reply = Arc::new(AtomicUsize::new(Reply::Good as usize));
        let url = serve(Arc::clone(&reply)).await;
        let client = build_client();
        let models = OpenCodeModels::new();

        assert_eq!(
            models.refresh(&client, &url).await,
            RefreshOutcome::Updated(3)
        );
        let good = models.models();
        assert_eq!(
            good,
            vec![
                OPENCODE_FREE_MODEL,
                "opencode/big-pickle",
                "opencode/mimo-v2.6-flash-free"
            ]
        );

        for bad in [
            Reply::ServerError,
            Reply::Garbage,
            Reply::Empty,
            Reply::TooBig,
        ] {
            set(&reply, bad);
            assert_eq!(
                models.refresh(&client, &url).await,
                RefreshOutcome::Kept,
                "reply {}",
                bad as usize
            );
            assert_eq!(models.models(), good, "reply {}", bad as usize);
        }

        // An unreachable host is a failure too.
        assert_eq!(
            models
                .refresh(&client, "http://127.0.0.1:9/zen/v1/models")
                .await,
            RefreshOutcome::Kept
        );
        assert_eq!(models.models(), good);

        // And the list recovers on the next good answer.
        set(&reply, Reply::Good);
        assert_eq!(
            models.refresh(&client, &url).await,
            RefreshOutcome::Updated(3)
        );
    }

    #[tokio::test]
    async fn with_no_list_ever_read_only_the_pinned_model_is_offered() {
        let reply = Arc::new(AtomicUsize::new(Reply::ServerError as usize));
        let url = serve(reply).await;
        let models = OpenCodeModels::new();
        assert_eq!(
            models.refresh(&build_client(), &url).await,
            RefreshOutcome::Kept
        );
        assert_eq!(models.models(), vec![OPENCODE_FREE_MODEL]);
    }

    #[test]
    fn a_failed_refresh_retries_sooner_than_a_good_one() {
        assert_eq!(next_delay(&RefreshOutcome::Updated(3)), REFRESH_INTERVAL);
        assert_eq!(next_delay(&RefreshOutcome::Kept), RETRY_INTERVAL);
        assert!(RETRY_INTERVAL < REFRESH_INTERVAL);
    }
}
