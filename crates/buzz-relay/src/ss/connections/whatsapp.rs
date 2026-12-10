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
//! cannot be reached. A failing number is named in the order that helps most: not connected first,
//! then quality, then the webhook.
//!
//! Cost shape: one Graph call and one `EXISTS` read per number every 15 minutes. The read is
//! `whatsapp_messages WHERE community_id AND connection_id AND state IN (...) AND updated_at > now() -
//! 24h LIMIT 1`. No index covers `connection_id` with a time, so on a silent number Postgres reads
//! the company's message rows once (see `postgres_whatsapp_cost_at_ten_times_size`, which measures
//! it at 10x size). A user never waits on it: it runs in the scheduler, and a manual check is rate
//! limited by the connections framework.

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
}

/// Where the numbers and the webhook evidence come from (Colony's tables in production).
#[async_trait]
pub trait NumberSource: Send + Sync {
    /// The numbers to check: just `only` when given, every number of the company otherwise.
    async fn numbers(&self, only: Option<Uuid>) -> Result<Vec<Number>, SourceError>;
    /// Whether a verified webhook event for the number arrived within `hours`.
    async fn recent_event(&self, number: Uuid, hours: i64) -> bool;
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
            _ => return failed("number_not_connected"),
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
            let heard = self
                .source
                .recent_event(number.id, WEBHOOK_WINDOW_HOURS)
                .await
                || self.webhook.round_trip(number).await;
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
            .map_err(|_| SourceError::Unavailable)?;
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

    async fn recent_event(&self, number: Uuid, hours: i64) -> bool {
        let found: Result<bool, sqlx::Error> = sqlx::query_scalar(RECENT_EVENT_SQL)
            .bind(SS_COMMUNITY_ID)
            .bind(number)
            .bind(hours.to_string())
            .fetch_one(&self.pool)
            .await;
        found.unwrap_or_else(|error| {
            tracing::warn!(%error, "could not read recent whatsapp webhook events");
            false
        })
    }
}

/// An inbound message or a delivery status written by the webhook handler in the last N hours.
pub const RECENT_EVENT_SQL: &str = "SELECT EXISTS (SELECT 1 FROM whatsapp_messages \
     WHERE community_id = $1 AND connection_id = $2 \
       AND state IN ('received', 'delivered', 'read') \
       AND updated_at > now() - ($3 || ' hours')::interval)";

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
    }

    impl Fixed {
        fn one() -> Self {
            Self {
                numbers: vec![(id(1), "1001".to_owned())],
                recent: vec![id(1)],
                asked: Mutex::new(Vec::new()),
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
        async fn recent_event(&self, number: Uuid, _hours: i64) -> bool {
            self.recent.contains(&number)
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

    #[test]
    fn the_kind_is_whatsapp_business() {
        let probe = Arc::new(Probe(true, Mutex::new(0)));
        let check = WhatsappCheck::new(Arc::new(Unreachable), Arc::new(Fixed::one()), probe);
        assert_eq!(check.kind(), ConnectionKind::WhatsappBusiness);
    }
}

/// Postgres proofs for the "a verified webhook event in the last 24 hours" read (P1-T17).
#[cfg(test)]
mod postgres_tests {
    use std::time::Instant;

    use sqlx::Row;
    use uuid::Uuid;

    use super::{RECENT_EVENT_SQL, SS_COMMUNITY_ID};
    use crate::ss::test_support::TestApp;

    /// Seeds `contacts` contacts with `per_contact` messages each on `other`, all in `state`, all old.
    async fn seed(t: &TestApp, other: Uuid, contacts: i64, per_contact: i64) {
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
             SELECT $1, gen_random_uuid(), (27000000000 + c)::text, 'in', 'received', $2, \
                    now() - interval '3 days', now() - interval '3 days' \
             FROM generate_series(1, $3) c, generate_series(1, $4) m",
        )
        .bind(SS_COMMUNITY_ID)
        .bind(other)
        .bind(contacts)
        .bind(per_contact)
        .execute(&t.db.owner)
        .await
        .expect("seed messages");
    }

    async fn recent(t: &TestApp, number: Uuid) -> bool {
        sqlx::query_scalar(RECENT_EVENT_SQL)
            .bind(SS_COMMUNITY_ID)
            .bind(number)
            .bind("24")
            .fetch_one(&t.db.app)
            .await
            .expect("read")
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
    /// number. Without the `updated_at` bound an old message would hide a silent number; without
    /// the `connection_id` test another number's traffic would hide it.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn recent_event_is_per_number_and_bounded_to_24_hours() {
        let t = TestApp::new().await;
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        insert(&t, a, "27600000001", "received", "30 hours").await;
        assert!(!recent(&t, a).await, "an event 30 hours old is silence");
        insert(&t, a, "27600000002", "queued", "1 hour").await;
        assert!(
            !recent(&t, a).await,
            "an outbound queue state is not a webhook event"
        );
        insert(&t, b, "27600000003", "received", "1 hour").await;
        assert!(
            !recent(&t, a).await,
            "another number's event is not this number's"
        );
        assert!(recent(&t, b).await);
        insert(&t, a, "27600000004", "delivered", "2 hours").await;
        assert!(recent(&t, a).await);
    }

    /// Speed (10x size): 5,000 contacts and 50,000 messages of other numbers; the number under
    /// test is silent, which is the worst case (nothing to stop the scan early). The planner has
    /// no `(community_id, connection_id, updated_at)` index, so this prints the plan and the time,
    /// and fails over one second.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn recent_event_stays_under_a_second_at_ten_times_the_size() {
        let t = TestApp::new().await;
        seed(&t, Uuid::new_v4(), 5_000, 10).await;
        sqlx::query("ANALYZE whatsapp_messages")
            .execute(&t.db.owner)
            .await
            .expect("analyze");
        let silent = Uuid::new_v4();
        // The statement is the constant above behind a fixed prefix; the values are bound.
        let explain = format!("EXPLAIN (ANALYZE, BUFFERS) {RECENT_EVENT_SQL}");
        let rows = sqlx::query(sqlx::AssertSqlSafe(explain))
            .bind(SS_COMMUNITY_ID)
            .bind(silent)
            .bind("24")
            .fetch_all(&t.db.owner)
            .await
            .expect("explain");
        let plan: Vec<String> = rows.iter().map(|r| r.get::<String, _>(0)).collect();
        println!("{}", plan.join("\n"));
        let started = Instant::now();
        assert!(!recent(&t, silent).await);
        let took = started.elapsed();
        println!("silent number, 50,000 messages: {took:?}");
        assert!(took.as_millis() < 1000, "took {took:?}");
    }
}
