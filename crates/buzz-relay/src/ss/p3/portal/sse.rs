//! Live events for the owner portal: server-sent events from Redis.
//!
//! The server tells an open portal page "something changed" (a message arrived, a payment went
//! through, the website went live) so the page can refetch, instead of the owner refreshing. An
//! event is a nudge, not the record: the page always rereads the real data, so a missed event
//! costs a refresh, never a wrong number.
//!
//! How it works. Any relay machine calls [`portal_events::publish`]; that is one Redis `PUBLISH`
//! on `ss:portal:ev:{business_id}`. Every relay machine keeps one Redis connection subscribed to
//! the pattern `ss:portal:ev:*` (an [`EventHub`]) and hands each message to the open streams on
//! that machine, which keep only their own business's. So two machines both deliver, and the
//! cost is one connection per machine, not one per open page.
//!
//! A stream belongs to a session or a preview token. It is refused (401) without one, it checks
//! every 10 seconds that the credential still stands and ends when it does not (a sign-out ends
//! the stream), and it sends a comment line every 25 seconds so proxies keep it open.
//!
//! Cost shape: publish is one Redis command. Delivery is a broadcast to the streams on a machine
//! (each compares one id). A stream makes one credential lookup every 10 seconds, so 500 open
//! pages are about 50 primary key lookups a second at most.

use std::convert::Infallible;
use std::sync::{Arc, Once};
use std::time::Duration;

use async_trait::async_trait;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::stream::StreamExt;
use serde_json::{json, Value};
use tokio::sync::broadcast;
use tokio::time::Instant;
use uuid::Uuid;

/// The start of every event channel; the business id follows.
pub const CHANNEL_PREFIX: &str = "ss:portal:ev:";

/// How often an idle stream sends a comment line.
pub const HEARTBEAT: Duration = Duration::from_secs(25);

/// How often an open stream checks that its credential still stands.
pub const SESSION_RECHECK: Duration = Duration::from_secs(10);

/// Events a slow reader may fall behind by before its stream is closed (it reconnects).
const HUB_CAPACITY: usize = 1024;

/// The largest event this code publishes, in bytes of JSON.
pub const MAX_PAYLOAD_BYTES: usize = 8 * 1024;

/// The largest Redis message a relay machine will read off a portal channel, in bytes. Larger
/// than [`MAX_PAYLOAD_BYTES`] so a message from a newer relay still reads, and fixed so the
/// 1,024-event buffer ([`HUB_CAPACITY`]) is bounded in bytes (64 MiB at the very most) whatever
/// else publishes on `ss:portal:ev:*`.
pub const MAX_INCOMING_BYTES: usize = 64 * 1024;

/// The Redis channel for one business.
pub fn channel_for(business_id: Uuid) -> String {
    format!("{CHANNEL_PREFIX}{}", business_id.as_hyphenated())
}

/// An event name: 1 to 40 characters of a-z, 0-9, underscore, dot and hyphen. Anything else
/// could break the event stream's line format.
pub fn valid_kind(kind: &str) -> bool {
    !kind.is_empty()
        && kind.len() <= 40
        && kind.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b'-')
        })
}

/// Publishing events, for the tasks that cause them.
pub mod portal_events {
    use serde_json::{json, Value};
    use uuid::Uuid;

    use super::{channel_for, valid_kind, MAX_PAYLOAD_BYTES};

    /// Why an event was not published.
    #[derive(Debug, thiserror::Error)]
    pub enum PublishError {
        /// The event name is not 1 to 40 of a-z, 0-9, underscore, dot, hyphen.
        #[error("event kind {0:?} is not allowed")]
        BadKind(String),
        /// The payload is larger than 8 KiB of JSON.
        #[error("event payload is {0} bytes, the limit is {MAX_PAYLOAD_BYTES}")]
        TooLarge(usize),
        /// Redis refused or could not be reached. The caller decides whether that matters: an
        /// event is a nudge, and the page rereads the real data on its next visit.
        #[error("redis: {0}")]
        Redis(String),
    }

    /// Tell every open portal page of `business_id` that `kind` happened, with `payload` (small
    /// JSON the page may use to refetch the right thing). Returns how many relay machines'
    /// subscribers received it. One Redis command.
    ///
    /// The payload carries ids only (a thread id, an invoice id), never personal or money
    /// details: the same stream is open to anyone holding a forwarded preview link for that
    /// business, so an event is a nudge to refetch through the real, permissioned API, never the
    /// data itself.
    pub async fn publish(
        redis: &deadpool_redis::Pool,
        business_id: Uuid,
        kind: &str,
        payload: &Value,
    ) -> Result<i64, PublishError> {
        if !valid_kind(kind) {
            return Err(PublishError::BadKind(kind.to_owned()));
        }
        let body = json!({"kind": kind, "payload": payload}).to_string();
        if body.len() > MAX_PAYLOAD_BYTES {
            return Err(PublishError::TooLarge(body.len()));
        }
        let mut conn = redis
            .get()
            .await
            .map_err(|e| PublishError::Redis(e.to_string()))?;
        redis::cmd("PUBLISH")
            .arg(channel_for(business_id))
            .arg(body)
            .query_async(&mut *conn)
            .await
            .map_err(|e| PublishError::Redis(e.to_string()))
    }
}

/// One event for one business.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalEvent {
    /// The business whose pages should hear it.
    pub business_id: Uuid,
    /// The event name (`valid_kind`).
    pub kind: String,
    /// The payload as one line of JSON.
    pub data: String,
}

/// Read a Redis message into an event. `None` for anything this code did not write: another
/// channel shape, a message over [`MAX_INCOMING_BYTES`], bad JSON, a bad name.
pub fn parse_message(channel: &str, payload: &str) -> Option<PortalEvent> {
    if payload.len() > MAX_INCOMING_BYTES {
        return None;
    }
    let business_id = Uuid::parse_str(channel.strip_prefix(CHANNEL_PREFIX)?).ok()?;
    let value: Value = serde_json::from_str(payload).ok()?;
    let kind = value.get("kind")?.as_str()?;
    if !valid_kind(kind) {
        return None;
    }
    let data = value.get("payload").unwrap_or(&Value::Null).to_string();
    Some(PortalEvent {
        business_id,
        kind: kind.to_owned(),
        data,
    })
}

/// The events one relay machine has heard, shared by all its open streams.
#[derive(Debug, Clone)]
pub struct EventHub {
    tx: broadcast::Sender<Arc<PortalEvent>>,
}

impl Default for EventHub {
    fn default() -> Self {
        Self::new()
    }
}

impl EventHub {
    /// An empty hub.
    pub fn new() -> Self {
        Self {
            tx: broadcast::channel(HUB_CAPACITY).0,
        }
    }

    /// Hand an event to every open stream on this machine (none is fine).
    pub fn deliver(&self, event: PortalEvent) {
        let _ = self.tx.send(Arc::new(event));
    }

    fn subscribe(&self) -> broadcast::Receiver<Arc<PortalEvent>> {
        self.tx.subscribe()
    }

    /// Keep one Redis connection subscribed to every portal channel and deliver what arrives.
    /// It reconnects with a growing wait (1 second doubling to 30) for as long as the relay
    /// runs; events sent while it was down are lost, which is safe because pages reread data.
    pub fn spawn_redis_listener(&self, redis_url: String) -> tokio::task::JoinHandle<()> {
        let hub = self.clone();
        tokio::spawn(async move {
            let mut wait = Duration::from_secs(1);
            loop {
                match listen_once(&hub, &redis_url).await {
                    Ok(()) => {
                        tracing::warn!("portal events: redis stream ended, reconnecting");
                        wait = Duration::from_secs(1);
                    }
                    Err(error) => {
                        tracing::error!(%error, "portal events: redis error, reconnecting");
                    }
                }
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(30));
            }
        })
    }
}

async fn listen_once(hub: &EventHub, redis_url: &str) -> Result<(), redis::RedisError> {
    let client = redis::Client::open(redis_url)?;
    let (mut sink, mut stream) = client.get_async_pubsub().await?.split();
    sink.psubscribe(format!("{CHANNEL_PREFIX}*")).await?;
    tracing::info!("portal events: subscribed to {CHANNEL_PREFIX}*");
    while let Some(message) = stream.next().await {
        let Ok(payload) = message.get_payload::<String>() else {
            continue;
        };
        if let Some(event) = parse_message(message.get_channel_name(), &payload) {
            hub.deliver(event);
        }
    }
    Ok(())
}

/// Who an open stream belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalCaller {
    /// The business whose events the stream may carry.
    pub business_id: Uuid,
    /// Opaque handle the identity source uses to recheck the credential (a session id, a token
    /// hash). Never sent to the page.
    pub credential: String,
}

/// Where a request's credential is checked: an owner session cookie or a preview token header.
///
/// The accounts task (sessions) and the previews task (tokens) implement this one trait and
/// register it in [`super::super::routes`]. Until then [`NoIdentity`] stands in and every stream
/// is refused: the route fails closed.
#[async_trait]
pub trait PortalIdentity: Send + Sync + 'static {
    /// Who is asking, from the request's cookie or `X-Preview-Token` header. `None` for no
    /// credential, an unknown one, an expired one, a revoked one.
    async fn resolve(&self, headers: &HeaderMap) -> Option<PortalCaller>;

    /// Whether `caller`'s credential still stands (not signed out, not expired, not revoked).
    async fn is_still_valid(&self, caller: &PortalCaller) -> bool;
}

/// The identity source before sessions exist: nobody is signed in.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoIdentity;

#[async_trait]
impl PortalIdentity for NoIdentity {
    async fn resolve(&self, _headers: &HeaderMap) -> Option<PortalCaller> {
        None
    }

    async fn is_still_valid(&self, _caller: &PortalCaller) -> bool {
        false
    }
}

/// Everything the events route needs.
#[derive(Clone)]
pub struct SseState {
    hub: EventHub,
    identity: Arc<dyn PortalIdentity>,
    redis_url: Option<String>,
    listener: Arc<Once>,
}

impl SseState {
    /// A route state with its own hub. `redis_url` starts the listener on the first stream;
    /// `None` runs without Redis (tests feed the hub by hand).
    pub fn new(identity: Arc<dyn PortalIdentity>, redis_url: Option<String>) -> Self {
        Self::with_hub(EventHub::new(), identity, redis_url)
    }

    /// As [`SseState::new`] with a hub the caller already holds.
    pub fn with_hub(
        hub: EventHub,
        identity: Arc<dyn PortalIdentity>,
        redis_url: Option<String>,
    ) -> Self {
        Self {
            hub,
            identity,
            redis_url,
            listener: Arc::new(Once::new()),
        }
    }

    /// The hub this state delivers from.
    pub fn hub(&self) -> &EventHub {
        &self.hub
    }

    /// Start the Redis listener once, on the first request, inside the running runtime.
    fn ensure_listener(&self) {
        if let Some(url) = &self.redis_url {
            self.listener.call_once(|| {
                self.hub.spawn_redis_listener(url.clone());
            });
        }
    }
}

/// `GET /api/ss/portal/events`.
pub fn router(state: SseState) -> Router {
    Router::new()
        .route("/api/ss/portal/events", get(events))
        .with_state(state)
}

fn signed_out() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({"error": "signed_out", "message": "Sign in to continue."})),
    )
        .into_response()
}

async fn events(State(state): State<SseState>, headers: HeaderMap) -> Response {
    state.ensure_listener();
    let Some(caller) = state.identity.resolve(&headers).await else {
        return signed_out();
    };
    // Subscribe after the credential check and before the first byte goes out, so an event
    // published once the page has its answer is never missed.
    let receiver = state.hub.subscribe();
    let recheck = tokio::time::interval_at(Instant::now() + SESSION_RECHECK, SESSION_RECHECK);
    let stream = futures_util::stream::unfold(
        StreamState {
            receiver,
            identity: Arc::clone(&state.identity),
            caller,
            recheck,
            opened: false,
        },
        next_frame,
    );
    let mut response = Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(HEARTBEAT).text("heartbeat"))
        .into_response();
    // Tell nginx style proxies not to hold the stream back.
    response
        .headers_mut()
        .insert("x-accel-buffering", HeaderValue::from_static("no"));
    response
}

struct StreamState {
    receiver: broadcast::Receiver<Arc<PortalEvent>>,
    identity: Arc<dyn PortalIdentity>,
    caller: PortalCaller,
    recheck: tokio::time::Interval,
    opened: bool,
}

/// The next frame of a stream, or `None` to close it: when the credential stops standing, when
/// the reader fell too far behind (it reconnects and rereads), or when the hub is gone.
async fn next_frame(mut s: StreamState) -> Option<(Result<Event, Infallible>, StreamState)> {
    if !s.opened {
        s.opened = true;
        return Some((Ok(Event::default().comment("connected")), s));
    }
    loop {
        tokio::select! {
            received = s.receiver.recv() => match received {
                Ok(event) if event.business_id == s.caller.business_id => {
                    let frame = Event::default().event(&event.kind).data(&event.data);
                    return Some((Ok(frame), s));
                }
                Ok(_) => continue,
                Err(_) => return None,
            },
            _ = s.recheck.tick() => {
                if !s.identity.is_still_valid(&s.caller).await {
                    return None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_are_plain_words() {
        for good in [
            "message.new",
            "payment_paid",
            "site-live",
            "a",
            &"a".repeat(40),
        ] {
            assert!(valid_kind(good), "{good}");
        }
        for bad in ["", "Message", "a b", "a\nb", "a:b", &"a".repeat(41), "x\r"] {
            assert!(!valid_kind(bad), "{bad:?}");
        }
    }

    #[test]
    fn messages_are_read_back_or_ignored() {
        let id = Uuid::from_u128(7);
        let channel = channel_for(id);
        assert_eq!(channel, "ss:portal:ev:00000000-0000-0000-0000-000000000007");
        let event = parse_message(&channel, r#"{"kind":"message.new","payload":{"n":1}}"#)
            .expect("a good message");
        assert_eq!(event.business_id, id);
        assert_eq!(event.kind, "message.new");
        assert_eq!(event.data, r#"{"n":1}"#);

        assert!(parse_message("ss:portal:ev:not-a-uuid", r#"{"kind":"a"}"#).is_none());
        assert!(parse_message("other:channel", r#"{"kind":"a"}"#).is_none());
        assert!(parse_message(&channel, "not json").is_none());
        assert!(parse_message(&channel, r#"{"kind":"Bad Kind"}"#).is_none());
        assert!(parse_message(&channel, r#"{"payload":{}}"#).is_none());
        // A message over the incoming limit is dropped, one at the limit is read.
        let pad = |len: usize| {
            let head = r#"{"kind":"a","payload":{"x":""#;
            let tail = r#""}}"#;
            format!("{head}{}{tail}", "x".repeat(len - head.len() - tail.len()))
        };
        assert!(parse_message(&channel, &pad(MAX_INCOMING_BYTES)).is_some());
        assert!(parse_message(&channel, &pad(MAX_INCOMING_BYTES + 1)).is_none());
        // No payload reads as null, which is one line.
        assert_eq!(
            parse_message(&channel, r#"{"kind":"a"}"#).map(|e| e.data),
            Some("null".to_owned())
        );
    }
}
