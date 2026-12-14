//! The WhatsApp Business health check (P1-T17): an adapter over Colony's WhatsApp numbers.
//!
//! The access tokens never leave Colony's sealed tables (`whatsapp_connections`, sealed under the
//! account key). Signal Story's own row for this kind only says which Colony number to look at:
//! `ss_connections.config.connection_id` (one number) or nothing (every number of the company).
//!
//! For each number the check does two things:
//!
//! 1. Graph `GET /{phone-number-id}?fields=status,quality_rating,verified_name,display_phone_number`
//!    (through Colony's [`GraphApi`]) must answer, the status must be `CONNECTED`, and the quality
//!    must not be `RED`.
//! 2. A verified webhook event must have arrived in the last 24 hours (an inbound message or a
//!    delivery status written by Colony's webhook handler), or a test event sent to the number's own
//!    webhook address must come back accepted. The test event is signed with the number's app secret
//!    and carries no messages, so it changes nothing.
//!
//! Codes: `number_not_connected`, `quality_red`, `webhook_silent`, plus `unreachable` when Meta
//! cannot be reached and `check_failed` when the database cannot answer. A failing number is named in the order that helps most: not connected first,
//! then quality, then the webhook.
//!
//! Cost shape: one Graph call per number every 15 minutes, and ONE database read for all the
//! numbers together ([`RECENT_EVENTS_SQL`]): `unnest` of the number ids, each probing the partial
//! index `whatsapp_messages_connection_recent_event` (migration 1009) for one row. The read is
//! per check, not per number, and costs one index probe per number whatever the size of the message
//! log (measured at 3,000,000 messages in `postgres_tests`). A user never waits on it: it runs in the
//! scheduler, and a manual check is rate limited by the connections framework. A database that
//! cannot answer fails the check with `check_failed`; it is never read as "no event arrived".

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use buzz_core::tenant::SS_COMMUNITY_ID;
use hmac::{Hmac, KeyInit, Mac};
use serde_json::{json, Value};
use sha2::Sha256;
use sqlx::PgPool;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::probe::{self, Reply};
use super::{CheckResult, ConnectionKind, HealthCheck};
use crate::whatsapp::graph::{GraphApi, GraphError, ReqwestGraph};

/// The variable that moves the Graph calls (tests and canary stubs). Unset means Meta's own address.
pub const BASE_VAR: &str = "SS_WHATSAPP_API_BASE";
/// Meta's Graph address.
pub const DEFAULT_BASE: &str = "https://graph.facebook.com";
/// How long a webhook event counts as recent.
pub const WEBHOOK_WINDOW_HOURS: i64 = 24;

/// One of Colony's numbers, with its secrets opened for the length of one check.
pub struct Number {
    /// Colony's connection id (the one in the webhook address).
    pub id: Uuid,
    /// Meta's phone number id.
    pub phone_number_id: String,
    /// The access token.
    pub token: Zeroizing<String>,
    /// The app secret that signs Meta's webhook calls.
    pub app_secret: Zeroizing<String>,
}

/// Why the numbers could not be read.
#[derive(Debug, PartialEq, Eq)]
pub enum SourceError {
    /// The account key is missing or a token could not be opened.
    Unavailable,
    /// The database could not answer.
    Database,
}

/// Where the numbers and the webhook evidence come from (Colony's tables in production).
#[async_trait]
pub trait NumberSource: Send + Sync {
    /// The numbers to check: just `only` when given, every number of the company otherwise.
    async fn numbers(&self, only: Option<Uuid>) -> Result<Vec<Number>, SourceError>;
    /// The numbers (of `numbers`) for which a verified webhook event arrived within `hours`, in
    /// one read. An error is an error: it is never an empty answer.
    async fn recent_events(
        &self,
        numbers: &[Uuid],
        hours: i64,
    ) -> Result<HashSet<Uuid>, SourceError>;
}

/// Sends a signed test event to a number's own webhook address.
#[async_trait]
pub trait WebhookProbe: Send + Sync {
    /// `true` when the address accepted the signed test event.
    async fn round_trip(&self, number: &Number) -> bool;
}

/// The WhatsApp check.
pub struct WhatsappCheck {
    graph: Arc<dyn GraphApi>,
    source: Arc<dyn NumberSource>,
    webhook: Arc<dyn WebhookProbe>,
}

impl WhatsappCheck {
    /// A check over these parts.
    pub fn new(
        graph: Arc<dyn GraphApi>,
        source: Arc<dyn NumberSource>,
        webhook: Arc<dyn WebhookProbe>,
    ) -> Self {
        Self {
            graph,
            source,
            webhook,
        }
    }

    /// The deployed check over Colony's tables and Meta's Graph.
    pub fn from_state(state: &crate::state::AppState) -> Arc<dyn HealthCheck> {
        let base = probe::base_from_env(BASE_VAR, DEFAULT_BASE);
        let graph: Arc<dyn GraphApi> = match &base {
            Some(base) => Arc::new(ReqwestGraph::with_base(base)),
            // A bad override fails closed: nothing is asked of Meta, every number reads "unreachable".
            None => Arc::new(Unreachable),
        };
        let source = ColonyNumbers {
            db: state.db.clone(),
            pool: state.db.ss_writer_pool().clone(),
            kek: state
                .config
                .accounts
                .account_kek()
                .map(|kek| Zeroizing::new(*kek)),
        };
        let webhook = SelfPost {
            origin: state.config.ss.public_origin.clone(),
        };
        Arc::new(Self::new(graph, Arc::new(source), Arc::new(webhook)))
    }
}

fn failed(code: &str) -> CheckResult {
    CheckResult::Failed {
        code: code.to_owned(),
    }
}

#[async_trait]
impl HealthCheck for WhatsappCheck {
    fn kind(&self) -> ConnectionKind {
        ConnectionKind::WhatsappBusiness
    }

    async fn check(&self, _secret: Option<&str>, config: &Value) -> CheckResult {
        // The row's own key is not used: the tokens stay in Colony's sealed tables.
        let only = match config.get("connection_id") {
            None | Some(Value::Null) => None,
            Some(Value::String(id)) => match Uuid::parse_str(id.trim()) {
                Ok(id) => Some(id),
                Err(_) => return failed("number_not_connected"),
            },
            Some(_) => return failed("number_not_connected"),
        };
        let numbers = match self.source.numbers(only).await {
            Ok(numbers) if !numbers.is_empty() => numbers,
            Err(SourceError::Database) => return failed("check_failed"),
            _ => return failed("number_not_connected"),
        };
        // One read for every number, before any Graph call.
        let ids: Vec<Uuid> = numbers.iter().map(|number| number.id).collect();
        let heard_recently = match self.source.recent_events(&ids, WEBHOOK_WINDOW_HOURS).await {
            Ok(heard) => heard,
            Err(_) => return failed("check_failed"),
        };

        let mut not_connected = false;
        let mut unreachable = false;
        let mut red = false;
        let mut silent = false;
        let mut summaries = Vec::with_capacity(numbers.len());
        for number in &numbers {
            let info = match self
                .graph
                .get_phone_info(&number.token, &number.phone_number_id)
                .await
            {
                Ok(info) => info,
                Err(GraphError::Rejected { .. }) => {
                    not_connected = true;
                    continue;
                }
                Err(GraphError::Unavailable(_)) => {
                    unreachable = true;
                    continue;
                }
            };
            let status = info.status.as_deref().unwrap_or_default();
            let quality = info.quality_rating.as_deref().unwrap_or("UNKNOWN");
            if !status.eq_ignore_ascii_case("CONNECTED") {
                not_connected = true;
                continue;
            }
            if quality.eq_ignore_ascii_case("RED") {
                red = true;
            }
            let heard =
                heard_recently.contains(&number.id) || self.webhook.round_trip(number).await;
            if !heard {
                silent = true;
            }
            summaries.push(json!({
                "id": number.id,
                "quality": quality.to_ascii_lowercase(),
                "webhook": heard,
            }));
        }
        if not_connected {
            return failed("number_not_connected");
        }
        if unreachable {
            return failed("unreachable");
        }
        if red {
            return failed("quality_red");
        }
        if silent {
            return failed("webhook_silent");
        }
        CheckResult::Ok {
            detail: json!({ "numbers": summaries }),
        }
    }
}

/// A Graph that answers nothing (the base address override was refused).
struct Unreachable;

#[async_trait]
impl GraphApi for Unreachable {
    async fn get_phone_info(
        &self,
        _token: &str,
        _phone_number_id: &str,
    ) -> Result<crate::whatsapp::graph::PhoneInfo, GraphError> {
        Err(GraphError::Unavailable("base_url_invalid".to_owned()))
    }
    async fn set_webhook_override(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: &str,
    ) -> Result<(), GraphError> {
        Err(GraphError::Unavailable("base_url_invalid".to_owned()))
    }
    async fn clear_webhook_override(&self, _: &str, _: &str) -> Result<(), GraphError> {
        Err(GraphError::Unavailable("base_url_invalid".to_owned()))
    }
    async fn subscribe_app(&self, _: &str, _: &str) -> Result<(), GraphError> {
        Err(GraphError::Unavailable("base_url_invalid".to_owned()))
    }
    async fn list_templates(
        &self,
        _: &str,
        _: &str,
    ) -> Result<Vec<crate::whatsapp::graph::RemoteTemplate>, GraphError> {
        Err(GraphError::Unavailable("base_url_invalid".to_owned()))
    }
    async fn get_waba_health(
        &self,
        _: &str,
        _: &str,
    ) -> Result<crate::whatsapp::graph::WabaHealth, GraphError> {
        Err(GraphError::Unavailable("base_url_invalid".to_owned()))
    }
    async fn migrate_message_templates(
        &self,
        _: &str,
        _: &str,
        _: &str,
        _: usize,
    ) -> Result<crate::whatsapp::graph::TemplateMigration, GraphError> {
        Err(GraphError::Unavailable("base_url_invalid".to_owned()))
    }
    async fn list_phone_numbers(
        &self,
        _: &str,
        _: &str,
    ) -> Result<Vec<crate::whatsapp::graph::RemotePhoneNumber>, GraphError> {
        Err(GraphError::Unavailable("base_url_invalid".to_owned()))
    }
    async fn send(
        &self,
        _: &str,
        _: &str,
        _: &crate::whatsapp::graph::SendRequest,
    ) -> Result<String, GraphError> {
        Err(GraphError::Unavailable("base_url_invalid".to_owned()))
    }
    async fn media_info(
        &self,
        _: &str,
        _: &str,
    ) -> Result<crate::whatsapp::graph::MediaInfo, GraphError> {
        Err(GraphError::Unavailable("base_url_invalid".to_owned()))
    }
    async fn download_media(
        &self,
        _: &str,
        _: &str,
        _: u64,
    ) -> Result<Vec<u8>, crate::whatsapp::graph::DownloadError> {
        Err(crate::whatsapp::graph::DownloadError::Graph(
            GraphError::Unavailable("base_url_invalid".to_owned()),
        ))
    }
}

/// Colony's numbers and message rows.
struct ColonyNumbers {
    db: buzz_db::Db,
    pool: PgPool,
    kek: Option<Zeroizing<[u8; 32]>>,
}

#[async_trait]
impl NumberSource for ColonyNumbers {
    async fn numbers(&self, only: Option<Uuid>) -> Result<Vec<Number>, SourceError> {
        let kek = self.kek.as_deref().ok_or(SourceError::Unavailable)?;
        let community = buzz_core::tenant::CommunityId::from_uuid(SS_COMMUNITY_ID);
        let connections = self
            .db
            .whatsapp_list_connections(community)
            .await
            .map_err(|error| {
                tracing::warn!(%error, "could not read the whatsapp numbers");
                SourceError::Database
            })?;
        let mut numbers = Vec::new();
        for connection in connections
            .iter()
            .filter(|connection| only.is_none_or(|id| id == connection.id))
        {
            let (token, app_secret) =
                crate::whatsapp::connect::open_secrets(kek, SS_COMMUNITY_ID, connection)
                    .map_err(|_| SourceError::Unavailable)?;
            numbers.push(Number {
                id: connection.id,
                phone_number_id: connection.phone_number_id.clone(),
                token,
                app_secret,
            });
        }
        Ok(numbers)
    }

    async fn recent_events(
        &self,
        numbers: &[Uuid],
        hours: i64,
    ) -> Result<HashSet<Uuid>, SourceError> {
        let hours = i32::try_from(hours).map_err(|_| SourceError::Database)?;
        let heard: Vec<Uuid> = sqlx::query_scalar(RECENT_EVENTS_SQL)
            .bind(SS_COMMUNITY_ID)
            .bind(numbers)
            .bind(hours)
            .fetch_all(&self.pool)
            .await
            .map_err(|error| {
                tracing::warn!(%error, "could not read recent whatsapp webhook events");
                SourceError::Database
            })?;
        Ok(heard.into_iter().collect())
    }
}

/// The numbers (of `$2`) that had an inbound message or a delivery status written by the webhook
/// handler in the last `$3` hours. Set-based: `unnest` makes one row per number and each row is one
/// probe of `whatsapp_messages_connection_recent_event` (the `state IN` list is the index
/// predicate, so the planner can use it). `$1` is the company.
pub const RECENT_EVENTS_SQL: &str = "SELECT n.id FROM unnest($2::uuid[]) AS n(id) \
     WHERE EXISTS (SELECT 1 FROM whatsapp_messages m \
                   WHERE m.community_id = $1 AND m.connection_id = n.id \
                     AND m.state IN ('received', 'delivered', 'read') \
                     AND m.updated_at > now() - make_interval(hours => $3))";

/// Posts a signed, empty test event to the number's own webhook address.
struct SelfPost {
    origin: Option<String>,
}

/// The body of the test event: Meta's envelope with no entries, which Colony's handler accepts and
/// does nothing with.
pub const TEST_EVENT: &str = r#"{"object":"whatsapp_business_account","entry":[]}"#;

/// The `X-Hub-Signature-256` value for `body` under `app_secret`.
pub fn sign(app_secret: &str, body: &[u8]) -> String {
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(app_secret.as_bytes()) else {
        // HMAC takes a key of any length, so this does not happen; an empty value is refused by the receiver.
        return String::new();
    };
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

#[async_trait]
impl WebhookProbe for SelfPost {
    async fn round_trip(&self, number: &Number) -> bool {
        let Some(origin) = self.origin.as_deref() else {
            return false;
        };
        let Some(origin) = probe::valid_base(origin.trim_end_matches('/')) else {
            return false;
        };
        let Some(client) = probe::client(Duration::from_secs(10)) else {
            return false;
        };
        let url = format!("{origin}/hooks/whatsapp/{}", number.id);
        let request = client
            .post(url)
            .header("content-type", "application/json")
            .header(
                "x-hub-signature-256",
                sign(&number.app_secret, TEST_EVENT.as_bytes()),
            )
            .body(TEST_EVENT);
        matches!(
            probe::send(request).await,
            Reply::Answered { status: 200, .. }
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::ss::connections::probe::mock::{self, Answer};

    const TOKEN: &str = "EAAG-test-access-token-0000";
    const SECRET: &str = "app-secret-for-tests";

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    struct Fixed {
        numbers: Vec<(Uuid, String)>,
        recent: Vec<Uuid>,
        asked: Mutex<Vec<Option<Uuid>>>,
        /// How many times the recent-event read ran.
        reads: Mutex<usize>,
        /// The database is down.
        broken: bool,
    }

    impl Fixed {
        fn one() -> Self {
            Self {
                numbers: vec![(id(1), "1001".to_owned())],
                recent: vec![id(1)],
                asked: Mutex::new(Vec::new()),
                reads: Mutex::new(0),
                broken: false,
            }
        }
    }

    #[async_trait]
    impl NumberSource for Fixed {
        async fn numbers(&self, only: Option<Uuid>) -> Result<Vec<Number>, SourceError> {
            self.asked.lock().unwrap().push(only);
            Ok(self
                .numbers
                .iter()
                .filter(|(number, _)| only.is_none_or(|id| id == *number))
                .map(|(number, phone)| Number {
                    id: *number,
                    phone_number_id: phone.clone(),
                    token: Zeroizing::new(TOKEN.to_owned()),
                    app_secret: Zeroizing::new(SECRET.to_owned()),
                })
                .collect())
        }
        async fn recent_events(
            &self,
            numbers: &[Uuid],
            _hours: i64,
        ) -> Result<HashSet<Uuid>, SourceError> {
            *self.reads.lock().unwrap() += 1;
            if self.broken {
                return Err(SourceError::Database);
            }
            Ok(numbers
                .iter()
                .filter(|number| self.recent.contains(number))
                .copied()
                .collect())
        }
    }

    struct Probe(bool, Mutex<usize>);

    #[async_trait]
    impl WebhookProbe for Probe {
        async fn round_trip(&self, _number: &Number) -> bool {
            *self.1.lock().unwrap() += 1;
            self.0
        }
    }

    fn phone(status: &str, quality: &str) -> Answer {
        Answer::json(
            200,
            json!({
                "id": "1001", "status": status, "quality_rating": quality,
                "verified_name": "Signal Story", "display_phone_number": "+27 60 000 0000"
            }),
        )
    }

    async fn check_with(
        base: &str,
        source: Fixed,
        round_trip: bool,
    ) -> (WhatsappCheck, Arc<Probe>, Arc<Fixed>) {
        let probe = Arc::new(Probe(round_trip, Mutex::new(0)));
        let source = Arc::new(source);
        (
            WhatsappCheck::new(
                Arc::new(ReqwestGraph::with_base(base)),
                source.clone(),
                probe.clone(),
            ),
            probe,
            source,
        )
    }

    #[tokio::test]
    async fn a_connected_green_number_with_a_recent_event_is_healthy() {
        let (base, mock) = mock::start().await;
        mock.on("GET /v23.0/1001", phone("CONNECTED", "GREEN"));
        let (check, probe, _) = check_with(&base, Fixed::one(), false).await;
        let result = check.check(None, &json!({})).await;
        assert!(matches!(result, CheckResult::Ok { .. }), "{result:?}");
        assert_eq!(
            *probe.1.lock().unwrap(),
            0,
            "no test event when a real one arrived"
        );
        let seen = mock.requests();
        assert_eq!(seen.len(), 1);
        assert!(
            seen[0]
                .uri
                .contains("fields=display_phone_number,verified_name,quality_rating,status")
                || seen[0].uri.contains(
                    "fields=display_phone_number%2Cverified_name%2Cquality_rating%2Cstatus"
                )
        );
    }

    #[tokio::test]
    async fn a_number_that_is_not_connected_is_number_not_connected() {
        let (base, mock) = mock::start().await;
        mock.on("GET /v23.0/1001", phone("DISCONNECTED", "GREEN"));
        let (check, _, _) = check_with(&base, Fixed::one(), true).await;
        assert_eq!(
            check.check(None, &json!({})).await,
            failed("number_not_connected")
        );
    }

    #[tokio::test]
    async fn a_token_meta_turns_away_is_number_not_connected() {
        let (base, mock) = mock::start().await;
        mock.on(
            "GET /v23.0/1001",
            Answer::json(
                401,
                json!({"error": {"code": 190, "message": "Invalid OAuth access token"}}),
            ),
        );
        let (check, _, _) = check_with(&base, Fixed::one(), true).await;
        assert_eq!(
            check.check(None, &json!({})).await,
            failed("number_not_connected")
        );
    }

    #[tokio::test]
    async fn a_red_quality_is_quality_red() {
        let (base, mock) = mock::start().await;
        mock.on("GET /v23.0/1001", phone("CONNECTED", "RED"));
        let (check, _, _) = check_with(&base, Fixed::one(), true).await;
        assert_eq!(check.check(None, &json!({})).await, failed("quality_red"));
    }

    #[tokio::test]
    async fn yellow_and_unknown_quality_still_pass() {
        let (base, mock) = mock::start().await;
        mock.on("GET /v23.0/1001", phone("CONNECTED", "YELLOW"));
        let (check, _, _) = check_with(&base, Fixed::one(), true).await;
        assert!(matches!(
            check.check(None, &json!({})).await,
            CheckResult::Ok { .. }
        ));
    }

    #[tokio::test]
    async fn no_recent_event_and_no_test_round_trip_is_webhook_silent() {
        let (base, mock) = mock::start().await;
        mock.on("GET /v23.0/1001", phone("CONNECTED", "GREEN"));
        let mut source = Fixed::one();
        source.recent.clear();
        let (check, probe, _) = check_with(&base, source, false).await;
        assert_eq!(
            check.check(None, &json!({})).await,
            failed("webhook_silent")
        );
        assert_eq!(*probe.1.lock().unwrap(), 1, "the test event was tried");
    }

    #[tokio::test]
    async fn a_test_round_trip_stands_in_for_a_recent_event() {
        let (base, mock) = mock::start().await;
        mock.on("GET /v23.0/1001", phone("CONNECTED", "GREEN"));
        let mut source = Fixed::one();
        source.recent.clear();
        let (check, probe, _) = check_with(&base, source, true).await;
        assert!(matches!(
            check.check(None, &json!({})).await,
            CheckResult::Ok { .. }
        ));
        assert_eq!(*probe.1.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn every_number_is_checked_and_the_worst_problem_is_named() {
        let (base, mock) = mock::start().await;
        mock.on("GET /v23.0/1001", phone("CONNECTED", "RED"));
        mock.on("GET /v23.0/1002", phone("DISCONNECTED", "GREEN"));
        let mut source = Fixed::one();
        source.numbers.push((id(2), "1002".to_owned()));
        source.recent.push(id(2));
        let (check, _, _) = check_with(&base, source, true).await;
        assert_eq!(
            check.check(None, &json!({})).await,
            failed("number_not_connected")
        );
        assert_eq!(
            mock.count("GET"),
            2,
            "the second number was still asked about"
        );
    }

    #[tokio::test]
    async fn config_connection_id_limits_the_check_to_that_number() {
        let (base, mock) = mock::start().await;
        mock.on("GET /v23.0/1001", phone("CONNECTED", "GREEN"));
        mock.on("GET /v23.0/1002", phone("DISCONNECTED", "GREEN"));
        let mut source = Fixed::one();
        source.numbers.push((id(2), "1002".to_owned()));
        let (check, _, source) = check_with(&base, source, true).await;
        let config = json!({"connection_id": id(1).to_string()});
        assert!(matches!(
            check.check(None, &config).await,
            CheckResult::Ok { .. }
        ));
        assert_eq!(mock.count("GET"), 1);
        assert_eq!(source.asked.lock().unwrap().clone(), vec![Some(id(1))]);
    }

    #[tokio::test]
    async fn a_bad_or_unknown_connection_id_is_number_not_connected_without_asking_meta() {
        let (base, mock) = mock::start().await;
        let (check, _, _) = check_with(&base, Fixed::one(), true).await;
        for config in [
            json!({"connection_id": "not-a-uuid"}),
            json!({"connection_id": 7}),
            json!({"connection_id": id(99).to_string()}),
        ] {
            assert_eq!(
                check.check(None, &config).await,
                failed("number_not_connected")
            );
        }
        assert!(mock.requests().is_empty());
    }

    #[tokio::test]
    async fn no_numbers_at_all_is_number_not_connected() {
        let (base, _mock) = mock::start().await;
        let mut source = Fixed::one();
        source.numbers.clear();
        let (check, _, _) = check_with(&base, source, true).await;
        assert_eq!(
            check.check(None, &json!({})).await,
            failed("number_not_connected")
        );
    }

    #[tokio::test]
    async fn an_outage_is_unreachable_and_the_token_is_never_in_a_url() {
        let (base, mock) = mock::start().await;
        mock.on("GET /v23.0/1001", Answer::json(503, json!({})));
        let (check, _, _) = check_with(&base, Fixed::one(), true).await;
        assert_eq!(check.check(None, &json!({})).await, failed("unreachable"));
        for seen in mock.requests() {
            assert!(!seen.uri.contains(TOKEN) && !seen.body.contains(TOKEN));
        }
    }

    #[test]
    fn the_test_event_is_signed_with_the_app_secret() {
        let header = sign(SECRET, TEST_EVENT.as_bytes());
        assert!(crate::whatsapp::policy::verify_signature(
            SECRET.as_bytes(),
            TEST_EVENT.as_bytes(),
            Some(&header)
        ));
        assert!(!crate::whatsapp::policy::verify_signature(
            b"another secret",
            TEST_EVENT.as_bytes(),
            Some(&header)
        ));
    }

    #[tokio::test]
    async fn the_self_post_goes_to_the_numbers_own_webhook_with_a_valid_signature() {
        let (origin, mock) = mock::start().await;
        let path = format!("POST /hooks/whatsapp/{}", id(1));
        mock.on(&path, Answer::json(200, json!({"ok": true})));
        let probe = SelfPost {
            origin: Some(origin),
        };
        let number = Number {
            id: id(1),
            phone_number_id: "1001".to_owned(),
            token: Zeroizing::new(TOKEN.to_owned()),
            app_secret: Zeroizing::new(SECRET.to_owned()),
        };
        assert!(probe.round_trip(&number).await);
        let seen = mock.requests();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].body, TEST_EVENT);
        assert!(!seen[0].uri.contains(TOKEN) && !seen[0].body.contains(TOKEN));
        // An answer other than 200 (a rejected signature, say) is not a round trip.
        mock.on(&path, Answer::json(401, json!({})));
        assert!(!probe.round_trip(&number).await);
        // No public address means no test event.
        assert!(!SelfPost { origin: None }.round_trip(&number).await);
    }

    /// Guard (R154): the 24 hour read is one statement for all the numbers, not one per number.
    /// Without the batch a company with 20 numbers would run 20 reads every 15 minutes.
    #[tokio::test]
    async fn the_webhook_read_runs_once_for_all_the_numbers() {
        let (base, mock) = mock::start().await;
        let mut source = Fixed::one();
        for n in 2..=5u128 {
            let phone_id = format!("100{n}");
            mock.on(
                &format!("GET /v23.0/{phone_id}"),
                phone("CONNECTED", "GREEN"),
            );
            source.numbers.push((id(n), phone_id));
            source.recent.push(id(n));
        }
        mock.on("GET /v23.0/1001", phone("CONNECTED", "GREEN"));
        let (check, probe, source) = check_with(&base, source, false).await;
        assert!(matches!(
            check.check(None, &json!({})).await,
            CheckResult::Ok { .. }
        ));
        assert_eq!(
            *source.reads.lock().unwrap(),
            1,
            "one read for five numbers"
        );
        assert_eq!(*probe.1.lock().unwrap(), 0);
    }

    /// Guard (R154, DB errors propagate): a database that cannot answer is a failed check, never
    /// "no event arrived" (which would send a test event and could even read as silence).
    #[tokio::test]
    async fn a_database_that_cannot_answer_fails_the_check_and_asks_nothing_of_meta() {
        let (base, mock) = mock::start().await;
        mock.on("GET /v23.0/1001", phone("CONNECTED", "GREEN"));
        let mut source = Fixed::one();
        source.broken = true;
        let (check, probe, _) = check_with(&base, source, true).await;
        assert_eq!(check.check(None, &json!({})).await, failed("check_failed"));
        assert!(mock.requests().is_empty());
        assert_eq!(*probe.1.lock().unwrap(), 0);
    }

    #[test]
    fn the_kind_is_whatsapp_business() {
        let probe = Arc::new(Probe(true, Mutex::new(0)));
        let check = WhatsappCheck::new(Arc::new(Unreachable), Arc::new(Fixed::one()), probe);
        assert_eq!(check.kind(), ConnectionKind::WhatsappBusiness);
    }
}

/// Postgres proofs for the "a verified webhook event in the last 24 hours" read (P1-T17, R154).
#[cfg(test)]
mod postgres_tests {
    use std::time::Instant;

    use sqlx::Row;
    use uuid::Uuid;

    use super::{NumberSource, RECENT_EVENTS_SQL, SS_COMMUNITY_ID};
    use crate::ss::test_support::TestApp;

    /// Seeds `contacts` contacts and `messages` inbound messages spread over them for `other`, all
    /// old (3 days), in the same shape the webhook handler writes. Set-based, one statement each.
    async fn seed(t: &TestApp, other: Uuid, contacts: i64, messages: i64) {
        sqlx::query(
            "INSERT INTO whatsapp_contacts (community_id, wa_id) \
             SELECT $1, (27000000000 + g)::text FROM generate_series(1, $2) g",
        )
        .bind(SS_COMMUNITY_ID)
        .bind(contacts)
        .execute(&t.db.owner)
        .await
        .expect("seed contacts");
        sqlx::query(
            "INSERT INTO whatsapp_messages \
               (community_id, id, wa_id, direction, state, connection_id, created_at, updated_at) \
             SELECT $1, gen_random_uuid(), (27000000000 + 1 + (g % $3))::text, \
                    CASE WHEN g % 3 = 0 THEN 'out' ELSE 'in' END, \
                    (ARRAY['received', 'delivered', 'read', 'queued', 'sent'])[1 + g % 5], \
                    $2, now() - interval '3 days' - (g % 1000) * interval '1 minute', \
                    now() - interval '3 days' - (g % 1000) * interval '1 minute' \
             FROM generate_series(1, $4) g",
        )
        .bind(SS_COMMUNITY_ID)
        .bind(other)
        .bind(contacts)
        .bind(messages)
        .execute(&t.db.owner)
        .await
        .expect("seed messages");
    }

    async fn heard(t: &TestApp, numbers: &[Uuid]) -> Vec<Uuid> {
        let mut heard: Vec<Uuid> = sqlx::query_scalar(RECENT_EVENTS_SQL)
            .bind(SS_COMMUNITY_ID)
            .bind(numbers)
            .bind(24_i32)
            .fetch_all(&t.db.app)
            .await
            .expect("read");
        heard.sort();
        heard
    }

    async fn insert(t: &TestApp, number: Uuid, wa: &str, state: &str, age: &str) {
        sqlx::query(
            "INSERT INTO whatsapp_contacts (community_id, wa_id) VALUES ($1, $2) \
             ON CONFLICT DO NOTHING",
        )
        .bind(SS_COMMUNITY_ID)
        .bind(wa)
        .execute(&t.db.owner)
        .await
        .expect("contact");
        sqlx::query(
            "INSERT INTO whatsapp_messages \
               (community_id, id, wa_id, direction, state, connection_id, created_at, updated_at) \
             VALUES ($1, gen_random_uuid(), $2, 'in', $3, $4, now() - $5::interval, \
                     now() - $5::interval)",
        )
        .bind(SS_COMMUNITY_ID)
        .bind(wa)
        .bind(state)
        .bind(number)
        .bind(age)
        .execute(&t.db.owner)
        .await
        .expect("message");
    }

    /// Guard: only an inbound message or a status in the last 24 hours counts, and only for that
    /// number, and the answer for several numbers is right in one read. Without the `updated_at`
    /// bound an old message would hide a silent number; without the `connection_id` join another
    /// number's traffic would hide it; without the state list a queued send would count.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn recent_events_are_per_number_and_bounded_to_24_hours() {
        let t = TestApp::new().await;
        let (a, b, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        insert(&t, a, "27600000001", "received", "30 hours").await;
        assert!(heard(&t, &[a]).await.is_empty(), "30 hours old is silence");
        insert(&t, a, "27600000002", "queued", "1 hour").await;
        assert!(
            heard(&t, &[a]).await.is_empty(),
            "an outbound queue state is not a webhook event"
        );
        insert(&t, b, "27600000003", "received", "1 hour").await;
        assert!(
            heard(&t, &[a]).await.is_empty(),
            "another number's event is not this number's"
        );
        insert(&t, c, "27600000004", "read", "23 hours").await;
        assert_eq!(heard(&t, &[a, b, c]).await, {
            let mut want = vec![b, c];
            want.sort();
            want
        });
        insert(&t, a, "27600000005", "delivered", "2 hours").await;
        let mut all = vec![a, b, c];
        all.sort();
        assert_eq!(heard(&t, &[a, b, c]).await, all);
        assert!(heard(&t, &[]).await.is_empty());
    }

    /// The batch through the production `NumberSource`, so the bound types and the hours conversion
    /// are the shipped ones.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn the_deployed_source_answers_with_the_set_of_numbers_that_were_heard() {
        let t = TestApp::new().await;
        let (loud, quiet) = (Uuid::new_v4(), Uuid::new_v4());
        insert(&t, loud, "27600000011", "received", "1 hour").await;
        insert(&t, quiet, "27600000012", "received", "40 hours").await;
        let source = super::ColonyNumbers {
            db: buzz_db::Db::from_pool(t.db.app.clone()),
            pool: t.db.app.clone(),
            kek: None,
        };
        let heard = source
            .recent_events(&[loud, quiet], 24)
            .await
            .expect("the read");
        assert!(
            heard.contains(&loud) && !heard.contains(&quiet),
            "{heard:?}"
        );
    }

    /// Speed at the size the coordinator named: 3,000,000 messages that belong to one number (a third
    /// are outbound, three of five states are webhook states, so about 1,800,000 rows of the partial
    /// index, all three days old), plus 1,000 fresh ones of other numbers. The 20 numbers probed are
    /// that heavy number, silent in the last 24 hours, and 19 that are not in the table at all: the
    /// heaviest silent case (nothing stops its probe early) and the empty one. EXPLAIN (ANALYZE,
    /// BUFFERS) is printed; the plan must use the partial index and have no sequential scan, and the
    /// whole read must finish in under 50 ms.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn the_webhook_read_is_one_index_probe_per_number_at_three_million_messages() {
        let t = TestApp::new().await;
        let heavy = Uuid::new_v4();
        seed(&t, heavy, 200_000, 3_000_000).await;
        // Some of the 3,000,000 belong to other numbers that did hear something today.
        sqlx::query(
            "INSERT INTO whatsapp_messages \
               (community_id, id, wa_id, direction, state, connection_id, created_at, updated_at) \
             SELECT $1, gen_random_uuid(), '27000000001', 'in', 'received', gen_random_uuid(), \
                    now(), now() FROM generate_series(1, 1000)",
        )
        .bind(SS_COMMUNITY_ID)
        .execute(&t.db.owner)
        .await
        .expect("recent traffic of other numbers");
        sqlx::query("VACUUM (ANALYZE) whatsapp_messages")
            .execute(&t.db.owner)
            .await
            .expect("vacuum analyze");
        let total: i64 = sqlx::query_scalar("SELECT count(*) FROM whatsapp_messages")
            .fetch_one(&t.db.owner)
            .await
            .expect("count");
        println!("whatsapp_messages rows: {total}");
        assert!(total >= 3_000_000);

        let old_rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM whatsapp_messages \
             WHERE connection_id = $1 AND state IN ('received', 'delivered', 'read')",
        )
        .bind(heavy)
        .fetch_one(&t.db.owner)
        .await
        .expect("count the heavy number's webhook rows");
        println!(
            "the heavy silent number has {old_rows} webhook-state rows, all older than 24 hours"
        );
        assert!(old_rows > 1_000_000, "{old_rows}");
        let mut numbers: Vec<Uuid> = (0..19).map(|_| Uuid::new_v4()).collect();
        numbers.push(heavy);
        // The statement is the constant above behind a fixed prefix; the values are bound.
        let explain = format!("EXPLAIN (ANALYZE, BUFFERS) {RECENT_EVENTS_SQL}");
        let mut best = u128::MAX;
        let mut plan = Vec::new();
        for _ in 0..3 {
            let rows = sqlx::query(sqlx::AssertSqlSafe(explain.clone()))
                .bind(SS_COMMUNITY_ID)
                .bind(&numbers)
                .bind(24_i32)
                .fetch_all(&t.db.app)
                .await
                .expect("explain");
            plan = rows.iter().map(|r| r.get::<String, _>(0)).collect();
            let execution = plan
                .iter()
                .find_map(|line| line.trim().strip_prefix("Execution Time: "))
                .and_then(|text| text.trim_end_matches(" ms").parse::<f64>().ok())
                .expect("an execution time");
            best = best.min((execution * 1000.0) as u128);
        }
        println!("{}", plan.join("\n"));
        println!("20 silent numbers (one with {old_rows} old rows), {total} messages: best execution {best} us");
        let joined = plan.join("\n");
        assert!(
            !joined.contains("Seq Scan on whatsapp_messages"),
            "a sequential scan of the message log:\n{joined}"
        );
        assert!(
            joined.contains("whatsapp_messages_connection_recent_event"),
            "the partial index is not used:\n{joined}"
        );
        let bar_us = (crate::ss::perf_bar::time_bar_ms(50.0) * 1000.0) as u128;
        assert!(best < bar_us, "{best} us (bar {bar_us} us)\n{joined}");

        // The wall clock a caller sees, over the real pool.
        let started = Instant::now();
        assert!(heard(&t, &numbers).await.is_empty());
        println!("wall clock over the pool: {:?}", started.elapsed());
    }
}
