//! Postgres-backed proofs of the production seams of WhatsApp outreach. Meta is never
//! reached: every Graph call goes to [`FakeGraph`].
//!
//! Each test names the guard it depends on; removing that guard makes the test fail.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::{to_bytes, Body};
use axum::http::{header, Request, StatusCode};
use axum::routing::get;
use axum::Router;
use chrono::{DateTime, Duration, TimeZone, Utc};
use hmac::{Hmac, KeyInit, Mac};
use nostr::{EventBuilder, Keys, Kind, Tag};
use serde_json::{json, Value};
use sha2::Sha256;
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};
use tower::ServiceExt;
use uuid::Uuid;

use buzz_core::business_records::{
    prospect_d_tag, PartyRecord, ProspectActivity, ProspectActivityKind, ProspectHead,
    ProspectQualification, ProspectRecordInput, ProspectStage, BUSINESS_RECORD_SCHEMA_VERSION,
};
use buzz_core::channel::MemberRole;
use buzz_core::company_cofounder::CofounderSettings;
use buzz_core::company_customers::{
    compute_customer_record, customer_d_tag, CustomerSource, ManualState, Milestone, MilestoneKind,
};
use buzz_core::kind::{
    KIND_CUSTOMER_HEAD, KIND_OUTREACH_LIST_HEAD, KIND_PROSPECT_HEAD, KIND_WHATSAPP_BATCH,
    KIND_WHATSAPP_BATCH_DECISION, KIND_WHATSAPP_CONTACT_UPDATE, KIND_WHATSAPP_SAFETY_ACTION,
    KIND_WHATSAPP_SEND_REQUEST, KIND_WHATSAPP_SETTINGS, KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY,
};
use buzz_core::outreach_lists::{
    outreach_list_d_tag, ListMember, ListSource, ListSourceKind, ListStatus, OutreachListHead,
};
use buzz_core::tenant::{CommunityId, TenantContext};
use buzz_core::whatsapp_stage::WhatsappStage;

use super::connect;
use super::graph::{
    DownloadError, GraphApi, GraphError, HealthEntity, HealthError, MediaInfo, PhoneInfo,
    RemotePhoneNumber, RemoteTemplate, SendRequest, TemplateMigration, WabaHealth,
};
use super::inbound::{load_lead_phone_lookup_paged, LeadPhoneMatch};
use super::media;
use super::not_contacted;
use super::numbers;
use super::sender;
use crate::handlers::ingest::{HttpAuthMethod, IngestAuth, IngestError, IngestResult};
use crate::state::AppState;

const KEK: [u8; 32] = [0x42; 32];
const APP_SECRET: &str = "test-app-secret-not-real";
const TOKEN: &str = "EAAB-test-token-not-real";
const PHONE_ID: &str = "1000001";
const WABA_ID: &str = "2000002";
const PHONE_ID_2: &str = "1000002";
const PHONE_ID_3: &str = "1000003";
const WABA_ID_2: &str = "2000003";

struct FakeGraph {
    pool: PgPool,
    sends: Mutex<Vec<SendRequest>>,
    send_results: Mutex<VecDeque<Result<(), GraphError>>>,
    verify_token: Mutex<Option<String>>,
    tokens_seen: Mutex<Vec<String>>,
    cleared: AtomicBool,
    sabotage_after_send: AtomicBool,
    reject_token: AtomicBool,
    hide_templates: AtomicBool,
    intro_body: Mutex<String>,
    media_info: Mutex<Result<MediaInfo, GraphError>>,
    media_download: Mutex<Result<Vec<u8>, DownloadError>>,
    /// What each phone number id reports, when it is not the default reading.
    phone_infos: Mutex<HashMap<String, PhoneInfo>>,
    /// Phone number ids whose token Meta refuses.
    rejected_phones: Mutex<HashSet<String>>,
    /// Phone number ids whose webhook override Meta refuses.
    refused_overrides: Mutex<HashSet<String>>,
    /// Phone number ids whose every send Meta refuses with this error.
    send_refusals: Mutex<HashMap<String, GraphError>>,
    /// The phone number id of every send, parallel to `sends`.
    send_phones: Mutex<Vec<String>>,
    /// `(phone number id, callback uri)` of every webhook override.
    overrides: Mutex<Vec<(String, String)>>,
    /// Phone number ids whose override was cleared.
    cleared_phones: Mutex<Vec<String>>,
    /// Accounts the app was subscribed to, in order.
    subscribed: Mutex<Vec<String>>,
    /// `(waba id, token)` of every phone number listing.
    listed: Mutex<Vec<(String, String)>>,
    /// What an account lists as its numbers.
    waba_numbers: Mutex<HashMap<String, Result<Vec<RemotePhoneNumber>, GraphError>>>,
    /// What an account lists as its templates, when it is not the default `intro`.
    waba_templates: Mutex<HashMap<String, Vec<RemoteTemplate>>>,
    /// What each account's health report says, when it is not AVAILABLE.
    waba_health: Mutex<HashMap<String, WabaHealth>>,
    /// `(destination, source, count)` of every template copy.
    migrations: Mutex<Vec<(String, String, usize)>>,
    /// When set, every template copy is refused with this error.
    migrate_refusal: Mutex<Option<GraphError>>,
}

impl FakeGraph {
    fn new(pool: PgPool) -> Self {
        Self {
            pool,
            sends: Mutex::new(Vec::new()),
            send_results: Mutex::new(VecDeque::new()),
            verify_token: Mutex::new(None),
            tokens_seen: Mutex::new(Vec::new()),
            cleared: AtomicBool::new(false),
            sabotage_after_send: AtomicBool::new(false),
            reject_token: AtomicBool::new(false),
            hide_templates: AtomicBool::new(false),
            intro_body: Mutex::new("Hi {{1}}, it is Sam from Horizon Labs.".into()),
            media_info: Mutex::new(Err(GraphError::Unavailable("no media scripted".into()))),
            media_download: Mutex::new(Err(DownloadError::Graph(GraphError::Unavailable(
                "no media scripted".into(),
            )))),
            phone_infos: Mutex::new(HashMap::new()),
            rejected_phones: Mutex::new(HashSet::new()),
            refused_overrides: Mutex::new(HashSet::new()),
            send_refusals: Mutex::new(HashMap::new()),
            send_phones: Mutex::new(Vec::new()),
            overrides: Mutex::new(Vec::new()),
            cleared_phones: Mutex::new(Vec::new()),
            subscribed: Mutex::new(Vec::new()),
            listed: Mutex::new(Vec::new()),
            waba_numbers: Mutex::new(HashMap::new()),
            waba_templates: Mutex::new(HashMap::new()),
            waba_health: Mutex::new(HashMap::new()),
            migrations: Mutex::new(Vec::new()),
            migrate_refusal: Mutex::new(None),
        }
    }

    /// The templates of an account that has no scripted list.
    fn default_templates(&self) -> Vec<RemoteTemplate> {
        vec![RemoteTemplate {
            name: "intro".into(),
            language: "en".into(),
            category: "MARKETING".into(),
            status: "APPROVED".into(),
            body: self.intro_body.lock().expect("intro body lock").clone(),
            buttons: json!([{"type": "QUICK_REPLY", "text": "Not interested"}]),
        }]
    }

    /// Script what an account's health report says.
    fn set_health(&self, waba_id: &str, overall: &str, errors: &[(i64, &str)]) {
        let entities = if errors.is_empty() && overall != "BLOCKED" {
            Vec::new()
        } else {
            vec![HealthEntity {
                entity_type: "WABA".into(),
                id: waba_id.to_string(),
                can_send_message: overall.to_string(),
                errors: errors
                    .iter()
                    .map(|(code, text)| HealthError {
                        code: *code,
                        description: (*text).to_string(),
                    })
                    .collect(),
            }]
        };
        self.waba_health.lock().expect("waba health lock").insert(
            waba_id.to_string(),
            WabaHealth {
                can_send_message: overall.to_string(),
                entities,
            },
        );
    }

    /// What Meta reports about one phone number from now on.
    fn set_phone(&self, phone_number_id: &str, display: &str, quality: &str) {
        self.phone_infos.lock().expect("phone infos lock").insert(
            phone_number_id.to_string(),
            PhoneInfo {
                display_phone_number: Some(display.to_string()),
                verified_name: Some("Horizon Labs".into()),
                quality_rating: Some(quality.to_string()),
                status: Some("CONNECTED".into()),
            },
        );
    }

    /// The phone number id of every send so far.
    fn send_phone_ids(&self) -> Vec<String> {
        self.send_phones.lock().expect("send phones lock").clone()
    }

    fn script_media(
        &self,
        info: Result<MediaInfo, GraphError>,
        download: Result<Vec<u8>, DownloadError>,
    ) {
        *self.media_info.lock().expect("media info lock") = info;
        *self.media_download.lock().expect("media download lock") = download;
    }

    fn script_sends(&self, results: Vec<Result<(), GraphError>>) {
        *self.send_results.lock().expect("send results lock") = results.into();
    }

    fn send_count(&self) -> usize {
        self.sends.lock().expect("sends lock").len()
    }

    fn verify_token(&self) -> String {
        self.verify_token
            .lock()
            .expect("verify token lock")
            .clone()
            .expect("connect set the webhook override")
    }
}

#[async_trait]
impl GraphApi for FakeGraph {
    async fn get_phone_info(
        &self,
        token: &str,
        phone_number_id: &str,
    ) -> Result<PhoneInfo, GraphError> {
        self.tokens_seen
            .lock()
            .expect("tokens lock")
            .push(token.to_string());
        if self.reject_token.load(Ordering::SeqCst)
            || self
                .rejected_phones
                .lock()
                .expect("rejected phones lock")
                .contains(phone_number_id)
        {
            return Err(GraphError::Rejected {
                http_status: 401,
                code: Some(190),
                message: "invalid token".into(),
            });
        }
        if let Some(info) = self
            .phone_infos
            .lock()
            .expect("phone infos lock")
            .get(phone_number_id)
        {
            return Ok(info.clone());
        }
        Ok(PhoneInfo {
            display_phone_number: Some("+27 82 000 0000".into()),
            verified_name: Some("Horizon Labs".into()),
            quality_rating: Some("GREEN".into()),
            status: Some("CONNECTED".into()),
        })
    }

    async fn set_webhook_override(
        &self,
        _token: &str,
        phone_number_id: &str,
        callback_uri: &str,
        verify_token: &str,
    ) -> Result<(), GraphError> {
        if self
            .refused_overrides
            .lock()
            .expect("refused overrides lock")
            .contains(phone_number_id)
        {
            return Err(GraphError::Rejected {
                http_status: 400,
                code: Some(100),
                message: "override refused".into(),
            });
        }
        *self.verify_token.lock().expect("verify token lock") = Some(verify_token.to_string());
        self.overrides
            .lock()
            .expect("overrides lock")
            .push((phone_number_id.to_string(), callback_uri.to_string()));
        Ok(())
    }

    async fn clear_webhook_override(
        &self,
        _token: &str,
        phone_number_id: &str,
    ) -> Result<(), GraphError> {
        self.cleared.store(true, Ordering::SeqCst);
        self.cleared_phones
            .lock()
            .expect("cleared phones lock")
            .push(phone_number_id.to_string());
        Ok(())
    }

    async fn subscribe_app(&self, _token: &str, waba_id: &str) -> Result<(), GraphError> {
        self.subscribed
            .lock()
            .expect("subscribed lock")
            .push(waba_id.to_string());
        Ok(())
    }

    async fn get_waba_health(&self, _token: &str, waba_id: &str) -> Result<WabaHealth, GraphError> {
        Ok(self
            .waba_health
            .lock()
            .expect("waba health lock")
            .get(waba_id)
            .cloned()
            .unwrap_or(WabaHealth {
                can_send_message: "AVAILABLE".into(),
                entities: Vec::new(),
            }))
    }

    async fn migrate_message_templates(
        &self,
        _token: &str,
        dest_waba_id: &str,
        source_waba_id: &str,
        count: usize,
    ) -> Result<TemplateMigration, GraphError> {
        self.migrations.lock().expect("migrations lock").push((
            dest_waba_id.to_string(),
            source_waba_id.to_string(),
            count,
        ));
        if let Some(error) = self.migrate_refusal.lock().expect("refusal lock").clone() {
            return Err(error);
        }
        let source = self
            .waba_templates
            .lock()
            .expect("waba templates lock")
            .get(source_waba_id)
            .cloned()
            .unwrap_or_else(|| self.default_templates());
        let migrated = source.len();
        self.waba_templates
            .lock()
            .expect("waba templates lock")
            .insert(dest_waba_id.to_string(), source);
        Ok(TemplateMigration {
            migrated,
            failed: 0,
        })
    }

    async fn list_phone_numbers(
        &self,
        token: &str,
        waba_id: &str,
    ) -> Result<Vec<RemotePhoneNumber>, GraphError> {
        self.listed
            .lock()
            .expect("listed lock")
            .push((waba_id.to_string(), token.to_string()));
        self.waba_numbers
            .lock()
            .expect("waba numbers lock")
            .get(waba_id)
            .cloned()
            .unwrap_or_else(|| Ok(Vec::new()))
    }

    async fn list_templates(
        &self,
        _token: &str,
        waba_id: &str,
    ) -> Result<Vec<RemoteTemplate>, GraphError> {
        if self.hide_templates.load(Ordering::SeqCst) {
            return Ok(Vec::new());
        }
        if let Some(templates) = self
            .waba_templates
            .lock()
            .expect("waba templates lock")
            .get(waba_id)
        {
            return Ok(templates.clone());
        }
        Ok(self.default_templates())
    }

    async fn send(
        &self,
        _token: &str,
        phone_number_id: &str,
        request: &SendRequest,
    ) -> Result<String, GraphError> {
        let wamid = {
            let mut sends = self.sends.lock().expect("sends lock");
            sends.push(request.clone());
            self.send_phones
                .lock()
                .expect("send phones lock")
                .push(phone_number_id.to_string());
            format!("wamid.FAKE{}", sends.len())
        };
        if let Some(error) = self
            .send_refusals
            .lock()
            .expect("send refusals lock")
            .get(phone_number_id)
        {
            return Err(error.clone());
        }
        if let Some(Err(error)) = self
            .send_results
            .lock()
            .expect("send results lock")
            .pop_front()
        {
            return Err(error);
        }
        if self.sabotage_after_send.load(Ordering::SeqCst) {
            // The relay "crashes" after Graph accepted the message and before it could record
            // the answer: the lease the record needs is gone.
            sqlx::query("UPDATE whatsapp_messages SET lease_token = gen_random_uuid() WHERE state = 'sending'")
                .execute(&self.pool)
                .await
                .expect("sabotage the send record");
        }
        Ok(wamid)
    }

    async fn media_info(&self, token: &str, _media_id: &str) -> Result<MediaInfo, GraphError> {
        self.tokens_seen
            .lock()
            .expect("tokens lock")
            .push(token.to_string());
        self.media_info.lock().expect("media info lock").clone()
    }

    async fn download_media(
        &self,
        _token: &str,
        _url: &str,
        _max_bytes: u64,
    ) -> Result<Vec<u8>, DownloadError> {
        self.media_download
            .lock()
            .expect("media download lock")
            .clone()
    }
}

struct Fixture {
    state: Arc<AppState>,
    pool: PgPool,
    tenant: TenantContext,
    host: String,
    graph: Arc<FakeGraph>,
    owner: Keys,
}

async fn fixture() -> Fixture {
    fixture_with_fence(false).await
}

/// A fixture whose writer pool arms the production replica-fence floor
/// (`buzz.created_at_floor`, 960 s) on every connection, exactly as `Db::connect` does, so a
/// channel event older than the floor is refused at COMMIT.
async fn fence_fixture() -> Fixture {
    fixture_with_fence(true).await
}

async fn fixture_with_fence(arm_fence: bool) -> Fixture {
    let mut config = crate::config::Config::from_env().expect("test relay config");
    let database_url = crate::test_support::database_url();
    config.database_url = database_url.clone();
    config.redis_url =
        std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_owned());
    config.require_relay_membership = false;
    config.accounts = crate::config::AccountConfig::test_config(Some(KEK), None, vec![], None);
    let host = format!("whatsapp-test-{}.example", Uuid::new_v4().simple());
    config.relay_url = format!("wss://{host}");

    let pool = if arm_fence {
        PgPoolOptions::new()
            .after_connect(|conn, _meta| {
                Box::pin(async move {
                    sqlx::query("SELECT set_config('buzz.created_at_floor', $1, false)")
                        .bind(buzz_db::replica_fence::CREATED_AT_FLOOR_SECS.to_string())
                        .execute(&mut *conn)
                        .await?;
                    Ok(())
                })
            })
            .connect(&database_url)
            .await
    } else {
        PgPool::connect(&database_url).await
    }
    .expect("connect whatsapp test Postgres");
    if !matches!(
        std::env::var("BUZZ_TEST_SCHEMA_MODE").as_deref(),
        Ok("desired")
    ) {
        buzz_db::migration::run_migrations(&pool)
            .await
            .expect("apply whatsapp test schema");
    }
    let community_id = Uuid::new_v4();
    sqlx::query("INSERT INTO communities (id, host) VALUES ($1, $2)")
        .bind(community_id)
        .bind(&host)
        .execute(&pool)
        .await
        .expect("insert whatsapp test community");
    let db = buzz_db::Db::from_pool(pool.clone());
    let redis_pool = deadpool_redis::Config::from_url(&config.redis_url)
        .create_pool(Some(deadpool_redis::Runtime::Tokio1))
        .expect("whatsapp test Redis pool");
    let pubsub = Arc::new(
        buzz_pubsub::PubSubManager::new(&config.redis_url, redis_pool.clone())
            .await
            .expect("whatsapp test pubsub"),
    );
    let auth = buzz_auth::AuthService::new(config.auth.clone());
    let search = buzz_search::SearchService::new(pool.clone());
    let workflow_engine = Arc::new(buzz_workflow::WorkflowEngine::new(
        db.clone(),
        buzz_workflow::WorkflowConfig::default(),
    ));
    let media_storage =
        buzz_media::MediaStorage::new(&config.media).expect("whatsapp test media config");
    let (mut state, _audit_shutdown) = AppState::new(
        config,
        db,
        redis_pool,
        Some(buzz_audit::AuditService::new(pool.clone())),
        pubsub,
        auth,
        search,
        workflow_engine,
        Keys::generate(),
        media_storage,
    );
    let graph = Arc::new(FakeGraph::new(pool.clone()));
    state.whatsapp_graph = graph.clone();
    let state = Arc::new(state);

    let tenant = TenantContext::resolved(CommunityId::from_uuid(community_id), host.clone());
    let owner = Keys::generate();
    state
        .db
        .add_relay_member(
            tenant.community(),
            &owner.public_key().to_hex(),
            "owner",
            None,
        )
        .await
        .expect("owner is a relay member");
    let input = connect::validate_input(TOKEN, PHONE_ID, WABA_ID, APP_SECRET).expect("valid input");
    connect::connect(&state, &tenant, &owner.public_key(), input)
        .await
        .expect("connect the fake number");
    Fixture {
        state,
        pool,
        tenant,
        host,
        graph,
        owner,
    }
}

impl Fixture {
    fn community(&self) -> CommunityId {
        self.tenant.community()
    }

    async fn connection_id(&self) -> Uuid {
        self.state
            .db
            .whatsapp_get_connection(self.community())
            .await
            .expect("connection lookup")
            .expect("connected")
            .id
    }

    /// The company's oldest number as stored now.
    async fn number(&self) -> buzz_db::whatsapp::WhatsappConnection {
        self.state
            .db
            .whatsapp_get_connection(self.community())
            .await
            .expect("connection lookup")
            .expect("connected")
    }

    async fn outreach_channel(&self) -> Uuid {
        self.state
            .db
            .whatsapp_ensure_settings(self.community())
            .await
            .expect("settings")
            .outreach_channel_id
            .expect("connect created the Outreach channel")
    }

    async fn command(
        &self,
        keys: &Keys,
        kind: u32,
        content: Value,
    ) -> Result<IngestResult, IngestError> {
        let event = EventBuilder::new(Kind::Custom(kind as u16), content.to_string())
            .sign_with_keys(keys)
            .expect("sign command");
        let auth = IngestAuth::Http {
            pubkey: keys.public_key(),
            scopes: vec![buzz_auth::Scope::MessagesWrite],
            auth_method: HttpAuthMethod::DevPubkey,
        };
        crate::handlers::whatsapp_commands::handle(&self.tenant, &self.state, event, auth).await
    }

    async fn run_sender(&self, now: DateTime<Utc>) {
        sender::process_community(&self.state, self.community(), now)
            .await
            .expect("sender pass");
    }

    fn webhook_router(&self) -> Router {
        Router::new()
            .route(
                "/hooks/whatsapp/{id}",
                get(crate::api::whatsapp::webhook_verify)
                    .post(crate::api::whatsapp::webhook_receive),
            )
            .with_state(self.state.clone())
    }

    async fn deliver(&self, secret: &str, body: &str) -> StatusCode {
        let id = self.connection_id().await;
        let request = Request::builder()
            .method("POST")
            .uri(format!("/hooks/whatsapp/{id}"))
            .header(header::HOST, &self.host)
            .header("x-hub-signature-256", signature(secret, body.as_bytes()))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .expect("webhook request");
        self.webhook_router()
            .oneshot(request)
            .await
            .expect("webhook response")
            .status()
    }

    async fn thread(&self, wa_id: &str) -> Vec<buzz_db::whatsapp::WhatsappMessage> {
        self.state
            .db
            .whatsapp_list_thread(self.community(), wa_id, 50)
            .await
            .expect("thread")
    }
}

fn signature(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("hmac key");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

fn inbound(from: &str, wamid: &str, text: &str) -> String {
    inbound_on(PHONE_ID, from, wamid, text)
}

/// An inbound text that Meta delivers for one phone number id, sent now.
fn inbound_on(phone_number_id: &str, from: &str, wamid: &str, text: &str) -> String {
    inbound_on_at(phone_number_id, from, wamid, text, Utc::now().timestamp())
}

/// An inbound text for one phone number id with the time (unix seconds) Meta stamped on it.
fn inbound_on_at(
    phone_number_id: &str,
    from: &str,
    wamid: &str,
    text: &str,
    timestamp: i64,
) -> String {
    json!({"object": "whatsapp_business_account", "entry": [{"id": WABA_ID, "changes": [{
    "field": "messages",
    "value": {
        "messaging_product": "whatsapp",
        "metadata": {"display_phone_number": "27820000000", "phone_number_id": phone_number_id},
        "contacts": [{"profile": {"name": "Thabo"}, "wa_id": from}],
        "messages": [{"from": from, "id": wamid, "timestamp": timestamp.to_string(),
                      "type": "text", "text": {"body": text}}]
    }}]}]})
    .to_string()
}

fn batch(batch_id: Uuid, numbers: &[&str]) -> Value {
    json!({
        "v": 1,
        "batchId": batch_id.to_string(),
        "template": "intro",
        "language": "en",
        "rows": numbers.iter().map(|n| json!({"to": n, "params": ["Thabo"]})).collect::<Vec<_>>(),
    })
}

fn batch_for_business(batch_id: Uuid, business_id: &str, numbers: &[&str]) -> Value {
    json!({
        "v": 1,
        "batchId": batch_id.to_string(),
        "template": "intro",
        "language": "en",
        "rows": numbers
            .iter()
            .map(|number| json!({
                "to": number,
                "leadId": business_id,
                "params": ["Thabo"],
            }))
            .collect::<Vec<_>>(),
    })
}

fn base() -> DateTime<Utc> {
    // 12:00 in Johannesburg.
    Utc.with_ymd_and_hms(2026, 10, 29, 10, 0, 0)
        .single()
        .expect("time")
}

fn rejection(result: Result<IngestResult, IngestError>) -> String {
    match result.err() {
        Some(IngestError::Rejected(reason)) => reason,
        Some(other) => panic!("expected a rejection, got {other:?}"),
        None => panic!("expected a rejection, the command was accepted"),
    }
}

/// Seed the authoritative relay-signed prospect head that the phone linker reads in production.
async fn seed_prospect_head(fx: &Fixture, phone: &str, name: &str, status: &str) -> String {
    seed_prospect_head_with_note(fx, phone, name, status, None).await
}

/// Seed a prospect head whose immutable activity history may contain one Scout note.
async fn seed_prospect_head_with_note(
    fx: &Fixture,
    phone: &str,
    name: &str,
    status: &str,
    note: Option<&str>,
) -> String {
    seed_prospect_head_with_activity(
        fx,
        phone,
        name,
        status,
        note.map(|content| (ProspectActivityKind::Note, content)),
    )
    .await
}

async fn seed_prospect_head_with_activity(
    fx: &Fixture,
    phone: &str,
    name: &str,
    status: &str,
    activity: Option<(ProspectActivityKind, &str)>,
) -> String {
    seed_prospect_head_labelled(
        fx,
        phone,
        name,
        status,
        activity,
        "Hospitality",
        "Guesthouse",
    )
    .await
}

/// Seed a prospect head in a named industry and vertical, stored inside a channel the way
/// production stores every lead record.
async fn seed_prospect_head_labelled(
    fx: &Fixture,
    phone: &str,
    name: &str,
    status: &str,
    activity: Option<(ProspectActivityKind, &str)>,
    industry: &str,
    vertical: &str,
) -> String {
    let channel = fx.outreach_channel().await;
    seed_prospect_head_stored(
        fx,
        Some(channel),
        phone,
        name,
        status,
        activity,
        industry,
        vertical,
    )
    .await
}

/// A lead record stored where `channel` says. Production keeps every lead record inside the
/// company's business channel (`HeadWrite::channel_id`, with the matching `h` tag), so a test
/// of a lookup that has to find real leads passes `Some(channel)`; `None` stores the record
/// outside every channel.
#[allow(clippy::too_many_arguments)]
async fn seed_prospect_head_stored(
    fx: &Fixture,
    channel: Option<Uuid>,
    phone: &str,
    name: &str,
    status: &str,
    activity: Option<(ProspectActivityKind, &str)>,
    industry: &str,
    vertical: &str,
) -> String {
    seed_prospect_head_staged(
        fx,
        channel,
        phone,
        name,
        status,
        activity,
        industry,
        vertical,
        ProspectStage::Qualified,
    )
    .await
}

/// [`seed_prospect_head_stored`] with the pipeline stage of the lead.
#[allow(clippy::too_many_arguments)]
async fn seed_prospect_head_staged(
    fx: &Fixture,
    channel: Option<Uuid>,
    phone: &str,
    name: &str,
    status: &str,
    activity: Option<(ProspectActivityKind, &str)>,
    industry: &str,
    vertical: &str,
    stage: ProspectStage,
) -> String {
    let prospect_id = Uuid::new_v4();
    let head = ProspectHead {
        schema_version: BUSINESS_RECORD_SCHEMA_VERSION,
        prospect_id,
        status: status.to_string(),
        prospect: ProspectRecordInput {
            prospect_id,
            party: PartyRecord {
                party_id: prospect_id,
                party_type: "organization".into(),
                display_name: name.to_string(),
                external_ids: Vec::new(),
            },
            industry: industry.to_string(),
            vertical: vertical.to_string(),
            fit_score: None,
            origin: None,
            discovery_tags: Vec::new(),
            maps: None,
            potential_monthly_value_minor: None,
            website: Some("https://example.test".into()),
            contact_name: None,
            location: Some("Sandton".into()),
            email: None,
            phone: Some(phone.to_string()),
            whatsapp_phone: None,
            evidence: Vec::new(),
            last_verified_at: None,
            qualification: ProspectQualification::Unreviewed,
            saved: false,
            stage,
            lost_reason: None,
        },
        activities: activity
            .map(|(activity_kind, content)| {
                vec![ProspectActivity {
                    activity_id: Uuid::new_v4(),
                    activity_kind,
                    content: content.to_string(),
                    proposal_id: None,
                    proposal_version_event_id: None,
                    author_pubkey: "0".repeat(64),
                    created_at: base().timestamp(),
                }]
            })
            .unwrap_or_default(),
        source_action_event_id: "0".repeat(64),
    };
    let d_tag = prospect_d_tag(*fx.community().as_uuid(), prospect_id);
    let mut tags = vec![Tag::parse(["d", d_tag.as_str()]).expect("prospect d tag")];
    if let Some(channel) = channel {
        tags.push(Tag::parse(["h", channel.to_string().as_str()]).expect("prospect h tag"));
    }
    let event = EventBuilder::new(
        Kind::Custom(KIND_PROSPECT_HEAD as u16),
        serde_json::to_string(&head).expect("serialize prospect head"),
    )
    .tags(tags)
    .sign_with_keys(&fx.state.relay_keypair)
    .expect("sign prospect head");
    let (_, inserted) = fx
        .state
        .db
        .replace_parameterized_event(fx.community(), &event, &d_tag, channel)
        .await
        .expect("insert prospect head");
    assert!(inserted, "the fixture prospect head is stored");
    prospect_id.to_string()
}

/// Store a complete relay-authored Outreach list head in its configured private channel.
async fn seed_outreach_list_head(fx: &Fixture, name: &str, lead_ids: &[Uuid]) {
    let channel_id = fx.outreach_channel().await;
    let list_id = Uuid::new_v4();
    let relay_pubkey = fx.state.relay_keypair.public_key().to_hex();
    let head = OutreachListHead {
        schema_version: BUSINESS_RECORD_SCHEMA_VERSION,
        list_id,
        name: name.to_owned(),
        note: None,
        status: ListStatus::Active,
        outreach: None,
        source: ListSource {
            kind: ListSourceKind::Manual,
            campaign_id: None,
        },
        default_template: None,
        members: lead_ids
            .iter()
            .map(|lead_id| ListMember {
                lead_id: *lead_id,
                added_by: relay_pubkey.clone(),
                added_by_agent: false,
                added_at: base().timestamp(),
            })
            .collect(),
        created_by: relay_pubkey.clone(),
        created_by_agent: false,
        created_at: base().timestamp(),
        updated_by: relay_pubkey,
        updated_at: base().timestamp(),
        source_action_event_id: "0".repeat(64),
    };
    let d_tag = outreach_list_d_tag(*fx.community().as_uuid(), list_id);
    let tags = vec![
        Tag::parse(["d", d_tag.as_str()]).expect("Outreach list d tag"),
        Tag::parse(["h", channel_id.to_string().as_str()]).expect("Outreach channel tag"),
    ];
    let event = EventBuilder::new(
        Kind::Custom(KIND_OUTREACH_LIST_HEAD as u16),
        serde_json::to_string(&head).expect("serialize Outreach list head"),
    )
    .tags(tags)
    .sign_with_keys(&fx.state.relay_keypair)
    .expect("sign Outreach list head");
    let (_, inserted) = fx
        .state
        .db
        .replace_parameterized_event(fx.community(), &event, &d_tag, Some(channel_id))
        .await
        .expect("insert Outreach list head");
    assert!(inserted, "the Outreach list head is stored");
}

async fn seed_linked_contact(fx: &Fixture, wa_id: &str, lead_id: &str) {
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), wa_id, Some("Pipeline fixture"))
        .await
        .expect("create WhatsApp contact");
    assert!(fx
        .state
        .db
        .whatsapp_set_lead(fx.community(), wa_id, lead_id)
        .await
        .expect("link WhatsApp contact to lead"));
}

async fn seed_outbound_state(fx: &Fixture, wa_id: &str, state: &str) -> Uuid {
    let message_id = Uuid::new_v4();
    let message = buzz_db::whatsapp::NewOutboundMessage {
        id: message_id,
        wa_id: wa_id.to_owned(),
        kind: "template".into(),
        body: "Hi there".into(),
        template_name: Some("intro".into()),
        template_language: Some("en".into()),
        params: json!([]),
        state: state.to_owned(),
        idempotency_key: format!("not-contacted-fixture:{}:{}", wa_id, Uuid::new_v4()),
        batch_id: None,
        batch_idx: None,
        new_chat: false,
        sender_pubkey: fx.owner.public_key().to_bytes().to_vec(),
    };
    assert_eq!(
        fx.state
            .db
            .whatsapp_insert_outbound(fx.community(), &message)
            .await
            .expect("insert outbound fixture"),
        Some(message_id)
    );
    message_id
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn not_contacted_page_counts_untouched_list_leads_excludes_history_and_dedupes_phones() {
    // GUARD: the production relay read model derives this column from active lists, active
    // prospects, normalized phones and WhatsApp's durable queue/contact/stage records.
    let fx = fixture().await;
    let mut untouched_ids = Vec::new();
    let mut untouched_phones = HashSet::new();
    for index in 0..51 {
        let phone = format!("+2782000{index:04}");
        let lead_id = seed_prospect_head(
            &fx,
            &phone,
            &format!("Untouched business {index}"),
            "active",
        )
        .await
        .parse::<Uuid>()
        .expect("seeded prospect id");
        untouched_ids.push(lead_id);
        untouched_phones.insert(phone);
    }

    let duplicate_phone = "+27820000000";
    let duplicate_lead_id = seed_prospect_head(
        &fx,
        duplicate_phone,
        "Duplicate business in another list",
        "active",
    )
    .await
    .parse::<Uuid>()
    .expect("duplicate prospect id");
    let exclusion_fixtures = [
        ("+27820000101", "Queued business", "queued"),
        ("+27820000102", "Contacted business", "sent"),
        ("+27820000103", "Opted out business", "opted_out"),
        ("+27820000104", "Unreachable business", "not_on_whatsapp"),
        ("+27820000105", "Other stage business", "other_stage"),
    ];
    let mut all_list_members = untouched_ids.clone();
    let mut exclusion_ids = HashMap::new();
    for (phone, name, kind) in exclusion_fixtures {
        let lead_id = seed_prospect_head(&fx, phone, name, "active")
            .await
            .parse::<Uuid>()
            .expect("seeded exclusion prospect id");
        all_list_members.push(lead_id);
        exclusion_ids.insert(kind, (phone.trim_start_matches('+').to_owned(), lead_id));
    }
    seed_outreach_list_head(&fx, "First-call candidates", &all_list_members).await;
    seed_outreach_list_head(&fx, "Second list", &[duplicate_lead_id]).await;

    let (queued_wa, queued_lead) = &exclusion_ids["queued"];
    seed_linked_contact(&fx, queued_wa, &queued_lead.to_string()).await;
    seed_outbound_state(&fx, queued_wa, "queued").await;

    let (contacted_wa, contacted_lead) = &exclusion_ids["sent"];
    seed_linked_contact(&fx, contacted_wa, &contacted_lead.to_string()).await;
    seed_outbound_state(&fx, contacted_wa, "sent").await;

    let (opted_out_wa, opted_out_lead) = &exclusion_ids["opted_out"];
    seed_linked_contact(&fx, opted_out_wa, &opted_out_lead.to_string()).await;
    assert!(fx
        .state
        .db
        .whatsapp_opt_out(fx.community(), opted_out_wa, "stop", base())
        .await
        .expect("record opt out"));

    let (unreachable_wa, unreachable_lead) = &exclusion_ids["not_on_whatsapp"];
    seed_linked_contact(&fx, unreachable_wa, &unreachable_lead.to_string()).await;
    let failed_id = seed_outbound_state(&fx, unreachable_wa, "failed").await;
    sqlx::query(
        "UPDATE whatsapp_messages SET error_code = '131026' \
         WHERE community_id = $1 AND id = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(failed_id)
    .execute(&fx.pool)
    .await
    .expect("mark failed number as unreachable");

    let (staged_wa, staged_lead) = &exclusion_ids["other_stage"];
    seed_linked_contact(&fx, staged_wa, &staged_lead.to_string()).await;
    let owner_bytes = fx.owner.public_key().to_bytes();
    assert!(fx
        .state
        .db
        .whatsapp_set_contact_desk(
            fx.community(),
            staged_wa,
            Some(("replied", &owner_bytes, base())),
            None,
            None,
            None,
        )
        .await
        .expect("set another pipeline stage"));

    let first_page = not_contacted::page(&fx.state, fx.community(), 50, None, None)
        .await
        .expect("read first Not contacted page");
    assert_eq!(first_page["notContacted"], json!(51));
    assert_eq!(first_page["leads"].as_array().expect("lead page").len(), 50);
    let cursor = first_page["nextCursor"].as_str().expect("next cursor");

    let second_page = not_contacted::page(&fx.state, fx.community(), 50, Some(cursor), None)
        .await
        .expect("read second Not contacted page");
    assert_eq!(second_page["notContacted"], json!(51));
    assert_eq!(second_page["leads"].as_array().expect("lead page").len(), 1);
    assert!(second_page["nextCursor"].is_null());

    let rows: Vec<&Value> = first_page["leads"]
        .as_array()
        .expect("first-page leads")
        .iter()
        .chain(second_page["leads"].as_array().expect("second-page leads"))
        .collect();
    let actual_phones: HashSet<String> = rows
        .iter()
        .map(|row| row["phone"].as_str().expect("normalized phone").to_owned())
        .collect();
    let expected_phones: HashSet<String> = untouched_phones
        .into_iter()
        .map(|phone| format!("+{}", phone.trim_start_matches('+')))
        .collect();
    assert_eq!(actual_phones, expected_phones);
    let duplicate_phone_rows: Vec<&&Value> = rows
        .iter()
        .filter(|row| row["phone"] == "+27820000000")
        .collect();
    assert_eq!(duplicate_phone_rows.len(), 1);
    assert_eq!(
        duplicate_phone_rows[0]["listNames"],
        json!(["First-call candidates", "Second list"])
    );
}

async fn contact_link_snapshot(
    fx: &Fixture,
) -> Vec<(String, Option<String>, Option<DateTime<Utc>>, String)> {
    sqlx::query(
        "SELECT wa_id, lead_id, lead_link_checked_at, display_name FROM whatsapp_contacts \
         WHERE community_id = $1 ORDER BY wa_id",
    )
    .bind(fx.community().as_uuid())
    .fetch_all(&fx.pool)
    .await
    .expect("contact link snapshot")
    .iter()
    .map(|row| {
        (
            row.try_get("wa_id").expect("wa id"),
            row.try_get("lead_id").expect("lead id"),
            row.try_get("lead_link_checked_at")
                .expect("lead link check timestamp"),
            row.try_get("display_name").expect("display name"),
        )
    })
    .collect()
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_direct_send_links_a_phone_matched_lead_before_graph() {
    // GUARD: `enqueue_send` must resolve and persist an unlinked contact before its safety
    // lookup. The contact therefore carries the business identity before the sender can call
    // Graph, and a later business stop can fence this number too.
    let fx = fixture().await;
    let wa = "+27821234561";
    let lead_id = seed_prospect_head(&fx, wa, "Sandton Country Manor", "active").await;

    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SEND_REQUEST,
        json!({
            "v": 1,
            "requestId": Uuid::new_v4().to_string(),
            "to": wa,
            "template": {"name": "intro", "language": "en", "params": ["Thabo"]},
        }),
    )
    .await
    .expect("owner queues the matching contact");

    let contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), "27821234561")
        .await
        .expect("contact query")
        .expect("queued send created the contact");
    assert_eq!(contact.lead_id.as_deref(), Some(lead_id.as_str()));
    assert_eq!(fx.graph.send_count(), 0, "linking finishes before Graph");

    fx.run_sender(base()).await;
    assert_eq!(
        fx.graph.send_count(),
        1,
        "the linked row reaches fake Graph"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_batch_without_lead_id_links_its_exact_phone_match_without_renaming_the_contact() {
    // GUARD: batch preflight resolves a missing `leadId` before `whatsapp_send_safety`, then
    // persists the exact unique match only after every row passes validation.
    let fx = fixture().await;
    let wa = "+27821234562";
    let lead_id = seed_prospect_head(&fx, wa, "The Dog's Bollocks at YARD", "active").await;
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), "27821234562", Some("Meta profile"))
        .await
        .expect("existing profile contact");

    fx.command(&fx.owner, KIND_WHATSAPP_BATCH, batch(Uuid::new_v4(), &[wa]))
        .await
        .expect("batch without lead id is prepared");

    let contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), "27821234562")
        .await
        .expect("contact query")
        .expect("batch contact");
    assert_eq!(contact.lead_id.as_deref(), Some(lead_id.as_str()));
    assert_eq!(contact.display_name, "Meta profile");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn the_phone_lookup_reads_every_page_and_fails_closed_past_its_ceiling() {
    // GUARD: the paging loop in `inbound::load_lead_phone_lookup_paged`, which the sender, the
    // inbound webhook and batch creation all reach through `load_lead_phone_lookup`. A company
    // with more prospect heads than one query returns must still resolve the heads on later
    // pages: a company that passed the old one-query ceiling of 2000 had every send pass and
    // every first reply fail. Past the ceiling the lookup is an error, never a truncated
    // snapshot treated as a no-match.
    let fx = fixture().await;
    let phones = [
        "+27820003001",
        "+27820003002",
        "+27820003003",
        "+27820003004",
        "+27820003005",
    ];
    let mut leads = Vec::new();
    for (index, phone) in phones.iter().enumerate() {
        leads.push(seed_prospect_head(&fx, phone, &format!("Paged lead {index}"), "active").await);
    }

    let lookup = load_lead_phone_lookup_paged(&fx.state, &fx.tenant, 2, 100)
        .await
        .expect("five heads read two at a time");
    for (phone, lead_id) in phones.iter().zip(&leads) {
        assert_eq!(
            lookup.find_lead_by_phone(&phone[1..]),
            LeadPhoneMatch::Unique(lead_id.clone()),
            "{phone} must resolve whichever page its head is on"
        );
    }

    let error = load_lead_phone_lookup_paged(&fx.state, &fx.tenant, 2, 4)
        .await
        .expect_err("five heads pass a ceiling of four");
    assert!(error.contains("bounded scan of 4 heads"), "{error}");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn sender_backfill_links_a_phone_named_only_in_an_active_prospect_note() {
    // GUARD: a WhatsApp number Scout found in a note, rather than in `prospect.phone`, must
    // link through the same production sender backfill seam as an exact phone-field match.
    let fx = fixture().await;
    let wa_id = "27732086891";
    let lead_id = seed_prospect_head_with_note(
        &fx,
        "+27110001111",
        "Scout mobile only",
        "active",
        Some("Added to hl_posts WhatsApp batch. Used mobile +27 73 208 6891 from their website."),
    )
    .await;
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), wa_id, Some("Meta profile"))
        .await
        .expect("backfill fixture contact");

    fx.run_sender(base()).await;

    let contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), wa_id)
        .await
        .expect("contact query")
        .expect("fixture contact remains");
    assert_eq!(contact.lead_id.as_deref(), Some(lead_id.as_str()));
    assert_eq!(contact.display_name, "Meta profile");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn sender_backfill_requires_one_active_standalone_activity_note_match() {
    // GUARD: a secondary match is safe only for one active prospect's complete phone token.
    // Ambiguous notes, archived prospects, and target-looking substrings stay unlinked and
    // retain the existing durable retry behavior.
    let fx = fixture().await;
    let unique = "27732086892";
    let ambiguous = "27732086893";
    let archived = "27732086894";
    let substring = "27732086895";
    let contact_activity = "27732086897";
    let unique_note = format!("Used WhatsApp +{unique} from their website.");
    let ambiguous_note = format!("Used WhatsApp +{ambiguous} from their website.");
    let archived_note = format!("Used WhatsApp +{archived} from their website.");
    let substring_note = format!("Used WhatsApp 1{substring}0 from their website.");
    let contact_activity_note = format!("Used WhatsApp +{contact_activity} from their website.");
    let unique_lead = seed_prospect_head_with_note(
        &fx,
        "+27110001112",
        "Unique note business",
        "active",
        Some(&unique_note),
    )
    .await;
    let _ambiguous_one = seed_prospect_head_with_note(
        &fx,
        "+27110001113",
        "First note duplicate",
        "active",
        Some(&ambiguous_note),
    )
    .await;
    let _ambiguous_two = seed_prospect_head_with_note(
        &fx,
        "+27110001114",
        "Second note duplicate",
        "active",
        Some(&ambiguous_note),
    )
    .await;
    let _archived = seed_prospect_head_with_note(
        &fx,
        "+27110001115",
        "Archived note business",
        "archived",
        Some(&archived_note),
    )
    .await;
    let _substring = seed_prospect_head_with_note(
        &fx,
        "+27110001116",
        "Embedded digits business",
        "active",
        Some(&substring_note),
    )
    .await;
    let _contact_activity = seed_prospect_head_with_activity(
        &fx,
        "+27110001119",
        "Contact activity business",
        "active",
        Some((ProspectActivityKind::Contact, &contact_activity_note)),
    )
    .await;
    for (wa_id, name) in [
        (unique, "Unique profile"),
        (ambiguous, "Ambiguous profile"),
        (archived, "Archived profile"),
        (substring, "Substring profile"),
        (contact_activity, "Contact activity profile"),
    ] {
        fx.state
            .db
            .whatsapp_ensure_contact(fx.community(), wa_id, Some(name))
            .await
            .expect("backfill fixture contact");
    }

    fx.run_sender(base()).await;
    let first = contact_link_snapshot(&fx).await;
    let linked = |wa_id: &str| {
        first
            .iter()
            .find(|row| row.0 == wa_id)
            .expect("fixture contact appears in snapshot")
    };
    assert_eq!(linked(unique).1.as_deref(), Some(unique_lead.as_str()));
    for wa_id in [ambiguous, archived, substring, contact_activity] {
        assert_eq!(linked(wa_id).1, None, "{wa_id} stays unlinked");
        assert!(
            linked(wa_id).2.is_some(),
            "{wa_id} records the durable retry timestamp"
        );
    }

    fx.run_sender(base() + Duration::seconds(5)).await;
    assert_eq!(
        contact_link_snapshot(&fx).await,
        first,
        "a second sender pass before retry is idempotent"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn sender_backfill_prefers_an_exact_prospect_phone_over_an_activity_note() {
    // GUARD: the existing exact `prospect.phone` resolver is authoritative even when another
    // active prospect's Scout note names the same mobile number.
    let fx = fixture().await;
    let wa_id = "27732086896";
    let primary_lead =
        seed_prospect_head(&fx, &format!("+{wa_id}"), "Phone field business", "active").await;
    let note = format!("Used WhatsApp +{wa_id} from their website.");
    let _secondary_lead = seed_prospect_head_with_note(
        &fx,
        "+27110001117",
        "Note field business",
        "active",
        Some(&note),
    )
    .await;
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), wa_id, Some("Meta profile"))
        .await
        .expect("backfill fixture contact");

    fx.run_sender(base()).await;

    let contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), wa_id)
        .await
        .expect("contact query")
        .expect("fixture contact remains");
    assert_eq!(contact.lead_id.as_deref(), Some(primary_lead.as_str()));
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn sender_backfill_links_exact_matches_once_and_records_retry_state_for_other_contacts() {
    // GUARD: the sender's bounded durable backfill must link only exact active matches, retain
    // an existing association, and acknowledge no-match or ambiguous rows so a restart makes
    // no further change before their retry is due.
    let fx = fixture().await;
    let matched = "27821234563";
    let unmatched = "27821234564";
    let ambiguous = "27821234565";
    let preserved = "27821234566";
    let archived = "27821234567";
    let matched_lead = seed_prospect_head(
        &fx,
        &format!("+{matched}"),
        "Sandton Country Manor",
        "active",
    )
    .await;
    let _ambiguous_one =
        seed_prospect_head(&fx, &format!("+{ambiguous}"), "First duplicate", "active").await;
    let _ambiguous_two =
        seed_prospect_head(&fx, &format!("+{ambiguous}"), "Second duplicate", "active").await;
    let _archived_lead =
        seed_prospect_head(&fx, &format!("+{archived}"), "Closed venue", "archived").await;
    for (wa_id, name) in [
        (matched, "Matched profile"),
        (unmatched, "No match profile"),
        (ambiguous, "Ambiguous profile"),
        (preserved, "Existing profile"),
        (archived, "Archived profile"),
    ] {
        fx.state
            .db
            .whatsapp_ensure_contact(fx.community(), wa_id, Some(name))
            .await
            .expect("backfill fixture contact");
    }
    let existing_lead = Uuid::new_v4().to_string();
    assert!(
        fx.state
            .db
            .whatsapp_set_lead(fx.community(), preserved, &existing_lead)
            .await
            .expect("set preserved lead"),
        "fixture contact starts linked"
    );
    let competing_lead = Uuid::new_v4().to_string();
    assert!(
        !fx.state
            .db
            .whatsapp_set_lead(fx.community(), preserved, &competing_lead)
            .await
            .expect("second lead write"),
        "the production contact write must never overwrite an existing lead id"
    );

    fx.run_sender(base()).await;
    let first = contact_link_snapshot(&fx).await;
    let linked = |wa_id: &str| {
        first
            .iter()
            .find(|row| row.0 == wa_id)
            .expect("fixture contact appears in snapshot")
    };
    assert_eq!(linked(matched).1.as_deref(), Some(matched_lead.as_str()));
    assert_eq!(linked(unmatched).1, None);
    assert!(
        linked(unmatched).2.is_some(),
        "no-match row has retry state"
    );
    assert_eq!(linked(ambiguous).1, None);
    assert!(
        linked(ambiguous).2.is_some(),
        "ambiguous row has retry state"
    );
    assert_eq!(linked(preserved).1.as_deref(), Some(existing_lead.as_str()));
    assert_eq!(linked(preserved).2, None, "existing link is not revisited");
    assert_eq!(linked(archived).1, None);
    assert!(
        linked(archived).2.is_some(),
        "archived-only row has retry state"
    );
    assert_eq!(linked(matched).3, "Matched profile");

    fx.run_sender(base() + Duration::seconds(5)).await;
    assert_eq!(
        contact_link_snapshot(&fx).await,
        first,
        "a restart before the durable retry time makes no contact changes"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_preexisting_reply_stop_is_inert_in_views_batch_planning_and_claims() {
    // GUARD: the shared active-stop predicate must be present in the contact projection, owner
    // ledger, batch preflight, direct send-safety lookup, and final claim. Removing it from one
    // of those named production reads makes the corresponding assertion below fail.
    let fx = fixture().await;
    let business_id = "business-legacy-reply-stop";
    let source = "+27821234568";
    let sibling = "+27821234569";
    let batch_id = Uuid::new_v4();
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH,
        batch_for_business(batch_id, business_id, &[source, sibling]),
    )
    .await
    .expect("prepare linked business batch");
    sqlx::query(
        "INSERT INTO whatsapp_business_stops \
         (community_id, business_id, source_wa_id, reason, matched_rule) \
         VALUES ($1, $2, $3, 'inbound reply received', NULL)",
    )
    .bind(fx.community().as_uuid())
    .bind(business_id)
    .bind("27821234568")
    .execute(&fx.pool)
    .await
    .expect("insert legacy reply row");

    let sibling_contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), "27821234569")
        .await
        .expect("sibling contact query")
        .expect("sibling contact exists");
    let contacts = crate::api::whatsapp::contacts_view(
        &fx.state,
        fx.community(),
        std::slice::from_ref(&sibling_contact),
        Utc::now(),
    )
    .await
    .expect("contact view");
    assert_eq!(contacts["contacts"][0]["businessOutreachStopped"], false);
    assert!(contacts["contacts"][0]["businessStopReason"].is_null());
    assert!(
        fx.state
            .db
            .whatsapp_list_business_stops(fx.community(), 50)
            .await
            .expect("business-stop list")
            .is_empty(),
        "a legacy reply row is omitted from the owner-visible business-stop list"
    );
    assert!(
        fx.state
            .db
            .whatsapp_send_safety(fx.community(), "27821234569", Some(business_id))
            .await
            .expect("send safety lookup")
            .is_none(),
        "a legacy reply row is not an active direct-send fence"
    );

    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH_DECISION,
        json!({"v": 1, "batchId": batch_id.to_string(), "decision": "approve"}),
    )
    .await
    .expect("legacy reply row does not refuse batch approval");
    let rows = batch_rows(&fx, batch_id).await;
    assert!(
        rows.iter().all(|row| row.state == "ready"),
        "a legacy reply row does not skip a batch row: {rows:?}"
    );
    assert!(
        fx.state
            .db
            .whatsapp_claim_message(
                fx.community(),
                rows[0].id,
                fx.connection_id().await,
                Uuid::new_v4(),
                base() + Duration::minutes(2),
                base(),
            )
            .await
            .expect("legacy claim result"),
        "the final worker claim accepts a row behind a legacy reply entry"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_legacy_reply_stop_with_an_active_contact_opt_out_is_fail_closed() {
    // GUARD: production has legacy collision rows where the contact opt-out is active but the
    // business row still says "inbound reply received". The shared predicate must make that row
    // active in views, direct and batch preflight, and the final claim before an upgrade arrives.
    let fx = fixture().await;
    let business_id = "business-legacy-reply-active-opt-out";
    let source = "27821234570";
    let sibling = "27821234571";
    for wa_id in [source, sibling] {
        fx.state
            .db
            .whatsapp_ensure_contact(fx.community(), wa_id, None)
            .await
            .expect("create linked contact");
        fx.state
            .db
            .whatsapp_set_lead(fx.community(), wa_id, business_id)
            .await
            .expect("link contact to business");
    }
    sqlx::query(
        "INSERT INTO whatsapp_business_stops \
         (community_id, business_id, source_wa_id, reason, matched_rule) \
         VALUES ($1, $2, $3, 'inbound reply received', NULL)",
    )
    .bind(fx.community().as_uuid())
    .bind(business_id)
    .bind(source)
    .execute(&fx.pool)
    .await
    .expect("insert legacy reply row");
    sqlx::query(
        "UPDATE whatsapp_contacts SET opted_out_at = $3, opt_out_reason = 'STOP' \
         WHERE community_id = $1 AND wa_id = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(source)
    .bind(base())
    .execute(&fx.pool)
    .await
    .expect("simulate the active contact opt-out in a legacy collision");

    let sibling_contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), sibling)
        .await
        .expect("sibling contact query")
        .expect("sibling contact exists");
    let contacts = crate::api::whatsapp::contacts_view(
        &fx.state,
        fx.community(),
        std::slice::from_ref(&sibling_contact),
        Utc::now(),
    )
    .await
    .expect("contact view");
    assert_eq!(contacts["contacts"][0]["businessOutreachStopped"], true);
    assert_eq!(
        contacts["contacts"][0]["businessStopReason"], "inbound reply received",
        "the read fallback does not mutate the historical reason"
    );
    let stops = fx
        .state
        .db
        .whatsapp_list_business_stops(fx.community(), 50)
        .await
        .expect("business-stop list");
    assert_eq!(stops.len(), 1);
    assert_eq!(stops[0].business_id, business_id);
    assert_eq!(stops[0].reason, "inbound reply received");

    let sibling_e164 = format!("+{sibling}");
    let direct_refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_SEND_REQUEST,
            json!({
                "v": 1,
                "requestId": Uuid::new_v4().to_string(),
                "to": sibling_e164.clone(),
                "template": {"name": "intro", "language": "en", "params": ["Thabo"]},
            }),
        )
        .await,
    );
    assert!(
        direct_refusal.contains("whole business"),
        "{direct_refusal}"
    );

    let batch_refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_BATCH,
            batch_for_business(Uuid::new_v4(), business_id, &[sibling_e164.as_str()]),
        )
        .await,
    );
    assert!(batch_refusal.contains("whole business"), "{batch_refusal}");

    let queued = buzz_db::whatsapp::NewOutboundMessage {
        id: Uuid::new_v4(),
        wa_id: sibling.into(),
        kind: "template".into(),
        body: "Hi Thabo".into(),
        template_name: Some("intro".into()),
        template_language: Some("en".into()),
        params: json!(["Thabo"]),
        state: "queued".into(),
        idempotency_key: format!("legacy-opt-out-claim:{}", Uuid::new_v4()),
        batch_id: None,
        batch_idx: None,
        new_chat: false,
        sender_pubkey: fx.owner.public_key().to_bytes().to_vec(),
    };
    fx.state
        .db
        .whatsapp_insert_outbound(fx.community(), &queued)
        .await
        .expect("insert stale sibling row");
    assert!(
        !fx.state
            .db
            .whatsapp_claim_message(
                fx.community(),
                queued.id,
                fx.connection_id().await,
                Uuid::new_v4(),
                base() + Duration::minutes(2),
                base(),
            )
            .await
            .expect("legacy collision claim result"),
        "the final worker claim refuses a legacy row backed by an active contact opt-out"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn webhook_checks_the_signature_answers_the_challenge_and_dedupes() {
    let fx = fixture().await;
    let id = fx.connection_id().await;
    let verify_token = fx.graph.verify_token();
    let router = fx.webhook_router();

    // Challenge: only the stored verify token gets the challenge back.
    let challenge = |token: &str| {
        Request::builder()
            .method("GET")
            .uri(format!(
                "/hooks/whatsapp/{id}?hub.mode=subscribe&hub.verify_token={token}&hub.challenge=abc123"
            ))
            .header(header::HOST, &fx.host)
            .body(Body::empty())
            .expect("challenge request")
    };
    let wrong = router
        .clone()
        .oneshot(challenge("wrong"))
        .await
        .expect("response");
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);
    let right = router
        .clone()
        .oneshot(challenge(&verify_token))
        .await
        .expect("response");
    assert_eq!(right.status(), StatusCode::OK);
    let body = to_bytes(right.into_body(), 1024).await.expect("body");
    assert_eq!(&body[..], b"abc123");

    // GUARD: `verify_signature` in api/whatsapp.rs `webhook_receive`. Without it the bad
    // signature below is accepted and stores a message.
    let payload = inbound("27821230001", "wamid.IN1", "Hello there");
    assert_eq!(
        fx.deliver("not-the-app-secret", &payload).await,
        StatusCode::UNAUTHORIZED
    );
    assert!(
        fx.thread("27821230001").await.is_empty(),
        "an unsigned payload must store nothing"
    );

    assert_eq!(fx.deliver(APP_SECRET, &payload).await, StatusCode::OK);
    let stored = fx.thread("27821230001").await;
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].body, "Hello there");
    assert!(
        stored[0].event_id.is_some(),
        "the message is mirrored into the Outreach thread"
    );

    // GUARD: `ON CONFLICT (community_id, wamid) DO NOTHING` in `whatsapp_insert_inbound`.
    // Meta redelivers; the same WhatsApp message id must not become a second message.
    assert_eq!(fx.deliver(APP_SECRET, &payload).await, StatusCode::OK);
    assert_eq!(fx.thread("27821230001").await.len(), 1);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_local_language_opt_out_is_durable_and_later_sends_are_refused() {
    let fx = fixture().await;
    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &inbound("27821230002", "wamid.IN2", "Yeka imilayezo, ngiyabonga."),
        )
        .await,
        StatusCode::OK
    );
    let contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), "27821230002")
        .await
        .expect("contact")
        .expect("exists");
    assert!(contact.opted_out_at.is_some());
    let rule: Option<String> = sqlx::query_scalar(
        "SELECT matched_rule FROM whatsapp_suppressions \
         WHERE community_id = $1 AND identity_kind = 'phone' AND identity_value = $2 \
           AND scope = 'opt_out' AND undone_at IS NULL",
    )
    .bind(fx.community().as_uuid())
    .bind("27821230002")
    .fetch_one(&fx.pool)
    .await
    .expect("durable local-language opt-out rule");
    assert_eq!(rule.as_deref(), Some("zu_yeka_imilayezo"));

    // GUARD: the opted_out check in `sender::check_send`. The inbound message opened the
    // 24 hour window, so without the guard this free text would be queued.
    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_SEND_REQUEST,
            json!({"v": 1, "requestId": Uuid::new_v4().to_string(), "to": "+27821230002", "text": "one more thing"}),
        )
        .await,
    );
    assert!(refusal.contains("opted out"), "{refusal}");

    // GUARD: `row_refusal` in whatsapp_commands.rs for batches.
    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_BATCH,
            batch(Uuid::new_v4(), &["+27821230002"]),
        )
        .await,
    );
    assert!(refusal.contains("opted out"), "{refusal}");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn an_ordinary_reply_leaves_sibling_and_reset_contact_templates_sendable() {
    let fx = fixture().await;
    let business_id = "business-ordinary-reply";
    let source = "27821230024";
    let sibling = "27821230025";
    for wa_id in [source, sibling] {
        fx.state
            .db
            .whatsapp_ensure_contact(fx.community(), wa_id, None)
            .await
            .expect("create linked contact");
        fx.state
            .db
            .whatsapp_set_lead(fx.community(), wa_id, business_id)
            .await
            .expect("link contact to business");
    }
    sqlx::query(
        "UPDATE whatsapp_contacts SET outbound_since_inbound = 1 \
         WHERE community_id = $1 AND wa_id = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(source)
    .execute(&fx.pool)
    .await
    .expect("seed one-message fence before reply");

    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &inbound(source, "wamid.ORDINARY-REPLY", "Please tell me more."),
        )
        .await,
        StatusCode::OK
    );
    let source_contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), source)
        .await
        .expect("source contact query")
        .expect("source contact exists");
    assert!(source_contact.last_inbound_at.is_some());
    assert_eq!(source_contact.outbound_since_inbound, 0);
    let stops: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM whatsapp_business_stops \
         WHERE community_id = $1 AND business_id = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(business_id)
    .fetch_one(&fx.pool)
    .await
    .expect("business-stop count");
    assert_eq!(stops, 0, "an ordinary reply writes no business-stop row");

    // GUARD: the inbound write leaves the business ledger untouched, so both real direct-send
    // commands accept their templates. The source send is only allowed because the reply reset
    // its existing one-message fence.
    let sibling_queued = fx
        .command(
            &fx.owner,
            KIND_WHATSAPP_SEND_REQUEST,
            json!({
                "v": 1,
                "requestId": Uuid::new_v4().to_string(),
                "to": format!("+{sibling}"),
                "template": {"name": "intro", "language": "en", "params": ["Thabo"]},
            }),
        )
        .await
        .expect("sibling template is accepted after an ordinary reply");
    assert!(
        sibling_queued.message.starts_with("queued"),
        "{}",
        sibling_queued.message
    );
    let source_queued = fx
        .command(
            &fx.owner,
            KIND_WHATSAPP_SEND_REQUEST,
            json!({
                "v": 1,
                "requestId": Uuid::new_v4().to_string(),
                "to": format!("+{source}"),
                "template": {"name": "intro", "language": "en", "params": ["Thabo"]},
            }),
        )
        .await
        .expect("source template is accepted after its reply reset the fence");
    assert!(
        source_queued.message.starts_with("queued"),
        "{}",
        source_queued.message
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn owner_can_approve_an_existing_agent_text_draft_after_an_ordinary_reply() {
    let fx = fixture().await;
    let wa_id = "27821230025";
    let business_id = "business-owner-draft-reply";
    let agent = Keys::generate();
    fx.state
        .db
        .add_member(
            fx.community(),
            fx.outreach_channel().await,
            &agent.public_key().to_bytes(),
            MemberRole::Member,
            Some(&fx.owner.public_key().to_bytes()),
        )
        .await
        .expect("agent joins Outreach");
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), wa_id, None)
        .await
        .expect("create linked contact");
    fx.state
        .db
        .whatsapp_set_lead(fx.community(), wa_id, business_id)
        .await
        .expect("link contact to business");
    sqlx::query(
        "UPDATE whatsapp_contacts SET last_inbound_at = $3, outbound_since_inbound = 0 \
         WHERE community_id = $1 AND wa_id = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(wa_id)
    .bind(Utc::now() - Duration::minutes(1))
    .execute(&fx.pool)
    .await
    .expect("open the service window for the draft");

    fx.command(
        &agent,
        KIND_WHATSAPP_SEND_REQUEST,
        json!({
            "v": 1,
            "requestId": Uuid::new_v4().to_string(),
            "to": "+27821230025",
            "text": "Thank you for replying.",
        }),
    )
    .await
    .expect("agent creates a draft before the ordinary inbound reply");
    let draft = fx
        .state
        .db
        .whatsapp_list_drafts(fx.community(), 10)
        .await
        .expect("list drafts")
        .into_iter()
        .next()
        .expect("one pending draft");

    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &inbound(wa_id, "wamid.OWNER-DRAFT-STOP", "Can we talk this week?"),
        )
        .await,
        StatusCode::OK
    );

    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH_DECISION,
        json!({"v": 1, "draftId": draft.id.to_string(), "decision": "approve"}),
    )
    .await
    .expect("owner can approve the in-window free-text draft");
    fx.run_sender(Utc::now()).await;
    assert_eq!(fx.graph.send_count(), 1, "the approved draft reaches Graph");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_later_opt_out_upgrades_a_legacy_reply_stop_and_blocks_every_sibling_fence() {
    let fx = fixture().await;
    let business_id = "business-opt-out-stop";
    let source = "27821230026";
    let other = "27821230027";
    for wa_id in [source, other] {
        fx.state
            .db
            .whatsapp_ensure_contact(fx.community(), wa_id, None)
            .await
            .expect("create linked contact");
        fx.state
            .db
            .whatsapp_set_lead(fx.community(), wa_id, business_id)
            .await
            .expect("link contact to business");
    }
    let legacy_created_at = base() - Duration::days(1);
    sqlx::query(
        "INSERT INTO whatsapp_business_stops \
         (community_id, business_id, source_wa_id, reason, matched_rule, created_at) \
         VALUES ($1, $2, $3, 'inbound reply received', NULL, $4)",
    )
    .bind(fx.community().as_uuid())
    .bind(business_id)
    .bind(source)
    .bind(legacy_created_at)
    .execute(&fx.pool)
    .await
    .expect("insert pre-opt-out legacy reply row");
    let queued_before_opt_out = buzz_db::whatsapp::NewOutboundMessage {
        id: Uuid::new_v4(),
        wa_id: other.into(),
        kind: "template".into(),
        body: "Hi Thabo".into(),
        template_name: Some("intro".into()),
        template_language: Some("en".into()),
        params: json!(["Thabo"]),
        state: "queued".into(),
        idempotency_key: format!("legacy-upgrade-queued:{}", Uuid::new_v4()),
        batch_id: None,
        batch_idx: None,
        new_chat: false,
        sender_pubkey: fx.owner.public_key().to_bytes().to_vec(),
    };
    fx.state
        .db
        .whatsapp_insert_outbound(fx.community(), &queued_before_opt_out)
        .await
        .expect("insert sibling row before opt-out");

    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &inbound(source, "wamid.BUSINESS-OPTOUT", "STOP")
        )
        .await,
        StatusCode::OK
    );
    let upgraded: (String, String, DateTime<Utc>) = sqlx::query_as(
        "SELECT source_wa_id, reason, created_at FROM whatsapp_business_stops \
         WHERE community_id = $1 AND business_id = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(business_id)
    .fetch_one(&fx.pool)
    .await
    .expect("upgraded business stop");
    assert_eq!(upgraded.0, source);
    assert_eq!(upgraded.1, "contact opted out");
    assert_eq!(
        upgraded.2, legacy_created_at,
        "upgrading the legacy row preserves its original ledger timestamp"
    );
    let skipped = fx
        .state
        .db
        .whatsapp_get_message(fx.community(), queued_before_opt_out.id)
        .await
        .expect("queued sibling row query")
        .expect("queued sibling row exists");
    assert_eq!(skipped.state, "skipped");
    assert!(
        skipped
            .skip_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("whole business")),
        "an opt-out upgrade skips already queued sibling work"
    );
    let stops = fx
        .state
        .db
        .whatsapp_list_business_stops(fx.community(), 50)
        .await
        .expect("business-stop list");
    assert_eq!(stops.len(), 1);
    assert_eq!(stops[0].business_id, business_id);
    assert_eq!(stops[0].reason, "contact opted out");
    assert_eq!(stops[0].created_at, legacy_created_at);

    let other_contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), other)
        .await
        .expect("sibling contact query")
        .expect("sibling contact exists");
    let contacts = crate::api::whatsapp::contacts_view(
        &fx.state,
        fx.community(),
        std::slice::from_ref(&other_contact),
        Utc::now(),
    )
    .await
    .expect("contact view");
    assert_eq!(contacts["contacts"][0]["businessOutreachStopped"], true);
    assert_eq!(
        contacts["contacts"][0]["businessStopReason"],
        "contact opted out"
    );

    // GUARD: the upsert changes the legacy row to a durable opt-out stop. All later send
    // fences must refuse the sibling, including preflight, batch planning, and atomic claim.
    let other_e164 = format!("+{other}");
    let direct_refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_SEND_REQUEST,
            json!({
                "v": 1,
                "requestId": Uuid::new_v4().to_string(),
                "to": other_e164.clone(),
                "template": {"name": "intro", "language": "en", "params": ["Thabo"]},
            }),
        )
        .await,
    );
    assert!(
        direct_refusal.contains("whole business"),
        "{direct_refusal}"
    );

    let batch_refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_BATCH,
            batch_for_business(Uuid::new_v4(), business_id, &[other_e164.as_str()]),
        )
        .await,
    );
    assert!(batch_refusal.contains("whole business"), "{batch_refusal}");

    let stale_sibling_row = buzz_db::whatsapp::NewOutboundMessage {
        id: Uuid::new_v4(),
        wa_id: other.into(),
        kind: "template".into(),
        body: "Hi Thabo".into(),
        template_name: Some("intro".into()),
        template_language: Some("en".into()),
        params: json!(["Thabo"]),
        state: "queued".into(),
        idempotency_key: format!("legacy-upgrade-claim:{}", Uuid::new_v4()),
        batch_id: None,
        batch_idx: None,
        new_chat: false,
        sender_pubkey: fx.owner.public_key().to_bytes().to_vec(),
    };
    fx.state
        .db
        .whatsapp_insert_outbound(fx.community(), &stale_sibling_row)
        .await
        .expect("insert sibling row after opt-out");
    assert!(
        !fx.state
            .db
            .whatsapp_claim_message(
                fx.community(),
                stale_sibling_row.id,
                fx.connection_id().await,
                Uuid::new_v4(),
                base() + Duration::minutes(2),
                base(),
            )
            .await
            .expect("upgraded business claim result"),
        "the final worker claim refuses a sibling after a legacy row is upgraded"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn an_unknown_business_stop_and_never_contact_block_every_send_fence() {
    let fx = fixture().await;
    let business_id = "business-outreach-safety";
    let source = "27821230021";
    let sibling = "27821230022";
    for wa_id in [source, sibling] {
        fx.state
            .db
            .whatsapp_ensure_contact(fx.community(), wa_id, None)
            .await
            .expect("create linked contact");
        fx.state
            .db
            .whatsapp_set_lead(fx.community(), wa_id, business_id)
            .await
            .expect("link contact to business");
    }
    sqlx::query(
        "INSERT INTO whatsapp_business_stops \
         (community_id, business_id, source_wa_id, reason, matched_rule) \
         VALUES ($1, $2, $3, $4, NULL)",
    )
    .bind(fx.community().as_uuid())
    .bind(business_id)
    .bind(source)
    .bind("future safety reason")
    .execute(&fx.pool)
    .await
    .expect("insert unknown business stop");

    // GUARD: the shared active-stop predicate in direct preflight and the atomic claim must
    // fail closed for every reason except the known inert legacy reply reason.
    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_SEND_REQUEST,
            json!({
                "v": 1,
                "requestId": Uuid::new_v4().to_string(),
                "to": format!("+{sibling}"),
                "template": {"name": "intro", "language": "en", "params": ["Thabo"]},
            }),
        )
        .await,
    );
    assert!(refusal.contains("whole business"), "{refusal}");

    let atomic_business_row = buzz_db::whatsapp::NewOutboundMessage {
        id: Uuid::new_v4(),
        wa_id: sibling.into(),
        kind: "template".into(),
        body: "Hi Thabo".into(),
        template_name: Some("intro".into()),
        template_language: Some("en".into()),
        params: json!(["Thabo"]),
        state: "queued".into(),
        idempotency_key: format!("business-claim:{}", Uuid::new_v4()),
        batch_id: None,
        batch_idx: None,
        new_chat: false,
        sender_pubkey: fx.owner.public_key().to_bytes().to_vec(),
    };
    fx.state
        .db
        .whatsapp_insert_outbound(fx.community(), &atomic_business_row)
        .await
        .expect("insert stale business row");
    assert!(
        !fx.state
            .db
            .whatsapp_claim_message(
                fx.community(),
                atomic_business_row.id,
                fx.connection_id().await,
                Uuid::new_v4(),
                base() + Duration::minutes(2),
                base(),
            )
            .await
            .expect("business claim result"),
        "the final atomic claim fence rejects a row behind an unknown business stop"
    );

    let never_contact = "+27821230023";
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SAFETY_ACTION,
        json!({
            "v": 1,
            "action": "never_contact_add",
            "waId": never_contact,
            "reason": "owner privacy request",
        }),
    )
    .await
    .expect("add never-contact entry");
    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_BATCH,
            batch(Uuid::new_v4(), &[never_contact]),
        )
        .await,
    );
    assert!(refusal.contains("never-contact"), "{refusal}");
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), "27821230023", None)
        .await
        .expect("never-contact test contact");
    let atomic_never_contact_row = buzz_db::whatsapp::NewOutboundMessage {
        id: Uuid::new_v4(),
        wa_id: "27821230023".into(),
        kind: "template".into(),
        body: "Hi Thabo".into(),
        template_name: Some("intro".into()),
        template_language: Some("en".into()),
        params: json!(["Thabo"]),
        state: "queued".into(),
        idempotency_key: format!("never-contact-claim:{}", Uuid::new_v4()),
        batch_id: None,
        batch_idx: None,
        new_chat: false,
        sender_pubkey: fx.owner.public_key().to_bytes().to_vec(),
    };
    fx.state
        .db
        .whatsapp_insert_outbound(fx.community(), &atomic_never_contact_row)
        .await
        .expect("insert stale never-contact row");
    assert!(
        !fx.state
            .db
            .whatsapp_claim_message(
                fx.community(),
                atomic_never_contact_row.id,
                fx.connection_id().await,
                Uuid::new_v4(),
                base() + Duration::minutes(2),
                base(),
            )
            .await
            .expect("never-contact claim result"),
        "the final atomic claim fence rejects a row that predates a never-contact decision"
    );

    let (action, detail): (String, Value) = sqlx::query_as(
        "SELECT action, detail FROM audit_log WHERE community_id = $1 AND object_id = $2 \
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(fx.community().as_uuid())
    .bind("27821230023")
    .fetch_one(&fx.pool)
    .await
    .expect("never-contact audit entry");
    assert_eq!(action, "whatsapp_outreach_safety_changed");
    assert_eq!(detail["action"], "never_contact_add");

    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SAFETY_ACTION,
        json!({
            "v": 1,
            "action": "never_contact_undo",
            "waId": never_contact,
        }),
    )
    .await
    .expect("undo never-contact entry");
    let (action, detail): (String, Value) = sqlx::query_as(
        "SELECT action, detail FROM audit_log WHERE community_id = $1 AND object_id = $2 \
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(fx.community().as_uuid())
    .bind("27821230023")
    .fetch_one(&fx.pool)
    .await
    .expect("never-contact undo audit entry");
    assert_eq!(action, "whatsapp_outreach_safety_changed");
    assert_eq!(detail["action"], "never_contact_undo");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_redelivered_stop_still_opts_out_after_a_half_finished_first_delivery() {
    let fx = fixture().await;
    // The first delivery died right after the message row was stored: no window, no
    // opt-out, no Colony post.
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), "27821230004", Some("Thabo"))
        .await
        .expect("contact");
    fx.state
        .db
        .whatsapp_insert_inbound(
            fx.community(),
            "27821230004",
            "text",
            "stop",
            "wamid.IN4",
            Utc::now(),
        )
        .await
        .expect("half stored message");

    // GUARD: the stop-word check in `inbound::handle_message` runs on every delivery, not only
    // the first. If it only ran for a newly stored message the opt-out would be lost for good.
    assert_eq!(
        fx.deliver(APP_SECRET, &inbound("27821230004", "wamid.IN4", "stop"))
            .await,
        StatusCode::OK
    );
    let contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), "27821230004")
        .await
        .expect("contact")
        .expect("exists");
    assert!(
        contact.opted_out_at.is_some(),
        "the redelivered stop opts the contact out"
    );
    assert!(
        contact.last_inbound_at.is_some(),
        "the redelivery opens the window"
    );
    let stored = fx.thread("27821230004").await;
    assert_eq!(stored.len(), 1);
    assert!(
        stored[0].event_id.is_some(),
        "the redelivery finishes the Colony post"
    );
}

fn button_tap(from: &str, wamid: &str, title: &str) -> String {
    json!({"object": "whatsapp_business_account", "entry": [{"id": WABA_ID, "changes": [{
    "field": "messages",
    "value": {
        "messaging_product": "whatsapp",
        "metadata": {"display_phone_number": "27820000000", "phone_number_id": PHONE_ID},
        "contacts": [{"profile": {"name": "Naledi"}, "wa_id": from}],
        "messages": [{"from": from, "id": wamid, "timestamp": Utc::now().timestamp().to_string(),
                      "type": "button", "button": {"text": title, "payload": "x"}}]
    }}]}]})
    .to_string()
}

fn sticker_hook(from: &str, wamid: &str, media_id: &str) -> String {
    json!({"object": "whatsapp_business_account", "entry": [{"id": WABA_ID, "changes": [{
    "field": "messages",
    "value": {
        "messaging_product": "whatsapp",
        "metadata": {"display_phone_number": "27820000000", "phone_number_id": PHONE_ID},
        "contacts": [{"profile": {"name": "Kensington Guest House"}, "wa_id": from}],
        "messages": [{"from": from, "id": wamid, "timestamp": Utc::now().timestamp().to_string(),
                      "type": "sticker",
                      "sticker": {"id": media_id, "mime_type": "image/webp", "animated": false}}]
    }}]}]})
    .to_string()
}

async fn media_of(fx: &Fixture, wa_id: &str) -> buzz_db::whatsapp::WhatsappMedia {
    let message = fx.thread(wa_id).await.remove(0);
    fx.state
        .db
        .whatsapp_get_media(fx.community(), message.id)
        .await
        .expect("media lookup")
        .expect("the message has a media record")
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn an_inbound_sticker_keeps_its_media_id_and_a_failed_download_leaves_a_retry_record() {
    // GUARD: `whatsapp_set_inbound_media` in `inbound::handle_message`. Without it the sticker
    // is the bare text "[sticker]" and the Meta media id is lost.
    let fx = fixture().await;
    let wa = "27821239001";
    fx.graph.script_media(
        Err(GraphError::Unavailable("timeout".into())),
        Err(DownloadError::Graph(GraphError::Unavailable(
            "timeout".into(),
        ))),
    );
    assert_eq!(
        fx.deliver(APP_SECRET, &sticker_hook(wa, "wamid.STK1", "MEDIA-77"))
            .await,
        StatusCode::OK,
        "a failed download never fails the webhook"
    );
    let row = fx.thread(wa).await.remove(0);
    assert_eq!(
        (row.kind.as_str(), row.body.as_str()),
        ("media", "[sticker]")
    );
    let media = media_of(&fx, wa).await;
    assert_eq!(media.media["mediaId"], "MEDIA-77");
    assert_eq!(media.media["mime"], "image/webp");
    // GUARD: the failure is a durable record with a backoff, not a log line.
    assert_eq!(media.state.as_deref(), Some("pending"));
    assert_eq!(media.attempts, 1);
    assert!(media.retry_at.is_some_and(|at| at > Utc::now()));
    assert_eq!(media.error.as_deref(), Some("timeout"));
    // The chat still has its Colony message, flagged as not downloaded yet.
    let channel = fx.outreach_channel().await;
    let events = channel_events(&fx, channel, wa).await;
    // The thread root and the sticker can share a second, so find the sticker by its tag.
    let posted = events
        .iter()
        .find(|event| event.2.to_string().contains("wa-media"))
        .expect("the sticker was posted");
    assert!(posted.0.contains("still downloading"), "{}", posted.0);

    // A redelivery of the same webhook changes nothing.
    assert_eq!(
        fx.deliver(APP_SECRET, &sticker_hook(wa, "wamid.STK1", "MEDIA-77"))
            .await,
        StatusCode::OK
    );
    assert_eq!(fx.thread(wa).await.len(), 1);
    assert_eq!(media_of(&fx, wa).await.attempts, 1);

    // The thread API tells the app what happened.
    let view =
        crate::api::whatsapp::thread_view(&fx.state, fx.community(), wa, 50, true, Utc::now())
            .await
            .expect("thread");
    assert_eq!(view["messages"][0]["media"]["type"], "sticker");
    assert_eq!(view["messages"][0]["media"]["state"], "pending");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn an_unopenable_token_is_recorded_with_backoff_inline_and_in_sender_repair() {
    let fx = fixture().await;
    // Keep webhook authentication usable, but tamper only with the saved access-token envelope.
    sqlx::query("UPDATE whatsapp_connections SET sealed_token = $2 WHERE community_id = $1")
        .bind(fx.community().as_uuid())
        .bind(vec![0_u8; 32])
        .execute(&fx.pool)
        .await
        .expect("tamper access-token envelope");

    let wa = "27821239008";
    assert_eq!(
        fx.deliver(APP_SECRET, &sticker_hook(wa, "wamid.STK8", "MEDIA-84"))
            .await,
        StatusCode::OK
    );
    let first = media_of(&fx, wa).await;
    assert_eq!(first.state.as_deref(), Some("pending"));
    assert_eq!(first.attempts, 1);
    assert_eq!(first.error.as_deref(), Some("token_unavailable"));
    let first_retry_at = first.retry_at.expect("inline backoff scheduled");
    assert!(first_retry_at > Utc::now());

    // GUARD: an unopenable token also advances the durable backoff instead of leaving this
    // oldest row immediately due on every sender pass.
    let connection = fx
        .state
        .db
        .whatsapp_get_connection(fx.community())
        .await
        .expect("connection lookup")
        .expect("connected number");
    let repair_at = first_retry_at + Duration::seconds(1);
    media::repair(
        &fx.state,
        &fx.tenant,
        std::slice::from_ref(&connection),
        None,
        repair_at,
    )
    .await;
    let second = media_of(&fx, wa).await;
    assert_eq!(second.state.as_deref(), Some("pending"));
    assert_eq!(second.attempts, 2);
    assert_eq!(second.error.as_deref(), Some("token_unavailable"));
    assert!(second.retry_at.is_some_and(|at| at > repair_at));
    assert_eq!(
        fx.graph.tokens_seen.lock().expect("token lock").len(),
        1,
        "media is not sent to Graph without an opened token"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_file_meta_no_longer_has_is_gone_and_only_a_failed_download_can_be_retried() {
    let fx = fixture().await;
    let wa = "27821239002";
    fx.graph.script_media(
        Err(GraphError::Rejected {
            http_status: 404,
            code: None,
            message: String::new(),
        }),
        Err(DownloadError::TooLarge),
    );
    assert_eq!(
        fx.deliver(APP_SECRET, &sticker_hook(wa, "wamid.STK2", "MEDIA-78"))
            .await,
        StatusCode::OK
    );
    let media = media_of(&fx, wa).await;
    assert_eq!(media.state.as_deref(), Some("gone"));
    assert_eq!(media.error.as_deref(), Some("not_found"));

    let retry = |id: Uuid| update(wa, json!({"retryMedia": id.to_string()}));
    let outcome = fx
        .command(
            &fx.owner,
            KIND_WHATSAPP_CONTACT_UPDATE,
            retry(media.message_id),
        )
        .await
        .expect("owner command");
    assert!(
        outcome.message.contains("nothing to retry"),
        "a gone file is not restarted: {}",
        outcome.message
    );
    assert_eq!(media_of(&fx, wa).await.state.as_deref(), Some("gone"));

    // A download that gave up can be retried by someone who may reply, and nobody else.
    sqlx::query(
        "UPDATE whatsapp_messages SET media_state = 'failed', media_error = 'timeout', \
             media_attempts = 8 WHERE community_id = $1 AND id = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(media.message_id)
    .execute(&fx.pool)
    .await
    .expect("mark failed");
    let stranger = Keys::generate();
    let refusal = rejection(
        fx.command(
            &stranger,
            KIND_WHATSAPP_CONTACT_UPDATE,
            retry(media.message_id),
        )
        .await,
    );
    assert!(refusal.contains("only the owner"), "{refusal}");
    assert_eq!(media_of(&fx, wa).await.state.as_deref(), Some("failed"));
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_CONTACT_UPDATE,
        retry(media.message_id),
    )
    .await
    .expect("owner retries");
    let again = media_of(&fx, wa).await;
    assert_eq!(again.state.as_deref(), Some("pending"));
    assert_eq!(again.attempts, 0);
    assert!(again.retry_at.is_some_and(|at| at <= Utc::now()));
    // Another contact's message id is not retryable through this contact.
    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_CONTACT_UPDATE,
            update(
                "27821239003",
                json!({"retryMedia": media.message_id.to_string()}),
            ),
        )
        .await,
    );
    assert!(
        refusal.contains("no such media") || refusal.contains("no such contact"),
        "{refusal}"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_file_over_the_cap_is_marked_too_large_and_never_retried() {
    let fx = fixture().await;
    let wa = "27821239004";
    fx.graph.script_media(
        Ok(MediaInfo {
            url: "https://lookaside.fbsbx.com/x".into(),
            mime_type: None,
            sha256: None,
            file_size: Some(super::media::MAX_MEDIA_BYTES + 1),
        }),
        Ok(vec![]),
    );
    assert_eq!(
        fx.deliver(APP_SECRET, &sticker_hook(wa, "wamid.STK3", "MEDIA-79"))
            .await,
        StatusCode::OK
    );
    let media = media_of(&fx, wa).await;
    assert_eq!(media.state.as_deref(), Some("failed"));
    assert_eq!(media.error.as_deref(), Some("too_large"));
    let reset = fx
        .state
        .db
        .whatsapp_media_reset(fx.community(), media.message_id, Utc::now())
        .await
        .expect("reset");
    assert!(!reset, "retrying cannot make a file smaller");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn the_sender_loop_retries_a_due_download_and_leaves_a_not_yet_due_one_alone() {
    let fx = fixture().await;
    let wa = "27821239005";
    fx.graph.script_media(
        Err(GraphError::Unavailable("timeout".into())),
        Err(DownloadError::Graph(GraphError::Unavailable(
            "timeout".into(),
        ))),
    );
    fx.deliver(APP_SECRET, &sticker_hook(wa, "wamid.STK4", "MEDIA-80"))
        .await;
    let first = media_of(&fx, wa).await;
    assert_eq!(first.attempts, 1);
    let retry_at = first.retry_at.expect("scheduled");

    // Before the backoff ends nothing is fetched again.
    fx.run_sender(retry_at - Duration::seconds(5)).await;
    assert_eq!(media_of(&fx, wa).await.attempts, 1);
    // After it, the loop tries again and records the next failure with a longer wait.
    fx.run_sender(retry_at + Duration::seconds(1)).await;
    let second = media_of(&fx, wa).await;
    assert_eq!(second.attempts, 2);
    assert!(second.retry_at.expect("scheduled") > retry_at);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_button_tap_is_the_reply_and_not_interested_opts_out() {
    let fx = fixture().await;
    // The synced template keeps its quick-reply button.
    let templates = fx
        .state
        .db
        .whatsapp_list_templates(fx.community())
        .await
        .expect("templates");
    assert_eq!(templates[0].buttons[0]["text"], "Not interested");

    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &button_tap("27821230005", "wamid.IN5", "Tell me more")
        )
        .await,
        StatusCode::OK
    );
    let after_tap = fx.thread("27821230005").await;
    assert_eq!(after_tap.len(), 1);
    assert_eq!(
        after_tap[0].body, "Tell me more",
        "the tapped button is the reply text"
    );
    let contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), "27821230005")
        .await
        .expect("c")
        .expect("exists");
    assert!(contact.opted_out_at.is_none() && contact.last_inbound_at.is_some());

    // GUARD: `is_opt_out_button` in `inbound::handle_message`. Without it the tap is only text.
    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &button_tap("27821230006", "wamid.IN6", "Not interested")
        )
        .await,
        StatusCode::OK
    );
    let contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), "27821230006")
        .await
        .expect("c")
        .expect("exists");
    assert!(
        contact.opted_out_at.is_some(),
        "Not interested opts the contact out"
    );
    assert_eq!(fx.thread("27821230006").await[0].body, "Not interested");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn template_titles_default_from_the_body_rename_and_survive_sync() {
    let fx = fixture().await;
    let list = || async {
        fx.state
            .db
            .whatsapp_list_templates(fx.community())
            .await
            .expect("templates")
    };
    let first = list().await;
    assert_eq!(first[0].name, "intro");
    assert_eq!(
        first[0].title, "Hi it is Sam from Horizon",
        "default title comes from the body"
    );
    assert!(!first[0].title_custom);

    let agent = Keys::generate();
    fx.state
        .db
        .add_member(
            fx.community(),
            fx.outreach_channel().await,
            &agent.public_key().to_bytes(),
            MemberRole::Member,
            Some(&fx.owner.public_key().to_bytes()),
        )
        .await
        .expect("agent joins Outreach");
    let title = |value: &str, propose: bool| json!({"v": 1, "templateTitle": {"template": "intro", "title": value, "propose": propose}});

    // An agent can only propose.
    fx.command(&agent, KIND_WHATSAPP_SETTINGS, title("Intro offer", true))
        .await
        .expect("agent proposes");
    let proposed = list().await;
    assert_eq!(
        proposed[0].title, "Hi it is Sam from Horizon",
        "a proposal changes nothing"
    );
    assert_eq!(proposed[0].proposed_title.as_deref(), Some("Intro offer"));
    // GUARD: the owner or admin check in `handle_settings` for a rename (propose = false).
    let refusal = rejection(
        fx.command(&agent, KIND_WHATSAPP_SETTINGS, title("Mine now", false))
            .await,
    );
    assert!(refusal.contains("only the owner or an admin"), "{refusal}");

    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SETTINGS,
        title("Intro offer", false),
    )
    .await
    .expect("owner renames");
    let renamed = list().await;
    assert_eq!(renamed[0].title, "Intro offer");
    assert!(renamed[0].title_custom && renamed[0].proposed_title.is_none());

    // GUARD: `CASE WHEN whatsapp_templates.title_custom` in `whatsapp_replace_templates`.
    // A later sync must not overwrite the owner's title with the default.
    connect::sync_templates(&fx.state, &fx.tenant)
        .await
        .expect("resync");
    assert_eq!(list().await[0].title, "Intro offer");

    // Agents can use the title; the Meta name stays the send key.
    let created = fx
        .command(
            &fx.owner,
            KIND_WHATSAPP_BATCH,
            json!({"v": 1, "batchId": Uuid::new_v4().to_string(), "template": "Intro offer", "language": "en",
                   "rows": [{"to": "+27820000011", "params": ["Thabo"]}]}),
        )
        .await
        .expect("a batch by title");
    assert!(
        created.message.starts_with("pending approval"),
        "{}",
        created.message
    );
    let rows: Vec<String> = sqlx::query_scalar("SELECT template_name FROM whatsapp_messages WHERE community_id = $1 AND batch_id IS NOT NULL")
        .bind(fx.community().as_uuid())
        .fetch_all(&fx.pool)
        .await
        .expect("rows");
    assert_eq!(
        rows,
        vec!["intro".to_string()],
        "the row keeps the Meta name as its send key"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn agent_messages_are_drafts_the_owner_approves_edits_or_rejects() {
    let fx = fixture().await;
    let agent = Keys::generate();
    fx.state
        .db
        .add_member(
            fx.community(),
            fx.outreach_channel().await,
            &agent.public_key().to_bytes(),
            MemberRole::Member,
            Some(&fx.owner.public_key().to_bytes()),
        )
        .await
        .expect("agent joins Outreach");
    let send = |to: &str, body: &str| json!({"v": 1, "requestId": Uuid::new_v4().to_string(), "to": to, "text": body});
    let decide = |draft: Uuid, decision: &str| json!({"v": 1, "draftId": draft.to_string(), "decision": decision});
    let drafts = || async {
        fx.state
            .db
            .whatsapp_list_drafts(fx.community(), 50)
            .await
            .expect("drafts")
    };

    // The owner typing in Colony is the approval: it is queued and goes out at once.
    assert_eq!(
        fx.deliver(APP_SECRET, &inbound("27821230008", "wamid.IN8", "Hello"))
            .await,
        StatusCode::OK
    );
    let owner_send = fx
        .command(
            &fx.owner,
            KIND_WHATSAPP_SEND_REQUEST,
            send("+27821230008", "Owner here"),
        )
        .await
        .expect("owner sends");
    assert!(
        owner_send.message.starts_with("queued"),
        "{}",
        owner_send.message
    );
    fx.run_sender(Utc::now()).await;
    assert_eq!(
        fx.graph.send_count(),
        1,
        "an owner's own message is sent at once"
    );

    // An agent's message is a draft.
    assert_eq!(
        fx.deliver(APP_SECRET, &inbound("27821230007", "wamid.IN7", "Hello"))
            .await,
        StatusCode::OK
    );
    let made = fx
        .command(
            &agent,
            KIND_WHATSAPP_SEND_REQUEST,
            send("+27821230007", "Hi Thabo"),
        )
        .await
        .expect("agent drafts");
    assert!(
        made.message.starts_with("draft pending approval"),
        "{}",
        made.message
    );

    // GUARD: `initial_state` in sender.rs and the sender reading only 'queued'/'ready'.
    // If an agent message were queued, this would call Graph.
    fx.run_sender(Utc::now()).await;
    fx.run_sender(Utc::now() + Duration::minutes(30)).await;
    assert_eq!(
        fx.graph.send_count(),
        1,
        "a pending draft never reaches Graph"
    );
    let pending = drafts().await;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].state, "draft");
    let draft_id = pending[0].id;
    assert!(
        pending[0].event_id.is_some(),
        "the draft is shown in the contact's thread"
    );

    // GUARD: 'draft' counts as pending in `whatsapp_count_pending_outbound`.
    let refusal = rejection(
        fx.command(
            &agent,
            KIND_WHATSAPP_SEND_REQUEST,
            send("+27821230007", "And another"),
        )
        .await,
    );
    assert!(refusal.contains("one message at a time"), "{refusal}");

    // Only the owner or an admin decides.
    let refusal = rejection(
        fx.command(
            &agent,
            KIND_WHATSAPP_BATCH_DECISION,
            decide(draft_id, "approve"),
        )
        .await,
    );
    assert!(refusal.contains("only the owner or an admin"), "{refusal}");
    fx.run_sender(Utc::now()).await;
    assert_eq!(fx.graph.send_count(), 1);

    // Approve with an edit: the relay sends exactly the edited text, once.
    let mut approve = decide(draft_id, "approve");
    approve["text"] = json!("Hi Thabo, thanks for getting back to us");
    fx.command(&fx.owner, KIND_WHATSAPP_BATCH_DECISION, approve)
        .await
        .expect("owner approves with an edit");
    fx.run_sender(Utc::now()).await;
    fx.run_sender(Utc::now()).await;
    assert_eq!(fx.graph.send_count(), 2);
    assert_eq!(
        fx.graph.sends.lock().expect("sends").last(),
        Some(&SendRequest::Text {
            to: "27821230007".into(),
            body: "Hi Thabo, thanks for getting back to us".into()
        })
    );
    // A second decision on the same draft changes nothing.
    let again = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_BATCH_DECISION,
            decide(draft_id, "reject"),
        )
        .await,
    );
    assert!(again.starts_with("duplicate"), "{again}");

    // A rejected draft is never sent.
    assert_eq!(
        fx.deliver(APP_SECRET, &inbound("27821230009", "wamid.IN9", "Hello"))
            .await,
        StatusCode::OK
    );
    fx.command(
        &agent,
        KIND_WHATSAPP_SEND_REQUEST,
        send("+27821230009", "Pitch"),
    )
    .await
    .expect("agent drafts again");
    let second = drafts().await;
    assert_eq!(second.len(), 1);
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH_DECISION,
        decide(second[0].id, "reject"),
    )
    .await
    .expect("owner rejects");
    fx.run_sender(Utc::now() + Duration::minutes(5)).await;
    assert_eq!(fx.graph.send_count(), 2, "a rejected draft is never sent");
    let stored = fx
        .state
        .db
        .whatsapp_get_message(fx.community(), second[0].id)
        .await
        .expect("message")
        .expect("exists");
    assert_eq!(stored.state, "rejected");
    assert!(drafts().await.is_empty());
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn an_outreach_agent_cannot_open_a_new_chat_outside_an_approved_batch() {
    let fx = fixture().await;
    let agent = Keys::generate();
    fx.state
        .db
        .add_member(
            fx.community(),
            fx.outreach_channel().await,
            &agent.public_key().to_bytes(),
            MemberRole::Member,
            Some(&fx.owner.public_key().to_bytes()),
        )
        .await
        .expect("agent joins Outreach");
    let opener = json!({
        "v": 1,
        "requestId": Uuid::new_v4().to_string(),
        "to": "+27821230021",
        "template": {"name": "intro", "language": "en", "params": ["Thabo"]},
    });

    // GUARD: `check_send` refuses a template to a new chat unless the sender is an owner or admin.
    let refusal = rejection(fx.command(&agent, KIND_WHATSAPP_SEND_REQUEST, opener).await);
    assert!(
        refusal.contains("new chats need an approved batch"),
        "{refusal}"
    );
    fx.run_sender(Utc::now()).await;
    assert_eq!(
        fx.graph.send_count(),
        0,
        "a refused opener never reaches Graph"
    );
    assert!(
        fx.state
            .db
            .whatsapp_list_drafts(fx.community(), 50)
            .await
            .expect("drafts")
            .is_empty(),
        "a refused opener leaves no draft behind"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_managed_agent_with_an_admin_role_row_still_only_drafts() {
    let fx = fixture().await;
    let agent = Keys::generate();
    let community = fx.community();
    let agent_bytes = agent.public_key().to_bytes();
    let owner_bytes = fx.owner.public_key().to_bytes();
    fx.state
        .db
        .ensure_user(community, &owner_bytes)
        .await
        .expect("owner user");
    fx.state
        .db
        .ensure_user(community, &agent_bytes)
        .await
        .expect("agent user");
    fx.state
        .db
        .set_agent_owner(community, &agent_bytes, &owner_bytes)
        .await
        .expect("bind the managed agent to its owner");
    fx.state
        .db
        .add_member(
            community,
            fx.outreach_channel().await,
            &agent_bytes,
            MemberRole::Member,
            Some(&owner_bytes),
        )
        .await
        .expect("agent joins Outreach");
    // The mistake being guarded: someone gives the agent an admin role row.
    fx.state
        .db
        .add_relay_member(community, &agent.public_key().to_hex(), "admin", None)
        .await
        .expect("agent holds an admin row");
    assert_eq!(
        fx.deliver(APP_SECRET, &inbound("27821230022", "wamid.IN22", "Hello"))
            .await,
        StatusCode::OK
    );

    // GUARD: `access_for` never grants OwnerAdmin to a managed agent. Without it
    // the message is `queued` and the sender calls Graph.
    let made = fx
        .command(
            &agent,
            KIND_WHATSAPP_SEND_REQUEST,
            json!({"v": 1, "requestId": Uuid::new_v4().to_string(), "to": "+27821230022", "text": "Hi Thabo"}),
        )
        .await;
    let message = match made {
        Ok(result) => result.message,
        Err(error) => panic!("agent send failed: {error:?}"),
    };
    assert!(message.starts_with("draft pending approval"), "{message}");
    fx.run_sender(Utc::now()).await;
    assert_eq!(
        fx.graph.send_count(),
        0,
        "an agent message waits for the owner even with an admin row"
    );
    // And it cannot approve its own draft.
    let drafts = fx
        .state
        .db
        .whatsapp_list_drafts(fx.community(), 50)
        .await
        .expect("drafts");
    assert_eq!(drafts.len(), 1);
    let own_approval = rejection(
        fx.command(
            &agent,
            KIND_WHATSAPP_BATCH_DECISION,
            json!({"v": 1, "draftId": drafts[0].id.to_string(), "decision": "approve"}),
        )
        .await,
    );
    assert!(own_approval.contains("owner or an admin"), "{own_approval}");
    fx.run_sender(Utc::now()).await;
    assert_eq!(fx.graph.send_count(), 0);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn free_text_needs_the_window_and_never_two_messages_in_a_row() {
    let fx = fixture().await;
    let text = |to: &str, body: &str| json!({"v": 1, "requestId": Uuid::new_v4().to_string(), "to": to, "text": body});
    // No inbound message yet: the window is closed.
    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_SEND_REQUEST,
            text("+27821230003", "hi"),
        )
        .await,
    );
    assert!(refusal.contains("24 hour window"), "{refusal}");

    assert_eq!(
        fx.deliver(APP_SECRET, &inbound("27821230003", "wamid.IN3", "Hello"))
            .await,
        StatusCode::OK
    );
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SEND_REQUEST,
        text("+27821230003", "Hi Thabo"),
    )
    .await
    .expect("inside the window the text is queued");

    // GUARD: `whatsapp_count_pending_outbound` in `enqueue_send`.
    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_SEND_REQUEST,
            text("+27821230003", "Again"),
        )
        .await,
    );
    assert!(refusal.contains("one message at a time"), "{refusal}");

    fx.run_sender(Utc::now()).await;
    assert_eq!(fx.graph.send_count(), 1);
    let sent = fx.thread("27821230003").await;
    assert!(sent
        .iter()
        .any(|m| m.direction == "out" && m.state == "sent"));
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn pending_batch_never_sends_and_approved_rows_are_paced_capped_and_roll_over() {
    let fx = fixture().await;
    let agent = Keys::generate();
    let batch_id = Uuid::new_v4();
    let numbers = ["+27820000001", "+27820000002", "+27820000003"];

    // An agent that is not in the Outreach channel cannot prepare batches.
    let refusal = rejection(
        fx.command(&agent, KIND_WHATSAPP_BATCH, batch(batch_id, &numbers))
            .await,
    );
    assert!(
        refusal.contains("only the owner, admins, their agents and Outreach members"),
        "{refusal}"
    );

    fx.state
        .db
        .add_member(
            fx.community(),
            fx.outreach_channel().await,
            &agent.public_key().to_bytes(),
            MemberRole::Member,
            Some(&fx.owner.public_key().to_bytes()),
        )
        .await
        .expect("owner adds the agent to Outreach");
    let created = fx
        .command(&agent, KIND_WHATSAPP_BATCH, batch(batch_id, &numbers))
        .await
        .expect("a member agent prepares a batch");
    assert!(
        created.message.starts_with("pending approval"),
        "{}",
        created.message
    );

    // GUARD: the worker only reads 'queued' and 'ready' rows (`whatsapp_list_sendable`).
    // A pending batch is 'held'; if held rows were sendable this would send three.
    fx.run_sender(base()).await;
    fx.run_sender(base() + Duration::hours(3)).await;
    assert_eq!(fx.graph.send_count(), 0, "a pending batch must never send");

    // Only the owner or an admin decides.
    let decision =
        |decision: &str| json!({"v": 1, "batchId": batch_id.to_string(), "decision": decision});
    let refusal = rejection(
        fx.command(&agent, KIND_WHATSAPP_BATCH_DECISION, decision("approve"))
            .await,
    );
    assert!(refusal.contains("only the owner or an admin"), "{refusal}");
    fx.run_sender(base()).await;
    assert_eq!(fx.graph.send_count(), 0);

    fx.command(&fx.owner, KIND_WHATSAPP_BATCH_DECISION, decision("approve"))
        .await
        .expect("owner approves");

    // Outside 08:00 to 18:00 Johannesburg nothing goes (05:00 SAST).
    fx.run_sender(base() - Duration::hours(7)).await;
    assert_eq!(fx.graph.send_count(), 0, "outside the send window");

    // PACING: one new chat per pass, then a cap-aware interval.
    fx.run_sender(base()).await;
    assert_eq!(fx.graph.send_count(), 1);
    fx.run_sender(base()).await;
    assert_eq!(
        fx.graph.send_count(),
        1,
        "the gap since the last new chat has not passed"
    );
    fx.run_sender(base() + Duration::minutes(7)).await;
    assert_eq!(fx.graph.send_count(), 2);

    // CAP: the owner lowers the cap to 2 and the third row waits.
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SETTINGS,
        json!({"v": 1, "dailyNewChatCap": 2}),
    )
    .await
    .expect("owner sets the cap");
    fx.run_sender(base() + Duration::minutes(14)).await;
    assert_eq!(fx.graph.send_count(), 2, "the daily cap of new chats is 2");

    // ROLL-OVER: the unsent row goes out the next day.
    fx.run_sender(base() + Duration::hours(24)).await;
    assert_eq!(fx.graph.send_count(), 3);
    let counts = fx
        .state
        .db
        .whatsapp_complete_finished_batches(fx.community())
        .await
        .expect("finish batches");
    assert_eq!(
        counts,
        vec![batch_id],
        "an approved batch with nothing left is completed"
    );

    // Re-sending the same batch id is a no-op.
    let again = fx
        .command(&agent, KIND_WHATSAPP_BATCH, batch(batch_id, &numbers))
        .await
        .expect("idempotent re-send");
    assert!(again.message.starts_with("duplicate"), "{}", again.message);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn payment_recovery_requeues_only_eligible_failed_rows_once() {
    // GUARD: this runs the production Graph trait, sender, signed settings command and durable
    // row transition. Removing the failed-state, account-code or contact opt-out predicate makes
    // an assertion below fail.
    let fx = fixture().await;
    let plain_member = Keys::generate();
    fx.state
        .db
        .add_relay_member(
            fx.community(),
            &plain_member.public_key().to_hex(),
            "member",
            Some(&fx.owner.public_key().to_hex()),
        )
        .await
        .expect("plain relay member");
    let batch_id = approved_batch(
        &fx,
        &[
            "+27820001001",
            "+27820001002",
            "+27820001003",
            "+27820001004",
        ],
    )
    .await;
    let original_keys = batch_row_idempotency_keys(&fx, batch_id).await;

    // These are historic rows that existed before the payment refusal stopped the connection.
    // Create them while the account is still healthy: the production claim fence must reject
    // every attempt made after the actual 131042 below.
    let rows_before_pause = batch_rows(&fx, batch_id).await;
    let contact_refusal_lease = Uuid::new_v4();
    assert!(fx
        .state
        .db
        .whatsapp_claim_message(
            fx.community(),
            rows_before_pause[1].id,
            fx.connection_id().await,
            contact_refusal_lease,
            base() - Duration::minutes(19),
            base() - Duration::minutes(20),
        )
        .await
        .expect("claim recipient failure"));
    assert!(fx
        .state
        .db
        .whatsapp_fail_send(
            fx.community(),
            rows_before_pause[1].id,
            contact_refusal_lease,
            "131026",
            "This number is not on WhatsApp",
        )
        .await
        .expect("record recipient failure"));
    let opted_out_account_lease = Uuid::new_v4();
    assert!(fx
        .state
        .db
        .whatsapp_claim_message(
            fx.community(),
            rows_before_pause[2].id,
            fx.connection_id().await,
            opted_out_account_lease,
            base() - Duration::minutes(9),
            base() - Duration::minutes(10),
        )
        .await
        .expect("claim opted-out account failure"));
    assert!(fx
        .state
        .db
        .whatsapp_fail_send(
            fx.community(),
            rows_before_pause[2].id,
            opted_out_account_lease,
            "131042",
            "Business eligibility payment issue",
        )
        .await
        .expect("record historic account failure"));
    assert!(fx
        .state
        .db
        .whatsapp_opt_out(
            fx.community(),
            &rows_before_pause[2].wa_id,
            "stop",
            base() - Duration::minutes(8),
        )
        .await
        .expect("record late opt-out"));
    fx.graph.script_sends(vec![Err(GraphError::Rejected {
        http_status: 400,
        code: Some(131_042),
        message: "Business eligibility payment issue".into(),
    })]);

    fx.run_sender(base()).await;
    assert_eq!(
        fx.graph.send_count(),
        1,
        "the Graph stub recorded the initial definite payment refusal"
    );
    assert!(
        fx.number().await.meta_paused,
        "GUARD: a 131042 response pauses the number before more rows can be claimed"
    );
    let rows = batch_rows(&fx, batch_id).await;
    assert_eq!(
        rows.iter()
            .map(|row| row.state.as_str())
            .collect::<Vec<_>>(),
        vec!["failed", "failed", "failed", "ready"],
        "the failed row is durable and later batch rows still wait"
    );
    assert!(
        !fx.state
            .db
            .whatsapp_claim_message(
                fx.community(),
                rows[3].id,
                fx.connection_id().await,
                Uuid::new_v4(),
                base() + Duration::minutes(5),
                base() + Duration::seconds(4),
            )
            .await
            .expect("claim is fenced while account health is paused"),
        "GUARD: a second worker cannot claim a ready row after the first worker records 131042"
    );
    let notices = account_pause_notices(&fx, fx.outreach_channel().await).await;
    assert_eq!(notices.len(), 1, "the new account incident notifies once");
    assert!(notices[0].0.contains("payment problem"), "{:?}", notices[0]);
    let owner_tag = json!(["p", fx.owner.public_key().to_hex()]);
    let plain_member_tag = json!(["p", plain_member.public_key().to_hex()]);
    let tags = notices[0].1.as_array().expect("notice tags");
    assert!(
        tags.iter().any(|tag| tag == &owner_tag),
        "the owner receives the account-health mention"
    );
    assert!(
        !tags.iter().any(|tag| tag == &plain_member_tag),
        "a plain member does not receive the account-health notification"
    );

    let first_resume = fx
        .command(
            &fx.owner,
            KIND_WHATSAPP_SETTINGS,
            json!({"v": 1, "resumeAndRetry": true}),
        )
        .await
        .expect("owner resumes the payment failures");
    assert!(
        first_resume
            .message
            .contains("1 failed message(s) requeued"),
        "{}",
        first_resume.message
    );
    let requeued = batch_rows(&fx, batch_id).await;
    assert_eq!(
        requeued
            .iter()
            .map(|row| row.state.as_str())
            .collect::<Vec<_>>(),
        vec!["ready", "failed", "failed", "ready"],
        "only the eligible payment failure returned to the queue"
    );
    assert_eq!(
        batch_row_idempotency_keys(&fx, batch_id).await,
        original_keys,
        "recovery updates the original rows and leaves every idempotency key intact"
    );

    let second_resume = fx
        .command(
            &fx.owner,
            KIND_WHATSAPP_SETTINGS,
            json!({"v": 1, "resumeAndRetry": true}),
        )
        .await
        .expect("repeated recovery is safe");
    assert!(
        second_resume
            .message
            .contains("nothing to retry: no eligible account-level failed messages"),
        "{}",
        second_resume.message
    );
    fx.run_sender(base() + Duration::minutes(10)).await;
    fx.run_sender(base() + Duration::minutes(10)).await;
    assert_eq!(
        fx.graph.send_count(),
        2,
        "the original payment-refused row is sent once after recovery, never twice"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn the_send_notice_names_the_stop_that_holds_the_queue_now() {
    // GUARD: `send_health_view` in `connect::status_view` shows a stored account refusal only
    // until the owner asks to resume, and names a RED quality stop as itself. The record of the
    // refusal clears only on an accepted send, and a RED stop lets no send through: without the
    // guard the owner keeps reading "account is locked" long after Meta restored the account.
    let fx = fixture().await;
    approved_batch(&fx, &["+27820001201", "+27820001202"]).await;
    fx.graph.script_sends(vec![Err(GraphError::Rejected {
        http_status: 400,
        code: Some(131_031),
        message: "Business Account locked".into(),
    })]);
    fx.run_sender(base()).await;
    let red = PhoneInfo {
        display_phone_number: Some("+27 82 000 0000".into()),
        verified_name: Some("Horizon Labs".into()),
        quality_rating: Some("RED".into()),
        status: Some("CONNECTED".into()),
    };
    connect::apply_phone_info(&fx.state, &fx.tenant, fx.connection_id().await, &red).await;

    let locked = connect::status_view(&fx.state, &fx.tenant)
        .await
        .expect("status while Meta refuses the account");
    assert_eq!(
        locked["sendHealth"]["code"],
        json!("131031"),
        "an account refusal the owner has not answered is the reason shown"
    );
    assert_eq!(locked["sendHealth"]["waitingCount"], json!(2));

    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SETTINGS,
        json!({"v": 1, "resumeAndRetry": true}),
    )
    .await
    .expect("the owner resumes after Meta restored the account");
    let held = connect::status_view(&fx.state, &fx.tenant)
        .await
        .expect("status while only the RED rating holds the queue");
    assert_eq!(held["sendingPaused"], json!(true));
    let notice = &held["sendHealth"];
    assert_eq!(
        notice["code"],
        json!("quality_red"),
        "the notice names the stop that holds the queue now: {notice}"
    );
    let banner = notice["banner"].as_str().expect("banner text");
    assert!(
        banner.contains("RED")
            && banner.contains("2 messages are waiting")
            && banner.contains("Sending starts again by itself"),
        "{banner}"
    );
    assert!(
        !notice.to_string().contains("locked") && !notice.to_string().contains("Resume and retry"),
        "the answered account refusal is no longer presented as the cause: {notice}"
    );
    assert_eq!(
        notice["waitingCount"],
        json!(0),
        "a stop that lifts by itself offers no resume action"
    );
    assert_eq!(
        fx.number().await.account_health_code.as_deref(),
        Some("131031"),
        "the refusal record itself still waits for an accepted send"
    );

    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SETTINGS,
        json!({"v": 1, "sendingPaused": true}),
    )
    .await
    .expect("the owner pauses as well");
    let both = connect::status_view(&fx.state, &fx.tenant)
        .await
        .expect("status with an owner pause on top of the RED rating");
    let banner = both["sendHealth"]["banner"].as_str().expect("banner text");
    assert!(
        banner.contains("you resume sending") && !banner.contains("by itself"),
        "an owner pause is never promised to lift by itself: {banner}"
    );
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SETTINGS,
        json!({"v": 1, "sendingPaused": false}),
    )
    .await
    .expect("the owner resumes");

    let green = PhoneInfo {
        quality_rating: Some("GREEN".into()),
        ..red
    };
    connect::apply_phone_info(&fx.state, &fx.tenant, fx.connection_id().await, &green).await;
    let recovered = connect::status_view(&fx.state, &fx.tenant)
        .await
        .expect("status after the rating recovered");
    assert_eq!(recovered["sendingPaused"], json!(false));
    assert!(
        recovered["sendHealth"].is_null(),
        "nothing holds the queue, so there is no notice: {}",
        recovered["sendHealth"]
    );

    fx.run_sender(base() + Duration::minutes(10)).await;
    assert!(
        fx.number().await.account_health_code.is_none(),
        "the refusal record still clears on the first accepted send"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn engagement_limit_is_contact_only_and_retries_after_the_selected_delay() {
    // GUARD: this uses the production Graph stub, failure classifier, sender loop and signed
    // retryLater command. If 131049 becomes an account failure, the second recipient cannot
    // send and the account-pause assertions below fail.
    let fx = fixture().await;
    let batch_id = approved_batch(&fx, &["+27820001101", "+27820001102"]).await;
    fx.graph.script_sends(vec![
        Err(GraphError::Rejected {
            http_status: 400,
            code: Some(131_049),
            message: "This message was not delivered to maintain healthy ecosystem engagement."
                .into(),
        }),
        Ok(()),
    ]);

    fx.run_sender(base()).await;
    assert_eq!(
        fx.graph.send_count(),
        1,
        "the first eligible row reaches the Graph stub and is refused only for its contact"
    );
    assert!(
        !fx.number().await.is_paused(),
        "131049 must never pause the account queue"
    );
    let rows = batch_rows(&fx, batch_id).await;
    assert_eq!(rows[0].state, "failed");
    assert_eq!(rows[0].error_code.as_deref(), Some("131049"));
    assert_eq!(rows[1].state, "ready");
    let paused = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), &rows[0].wa_id)
        .await
        .expect("limited contact")
        .expect("limited contact exists");
    assert_eq!(paused.pause_reason.as_deref(), Some("Meta error 131049"));
    assert!(paused.retry_after.is_none());
    assert_eq!(
        fx.state
            .db
            .whatsapp_count_failed_messages_by_code(fx.community(), "131049")
            .await
            .expect("engagement summary"),
        1
    );

    // The normal new-chat pacing interval still applies after a refused attempt. On the next
    // eligible pass the second recipient reaches Graph, proving the 131049 contact pause did
    // not become a connection-wide pause.
    fx.run_sender(base() + Duration::minutes(10)).await;
    assert_eq!(
        fx.graph.send_count(),
        2,
        "a 131049 refusal does not stop another contact after normal pacing"
    );
    assert_eq!(batch_rows(&fx, batch_id).await[1].state, "sent");

    // A contact can have more than one historical engagement-limit refusal. The owner selected
    // one message in the thread, so only that exact row may become eligible at the deadline.
    let other_failure_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO whatsapp_messages \
         (community_id, id, wa_id, direction, kind, body, state, error_code, error_text, \
          idempotency_key, new_chat) \
         VALUES ($1, $2, $3, 'out', 'template', 'A later template', 'failed', '131049', \
                 'This message was not delivered to maintain healthy ecosystem engagement.', \
                 $4, TRUE)",
    )
    .bind(fx.community().as_uuid())
    .bind(other_failure_id)
    .bind(&rows[0].wa_id)
    .bind(format!("engagement-limit-{other_failure_id}"))
    .execute(&fx.pool)
    .await
    .expect("second historical engagement failure");

    let scheduled = fx
        .command(
            &fx.owner,
            KIND_WHATSAPP_CONTACT_UPDATE,
            json!({
                "v": 1,
                "waId": rows[0].wa_id,
                "retryLater": {"messageId": rows[0].id.to_string(), "days": 7},
            }),
        )
        .await
        .expect("owner schedules a seven-day retry");
    assert!(
        scheduled.message.contains("7 days"),
        "{}",
        scheduled.message
    );
    let scheduled_contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), &rows[0].wa_id)
        .await
        .expect("scheduled contact")
        .expect("scheduled contact exists");
    let retry_after = scheduled_contact
        .retry_after
        .expect("seven-day retry deadline");
    fx.run_sender(retry_after - Duration::seconds(1)).await;
    assert_eq!(
        fx.graph.send_count(),
        2,
        "the delayed retry cannot re-enter the same day's sender pass"
    );

    let retry_due = retry_after + Duration::seconds(1);
    fx.run_sender(retry_due).await;
    let released = fx
        .state
        .db
        .whatsapp_get_message(fx.community(), rows[0].id)
        .await
        .expect("released retry")
        .expect("released retry exists");
    assert!(
        matches!(released.state.as_str(), "ready" | "sent"),
        "the selected retry is released only after its deadline"
    );

    // A delayed engagement retry returns to the normal queue. It is not Send now, so the
    // first permitted sender window still decides when Graph receives it.
    if released.state != "sent" {
        fx.run_sender(super::policy::next_window_start(retry_due))
            .await;
    }
    assert_eq!(
        fx.graph.send_count(),
        3,
        "the existing row is retried once only after the selected delay and normal send window"
    );
    let retried = fx
        .state
        .db
        .whatsapp_get_message(fx.community(), rows[0].id)
        .await
        .expect("retried message")
        .expect("retried message exists");
    assert_eq!(retried.state, "sent");
    let untouched_failure = fx
        .state
        .db
        .whatsapp_get_message(fx.community(), other_failure_id)
        .await
        .expect("other engagement failure")
        .expect("other engagement failure exists");
    assert_eq!(
        untouched_failure.state, "failed",
        "a per-contact retry only requeues the exact message the owner selected"
    );
    assert!(untouched_failure.send_after.is_none());
    let released_contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), &rows[0].wa_id)
        .await
        .expect("released contact")
        .expect("released contact exists");
    assert!(released_contact.paused_at.is_none());
    assert!(released_contact.retry_after.is_none());
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_crash_between_the_graph_call_and_the_record_never_sends_twice() {
    let fx = fixture().await;
    let batch_id = Uuid::new_v4();
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH,
        batch(batch_id, &["+27820000009"]),
    )
    .await
    .expect("owner prepares a batch");
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH_DECISION,
        json!({"v": 1, "batchId": batch_id.to_string(), "decision": "approve"}),
    )
    .await
    .expect("owner approves");

    fx.graph.sabotage_after_send.store(true, Ordering::SeqCst);
    fx.run_sender(base()).await;
    assert_eq!(fx.graph.send_count(), 1);

    // GUARD: the row is leased ('sending') BEFORE Graph is called and `list_sendable` only
    // returns 'queued' and 'ready'. If the worker re-read the row as sendable this would
    // call Graph a second time.
    fx.run_sender(base() + Duration::minutes(10)).await;
    assert_eq!(
        fx.graph.send_count(),
        1,
        "a row with an unrecorded answer is not sent again"
    );

    let expired = fx
        .state
        .db
        .whatsapp_expire_leases(base() + Duration::minutes(10))
        .await
        .expect("expire leases");
    let mine: Vec<_> = expired
        .iter()
        .filter(|(community, _)| *community == fx.community())
        .collect();
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].1.state, "unconfirmed");
    let unknown_id = mine[0].1.id;
    fx.run_sender(base() + Duration::hours(24)).await;
    assert_eq!(
        fx.graph.send_count(),
        1,
        "an unconfirmed row is never resent"
    );

    // GUARD: recovery stays owner-controlled. Checking leaves the original unconfirmed and
    // does not reach Graph; only an explicit, confirmed resend creates one new row.
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY,
        json!({
            "v": 1,
            "action": "check_status",
            "messageId": unknown_id.to_string(),
            "confirm": false,
        }),
    )
    .await
    .expect("owner checks the unknown outcome");
    assert_eq!(fx.graph.send_count(), 1, "checking does not send");
    let listed = fx
        .state
        .db
        .whatsapp_list_unknown_sends(fx.community(), 10)
        .await
        .expect("list unknown sends");
    assert_eq!(
        listed.iter().map(|message| message.id).collect::<Vec<_>>(),
        vec![unknown_id]
    );

    fx.command(
        &fx.owner,
        KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY,
        json!({
            "v": 1,
            "action": "resend",
            "messageId": unknown_id.to_string(),
            "confirm": true,
        }),
    )
    .await
    .expect("owner confirms one replacement");
    let original = fx
        .state
        .db
        .whatsapp_get_message(fx.community(), unknown_id)
        .await
        .expect("original lookup")
        .expect("original row");
    assert_eq!(
        original.state, "unconfirmed",
        "the original evidence stays intact"
    );
    let thread = fx.thread("27820000009").await;
    assert_eq!(
        thread
            .iter()
            .filter(|message| message.state == "queued")
            .count(),
        1,
        "one explicit replacement is queued"
    );
    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY,
            json!({
                "v": 1,
                "action": "resend",
                "messageId": unknown_id.to_string(),
                "confirm": true,
            }),
        )
        .await,
    );
    assert!(refusal.contains("already has a replacement"), "{refusal}");

    fx.graph.sabotage_after_send.store(false, Ordering::SeqCst);
    fx.run_sender(base() + Duration::hours(24)).await;
    assert_eq!(
        fx.graph.send_count(),
        2,
        "one owner-confirmed replacement, and no automatic resend, reaches Graph"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn an_owner_can_mark_an_unknown_send_delivered_only_with_confirmation() {
    let fx = fixture().await;
    let wa_id = "27820000010";
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), wa_id, Some("Thabo"))
        .await
        .expect("contact");
    let message_id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO whatsapp_messages \
         (community_id, id, wa_id, direction, kind, body, state, idempotency_key, \
          lease_token, lease_until) \
         VALUES ($1, $2, $3, 'out', 'template', 'Hi Thabo', 'sending', $4, $5, $6)",
    )
    .bind(fx.community().as_uuid())
    .bind(message_id)
    .bind(wa_id)
    .bind(format!("mark-delivered:{message_id}"))
    .bind(Uuid::new_v4())
    .bind(base() - Duration::minutes(1))
    .execute(&fx.pool)
    .await
    .expect("simulate expired in-flight send");
    fx.state
        .db
        .whatsapp_expire_leases(base())
        .await
        .expect("turn expired lease into unknown outcome");

    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY,
            json!({
                "v": 1,
                "action": "mark_delivered",
                "messageId": message_id.to_string(),
                "confirm": false,
            }),
        )
        .await,
    );
    assert!(refusal.contains("requires confirm"), "{refusal}");
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY,
        json!({
            "v": 1,
            "action": "mark_delivered",
            "messageId": message_id.to_string(),
            "confirm": true,
        }),
    )
    .await
    .expect("owner marks delivery after confirmation");
    let message = fx
        .state
        .db
        .whatsapp_get_message(fx.community(), message_id)
        .await
        .expect("message lookup")
        .expect("message exists");
    assert_eq!(message.state, "delivered");
    assert_eq!(fx.graph.send_count(), 0, "marking delivery does not send");
    let (action, detail): (String, Value) = sqlx::query_as(
        "SELECT action, detail FROM audit_log WHERE community_id = $1 AND object_id = $2 \
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(fx.community().as_uuid())
    .bind(message_id.to_string())
    .fetch_one(&fx.pool)
    .await
    .expect("unknown-send audit entry");
    assert_eq!(action, "whatsapp_unknown_send_recovery");
    assert_eq!(detail["action"], "mark_delivered");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn secrets_stay_sealed_and_out_of_every_response() {
    let fx = fixture().await;

    let status = connect::status_view(&fx.state, &fx.tenant)
        .await
        .expect("status")
        .to_string();
    assert!(!status.contains(TOKEN) && !status.contains(APP_SECRET));
    assert!(status.contains("\"connected\":true"));

    let sealed: Vec<u8> =
        sqlx::query_scalar("SELECT sealed_token FROM whatsapp_connections WHERE community_id = $1")
            .bind(fx.community().as_uuid())
            .fetch_one(&fx.pool)
            .await
            .expect("sealed token");
    assert!(!sealed.windows(TOKEN.len()).any(|w| w == TOKEN.as_bytes()));

    let connection = fx
        .state
        .db
        .whatsapp_get_connection(fx.community())
        .await
        .expect("connection")
        .expect("connected");
    let shown = format!("{connection:?}");
    assert!(!shown.contains(TOKEN) && !shown.contains(APP_SECRET));

    // The fake saw the real token (it flowed to Graph) but nothing else did.
    assert!(fx
        .graph
        .tokens_seen
        .lock()
        .expect("tokens")
        .iter()
        .all(|t| t == TOKEN));

    // Disconnect removes the override and deletes the sealed secrets.
    connect::disconnect(&fx.state, &fx.tenant)
        .await
        .expect("disconnect");
    assert!(fx.graph.cleared.load(Ordering::SeqCst));
    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM whatsapp_connections WHERE community_id = $1")
            .bind(fx.community().as_uuid())
            .fetch_one(&fx.pool)
            .await
            .expect("count");
    assert_eq!(remaining, 0, "the secrets are deleted on disconnect");

    // A refused token never shows up in the error.
    fx.graph.reject_token.store(true, Ordering::SeqCst);
    let input = connect::validate_input(TOKEN, PHONE_ID, WABA_ID, APP_SECRET).expect("input");
    let error = connect::connect(&fx.state, &fx.tenant, &fx.owner.public_key(), input)
        .await
        .expect_err("rejected token");
    assert_eq!(error.code(), "whatsapp_token_rejected");
    assert!(!error.message().contains(TOKEN));
}

/// Record `agent` as owned by `owner` through the production NIP-OA backfill, exactly as the
/// WebSocket and HTTP auth paths do after verifying the auth tag.
async fn own_agent(fx: &Fixture, agent: &Keys, owner: &Keys) {
    assert!(
        crate::api::relay_members::materialize_nip_oa_owner(
            &fx.state,
            &fx.tenant,
            &agent.public_key(),
            &owner.public_key(),
        )
        .await,
        "the agent owner is recorded"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn agents_owned_by_the_owner_or_an_admin_prepare_without_channel_membership() {
    // GUARD: `access_for` calls `whatsapp_agent_is_owned_by_admin` before the Outreach
    // membership check. Without it the owned agent below is refused like any outsider.
    let fx = fixture().await;
    let scout = Keys::generate();
    own_agent(&fx, &scout, &fx.owner).await;
    let channel = fx.outreach_channel().await;
    assert!(
        !fx.state
            .db
            .is_member(fx.community(), channel, &scout.public_key().to_bytes())
            .await
            .expect("membership"),
        "the agent is NOT in the Outreach channel"
    );
    assert_eq!(
        super::access_for(&fx.state, &fx.tenant, &scout.public_key())
            .await
            .expect("access"),
        super::Access::Outreach
    );

    // It prepares a batch from a DM without being in the channel.
    let batch_id = Uuid::new_v4();
    let created = fx
        .command(
            &scout,
            KIND_WHATSAPP_BATCH,
            batch(batch_id, &["+27820000011"]),
        )
        .await
        .expect("an owned agent prepares a batch");
    assert!(
        created.message.starts_with("pending approval"),
        "{}",
        created.message
    );

    // It never approves, and nothing sends until the owner does.
    let decision = json!({"v": 1, "batchId": batch_id.to_string(), "decision": "approve"});
    let refusal = rejection(
        fx.command(&scout, KIND_WHATSAPP_BATCH_DECISION, decision.clone())
            .await,
    );
    assert!(refusal.contains("only the owner or an admin"), "{refusal}");
    fx.run_sender(base()).await;
    assert_eq!(fx.graph.send_count(), 0, "a pending batch never sends");

    // It may not change settings either.
    let refusal = rejection(
        fx.command(
            &scout,
            KIND_WHATSAPP_SETTINGS,
            json!({"v": 1, "dailyNewChatCap": 45}),
        )
        .await,
    );
    assert!(
        refusal.contains("only the owner or an admin can change WhatsApp settings"),
        "{refusal}"
    );

    // An agent owned by an admin counts too.
    let admin = Keys::generate();
    fx.state
        .db
        .add_relay_member(
            fx.community(),
            &admin.public_key().to_hex(),
            "admin",
            Some(&fx.owner.public_key().to_hex()),
        )
        .await
        .expect("admin");
    let admin_agent = Keys::generate();
    own_agent(&fx, &admin_agent, &admin).await;
    assert_eq!(
        super::access_for(&fx.state, &fx.tenant, &admin_agent.public_key())
            .await
            .expect("access"),
        super::Access::Outreach
    );

    fx.command(&fx.owner, KIND_WHATSAPP_BATCH_DECISION, decision)
        .await
        .expect("owner approves");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn agents_not_owned_by_an_owner_or_admin_stay_refused_whatever_they_are_called() {
    // GUARD: the ownership join in `whatsapp_agent_is_owned_by_admin` requires the recorded
    // owner to be a current owner or admin and ignores display names.
    let fx = fixture().await;
    let refused = |who: &'static str, keys: Keys| {
        let fx = &fx;
        async move {
            let access = super::access_for(&fx.state, &fx.tenant, &keys.public_key())
                .await
                .expect("access");
            assert_eq!(
                access,
                super::Access::Member,
                "{who} must stay a plain member"
            );
            let reason = rejection(
                fx.command(
                    &keys,
                    KIND_WHATSAPP_BATCH,
                    batch(Uuid::new_v4(), &["+27820000012"]),
                )
                .await,
            );
            assert!(
                reason.contains("only the owner, admins, their agents and Outreach members"),
                "{who}: {reason}"
            );
        }
    };

    // An agent with no recorded owner, even when it calls itself Scout.
    let named_scout = Keys::generate();
    fx.state
        .db
        .ensure_user_for_authorization(fx.community(), &named_scout.public_key().to_bytes())
        .await
        .expect("user row");
    sqlx::query("UPDATE users SET display_name = 'Scout' WHERE community_id = $1 AND pubkey = $2")
        .bind(fx.community().as_uuid())
        .bind(&named_scout.public_key().to_bytes()[..])
        .execute(&fx.pool)
        .await
        .expect("name it Scout");
    refused("an unowned agent named Scout", named_scout).await;

    // A foreign agent owned by a plain member.
    let member = Keys::generate();
    fx.state
        .db
        .add_relay_member(
            fx.community(),
            &member.public_key().to_hex(),
            "member",
            Some(&fx.owner.public_key().to_hex()),
        )
        .await
        .expect("member");
    let members_agent = Keys::generate();
    own_agent(&fx, &members_agent, &member).await;
    refused("an agent owned by a plain member", members_agent).await;

    // An agent owned by someone who is not in the company at all.
    let stranger = Keys::generate();
    let strangers_agent = Keys::generate();
    own_agent(&fx, &strangers_agent, &stranger).await;
    refused("an agent owned by a stranger", strangers_agent).await;

    // An agent loses access when its owner is demoted.
    let admin = Keys::generate();
    fx.state
        .db
        .add_relay_member(
            fx.community(),
            &admin.public_key().to_hex(),
            "admin",
            Some(&fx.owner.public_key().to_hex()),
        )
        .await
        .expect("admin");
    let admins_agent = Keys::generate();
    own_agent(&fx, &admins_agent, &admin).await;
    assert_eq!(
        super::access_for(&fx.state, &fx.tenant, &admins_agent.public_key())
            .await
            .expect("access"),
        super::Access::Outreach
    );
    sqlx::query("UPDATE relay_members SET role = 'member' WHERE community_id = $1 AND pubkey = $2")
        .bind(fx.community().as_uuid())
        .bind(admin.public_key().to_hex())
        .execute(&fx.pool)
        .await
        .expect("demote");
    refused("an agent whose owner was demoted", admins_agent).await;
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_batch_row_shows_in_the_thread_from_creation_through_the_send_and_the_contact_has_a_name()
{
    // GUARD: `whatsapp_list_thread` hides only 'dropped' rows. It used to hide 'held' too, so a
    // contact created by a batch showed "No messages yet" until the owner approved the batch.
    // GUARD: `client_state` maps held/ready/skipped to states the app can parse.
    // GUARD: `contact_view` falls back to the number, and a row `name` seeds a blank name.
    let fx = fixture().await;
    let agent = Keys::generate();
    own_agent(&fx, &agent, &fx.owner).await;
    let thread = |wa: &'static str| {
        let fx = &fx;
        async move {
            crate::api::whatsapp::thread_view(&fx.state, fx.community(), wa, 50, true, Utc::now())
                .await
                .expect("thread answer")
        }
    };

    // A bare number with no lead and no name, and a second row that carries a name.
    let batch_id = Uuid::new_v4();
    let content = json!({
        "v": 1,
        "batchId": batch_id.to_string(),
        "template": "intro",
        "language": "en",
        "rows": [
            {"to": "+27683735905", "params": ["Thabo"]},
            {"to": "+27683735906", "name": "Lerato Dlamini", "params": ["Lerato"]},
        ],
    });
    fx.command(&agent, KIND_WHATSAPP_BATCH, content)
        .await
        .expect("agent prepares the batch");

    // Batch just created, nothing approved: the conversation already holds the message.
    let view = thread("27683735905").await;
    let messages = view["messages"].as_array().expect("messages");
    assert_eq!(
        messages.len(),
        1,
        "the pending row is in the thread: {view}"
    );
    assert_eq!(messages[0]["direction"], "out");
    assert_eq!(messages[0]["state"], "queued");
    assert_eq!(messages[0]["awaitingApproval"], true);
    assert!(messages[0]["text"]
        .as_str()
        .expect("text")
        .contains("Thabo"));
    // GUARD: an app that does not opt in never sees the held row, so an older app cannot
    // label a message that still waits for approval as approved.
    let hidden = crate::api::whatsapp::thread_view(
        &fx.state,
        fx.community(),
        "27683735905",
        50,
        false,
        Utc::now(),
    )
    .await
    .expect("thread answer");
    assert_eq!(
        hidden["messages"].as_array().expect("messages").len(),
        0,
        "held rows stay hidden without includeHeld: {hidden}"
    );
    // No name anywhere: the contact shows its number, never an empty string.
    assert_eq!(view["contact"]["displayName"], "+27683735905");
    // A row name seeds the blank name.
    let named = thread("27683735906").await;
    assert_eq!(named["contact"]["displayName"], "Lerato Dlamini");

    // A WhatsApp profile name is never overwritten by a later row name.
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), "27683735906", Some("Lerato D"))
        .await
        .expect("profile name");
    fx.state
        .db
        .whatsapp_set_name_if_blank(fx.community(), "27683735906", "Someone Else")
        .await
        .expect("set if blank");
    assert_eq!(
        thread("27683735906").await["contact"]["displayName"],
        "Lerato D"
    );

    // Approved, outside the window (05:00 in Johannesburg): the row is ready, shown as queued.
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH_DECISION,
        json!({"v": 1, "batchId": batch_id.to_string(), "decision": "approve"}),
    )
    .await
    .expect("owner approves");
    fx.run_sender(base() - Duration::hours(7)).await;
    let view = thread("27683735905").await;
    assert_eq!(view["messages"][0]["state"], "queued");
    assert_eq!(view["messages"][0]["awaitingApproval"], false);

    // Sent: the same row now reads sent.
    fx.run_sender(base()).await;
    assert!(fx.graph.send_count() >= 1, "the fake Graph took the sends");
    let view = thread("27683735905").await;
    assert_eq!(view["messages"].as_array().expect("messages").len(), 1);
    assert_eq!(view["messages"][0]["state"], "sent");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn approved_unsent_batch_contact_is_queued_then_contacted_after_the_send() {
    // GUARD: the production desk read model derives `queued` from ready work, then lets the
    // first persisted send take precedence. The current desktop explicitly advertises the
    // queued-stage capability, so this exercises the same thread contact view that it reads.
    let fx = fixture().await;
    let agent = Keys::generate();
    own_agent(&fx, &agent, &fx.owner).await;
    let wa = "27821230151";
    let batch_id = Uuid::new_v4();
    fx.command(
        &agent,
        KIND_WHATSAPP_BATCH,
        json!({
            "v": 1,
            "batchId": batch_id.to_string(),
            "template": "intro",
            "language": "en",
            "note": "Melville guesthouses",
            "rows": [{"to": format!("+{wa}"), "params": ["Thabo"]}],
        }),
    )
    .await
    .expect("agent prepares batch");
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH_DECISION,
        json!({"v": 1, "batchId": batch_id.to_string(), "decision": "approve"}),
    )
    .await
    .expect("owner approves batch");

    // 05:00 Johannesburg is outside the sender window, so the approved row remains unsent.
    fx.run_sender(base() - Duration::hours(7)).await;
    let queued = contact_json_current_desktop(&fx, wa).await;
    assert_eq!(queued["stage"], WhatsappStage::Queued.as_str());
    assert_eq!(queued["stageSetBy"], "auto");
    assert_eq!(queued["queuedFrom"], "Batch: Melville guesthouses");
    assert_eq!(queued["lastContactedAt"], Value::Null);

    fx.run_sender(base()).await;
    let contacted = contact_json_current_desktop(&fx, wa).await;
    assert_eq!(contacted["stage"], "contacted");
    assert_eq!(contacted["queuedFrom"], Value::Null);
    assert!(contacted["lastContactedAt"].is_string());
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_contact_whose_only_row_waits_for_approval_is_never_reported_as_sent() {
    // GUARD: `outreach_status` ranks `sent` above `waiting_for_approval`, and the flags come
    // from `whatsapp_outreach_flags` over the real rows. The app used to call every contact
    // without an inbound message "Sent", including one whose only row was still `held`.
    let fx = fixture().await;
    let agent = Keys::generate();
    own_agent(&fx, &agent, &fx.owner).await;
    let status_of = |wa: &'static str| {
        let fx = &fx;
        async move {
            let view = crate::api::whatsapp::thread_view(
                &fx.state,
                fx.community(),
                wa,
                50,
                true,
                Utc::now(),
            )
            .await
            .expect("thread answer");
            let listed = fx
                .state
                .db
                .whatsapp_list_contacts(fx.community(), 50)
                .await
                .expect("contacts");
            let listed =
                crate::api::whatsapp::contacts_view(&fx.state, fx.community(), &listed, Utc::now())
                    .await
                    .expect("contacts answer");
            let in_list = listed["contacts"]
                .as_array()
                .expect("contacts")
                .iter()
                .find(|c| c["waId"] == wa)
                .cloned()
                .expect("listed");
            // The thread and the list agree.
            assert_eq!(view["contact"]["outreachStatus"], in_list["outreachStatus"]);
            assert_eq!(
                view["contact"]["hasSentOutbound"],
                in_list["hasSentOutbound"]
            );
            (
                view["contact"]["outreachStatus"]
                    .as_str()
                    .expect("status")
                    .to_owned(),
                view["contact"]["awaitingApproval"] == true,
                view["contact"]["hasSentOutbound"] == true,
            )
        }
    };

    let batch_id = Uuid::new_v4();
    fx.command(
        &agent,
        KIND_WHATSAPP_BATCH,
        batch(batch_id, &["+27683735905"]),
    )
    .await
    .expect("agent prepares the batch");
    assert_eq!(
        status_of("27683735905").await,
        ("waiting_for_approval".to_owned(), true, false),
        "a held-only contact is waiting for approval, not sent"
    );

    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH_DECISION,
        json!({"v": 1, "batchId": batch_id.to_string(), "decision": "approve"}),
    )
    .await
    .expect("owner approves");
    fx.run_sender(base() - Duration::hours(7)).await;
    assert_eq!(
        status_of("27683735905").await,
        ("queued".to_owned(), false, false),
        "approved but outside the window: queued, still not sent"
    );

    fx.run_sender(base()).await;
    assert_eq!(
        status_of("27683735905").await,
        ("sent".to_owned(), false, true)
    );

    // A reply wins over everything.
    assert_eq!(
        fx.deliver(APP_SECRET, &inbound("27683735905", "wamid.IN-S", "Hello"))
            .await,
        StatusCode::OK
    );
    assert_eq!(status_of("27683735905").await.0, "replied");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn approving_a_batch_whose_template_is_gone_from_meta_fails_with_template_missing() {
    // GUARD: `ensure_batch_template` in `handle_decision`. Without it the approval flips the
    // rows to ready and the worker sends a template Meta no longer has.
    let fx = fixture().await;
    let agent = Keys::generate();
    own_agent(&fx, &agent, &fx.owner).await;
    let batch_id = Uuid::new_v4();
    fx.command(
        &agent,
        KIND_WHATSAPP_BATCH,
        batch(batch_id, &["+27683735905"]),
    )
    .await
    .expect("agent prepares the batch");

    // Meta drops the template after the batch was prepared.
    fx.graph.hide_templates.store(true, Ordering::SeqCst);
    let decision = json!({"v": 1, "batchId": batch_id.to_string(), "decision": "approve"});
    let refusal = rejection(
        fx.command(&fx.owner, KIND_WHATSAPP_BATCH_DECISION, decision.clone())
            .await,
    );
    assert!(refusal.contains("template_missing"), "{refusal}");

    // The batch is still pending, its row still held, and nothing goes out.
    let batch_row = fx
        .state
        .db
        .whatsapp_get_batch(fx.community(), batch_id)
        .await
        .expect("batch")
        .expect("exists");
    assert_eq!(batch_row.status, "pending");
    fx.run_sender(base()).await;
    assert_eq!(fx.graph.send_count(), 0, "nothing is sent blind");
    let rows = fx
        .state
        .db
        .whatsapp_list_batch_rows(fx.community(), batch_id)
        .await
        .expect("batch rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].state, "held");

    // The template comes back (or a resync finds it): the same approval now works.
    fx.graph.hide_templates.store(false, Ordering::SeqCst);
    fx.command(&fx.owner, KIND_WHATSAPP_BATCH_DECISION, decision)
        .await
        .expect("owner approves once the template is back");
    fx.run_sender(base()).await;
    assert_eq!(fx.graph.send_count(), 1);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn unsent_template_messages_follow_the_wording_meta_has_now() {
    let fx = fixture().await;
    let stored = |number: &'static str| {
        let pool = fx.pool.clone();
        let community = *fx.community().as_uuid();
        async move {
            sqlx::query_as::<_, (String, String)>(
                "SELECT body, state FROM whatsapp_messages \
                 WHERE community_id = $1 AND wa_id = $2 AND direction = 'out'",
            )
            .bind(community)
            .bind(number)
            .fetch_one(&pool)
            .await
            .expect("the outbound message")
        }
    };
    let prepare = |number: &'static str, approve: bool| {
        let fx = &fx;
        async move {
            let batch_id = Uuid::new_v4();
            fx.command(&fx.owner, KIND_WHATSAPP_BATCH, batch(batch_id, &[number]))
                .await
                .expect("a batch");
            if approve {
                fx.command(
                    &fx.owner,
                    KIND_WHATSAPP_BATCH_DECISION,
                    json!({"v": 1, "batchId": batch_id.to_string(), "decision": "approve"}),
                )
                .await
                .expect("owner approves");
            }
        }
    };

    // One message already sent, one approved and waiting, one still held for approval.
    prepare("+27820000021", true).await;
    fx.run_sender(base()).await;
    assert_eq!(fx.graph.send_count(), 1);
    prepare("+27820000022", true).await;
    prepare("+27820000023", false).await;
    let old = "Hi Thabo, it is Sam from Horizon Labs.";
    assert_eq!(
        stored("27820000022").await,
        (old.to_owned(), "ready".to_owned())
    );
    assert_eq!(
        stored("27820000023").await,
        (old.to_owned(), "held".to_owned())
    );

    // The owner edits the template at Meta. While Meta reviews it, it is not listed.
    fx.graph.hide_templates.store(true, Ordering::SeqCst);
    connect::sync_templates(&fx.state, &fx.tenant)
        .await
        .expect("sync during the review");
    assert_eq!(stored("27820000022").await.0, old);

    // Meta approves the new wording. It is what Meta fills in for every message from now on.
    *fx.graph.intro_body.lock().expect("intro body lock") =
        "Hi {{1}}, it is Zaina from Signal Story.".into();
    fx.graph.hide_templates.store(false, Ordering::SeqCst);
    connect::sync_templates(&fx.state, &fx.tenant)
        .await
        .expect("sync after the approval");

    // GUARD: `refresh_unsent_template_text` in `sync_templates`.
    let new = "Hi Thabo, it is Zaina from Signal Story.";
    assert_eq!(
        stored("27820000022").await,
        (new.to_owned(), "ready".to_owned()),
        "a waiting message shows the words Meta will send"
    );
    assert_eq!(
        stored("27820000023").await,
        (new.to_owned(), "held".to_owned()),
        "a message waiting for approval shows the words Meta will send"
    );
    assert_eq!(
        stored("27820000021").await.0,
        old,
        "a message that was sent keeps the words the person received"
    );
}

// ── send_now: the owner's test release of a small approved batch ──────────────

/// 05:00 in Johannesburg, outside the 08:00 to 18:00 send window.
fn night() -> DateTime<Utc> {
    base() - Duration::hours(7)
}

fn send_now(batch_id: Uuid) -> Value {
    json!({"v": 1, "batchId": batch_id.to_string(), "decision": "send_now"})
}

/// The owner prepares a batch and approves it; its rows are `ready`.
async fn approved_batch(fx: &Fixture, numbers: &[&str]) -> Uuid {
    let batch_id = Uuid::new_v4();
    fx.command(&fx.owner, KIND_WHATSAPP_BATCH, batch(batch_id, numbers))
        .await
        .expect("owner prepares a batch");
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH_DECISION,
        json!({"v": 1, "batchId": batch_id.to_string(), "decision": "approve"}),
    )
    .await
    .expect("owner approves the batch");
    batch_id
}

async fn batch_rows(fx: &Fixture, batch_id: Uuid) -> Vec<buzz_db::whatsapp::WhatsappMessage> {
    fx.state
        .db
        .whatsapp_list_batch_rows(fx.community(), batch_id)
        .await
        .expect("batch rows")
}

/// The read model intentionally does not expose idempotency keys, so this test checks the
/// durable production rows directly while still exercising the signed command and sender seams.
async fn batch_row_idempotency_keys(fx: &Fixture, batch_id: Uuid) -> Vec<(Uuid, String)> {
    sqlx::query(
        "SELECT id, idempotency_key FROM whatsapp_messages \
         WHERE community_id = $1 AND batch_id = $2 ORDER BY batch_idx",
    )
    .bind(fx.community().as_uuid())
    .bind(batch_id)
    .fetch_all(&fx.pool)
    .await
    .expect("batch idempotency rows")
    .iter()
    .map(|row| {
        (
            row.try_get("id").expect("message id"),
            row.try_get("idempotency_key").expect("idempotency key"),
        )
    })
    .collect()
}

/// `sendsAt` of the first message in a contact's thread view.
async fn sends_at_in_thread(fx: &Fixture, wa_id: &str, now: DateTime<Utc>) -> Option<String> {
    let view = crate::api::whatsapp::thread_view(&fx.state, fx.community(), wa_id, 50, true, now)
        .await
        .expect("thread answer");
    view["messages"][0]["sendsAt"].as_str().map(str::to_owned)
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn send_now_sends_a_small_approved_batch_outside_the_window_and_without_the_gap() {
    // GUARD: `released` in `sender::process_community`. Without it the three rows wait for
    // 08:00 and then for the gap between two new chats, so nothing is sent at 05:00.
    // GUARD: `sends_at` in the thread view: a queued row says when it goes out.
    let fx = fixture().await;
    // Exactly `SEND_NOW_MAX_ROWS` rows is still a test.
    let numbers = ["+27820000011", "+27820000012", "+27820000013"];
    let batch_id = approved_batch(&fx, &numbers).await;

    fx.run_sender(night()).await;
    assert_eq!(fx.graph.send_count(), 0, "outside the window nothing goes");
    assert_eq!(
        sends_at_in_thread(&fx, "27820000011", night())
            .await
            .as_deref(),
        Some("2026-10-29T06:00:00+00:00"),
        "a queued row names the start of the next window"
    );

    let released = fx
        .command(&fx.owner, KIND_WHATSAPP_BATCH_DECISION, send_now(batch_id))
        .await
        .expect("owner releases the test batch");
    assert!(
        released.message.starts_with("send_now: 3"),
        "{}",
        released.message
    );
    let sends_at = sends_at_in_thread(&fx, "27820000011", night())
        .await
        .expect("a released row says when it goes out");
    let at = DateTime::parse_from_rfc3339(&sends_at)
        .expect("sendsAt is an ISO time")
        .with_timezone(&Utc);
    assert!(
        (Utc::now() - at).num_seconds().abs() < 120,
        "a released row goes out now, not at 06:00: {sends_at}"
    );

    fx.run_sender(night()).await;
    assert_eq!(
        fx.graph.send_count(),
        3,
        "all three go in one pass, no gap between them"
    );
    for row in batch_rows(&fx, batch_id).await {
        assert!(
            matches!(row.state.as_str(), "sent" | "delivered" | "read"),
            "{}",
            row.state
        );
    }

    // At most once: a second release finds nothing waiting and a second pass sends nothing.
    let refusal = rejection(
        fx.command(&fx.owner, KIND_WHATSAPP_BATCH_DECISION, send_now(batch_id))
            .await,
    );
    assert!(refusal.contains("waiting to send"), "{refusal}");
    fx.run_sender(night()).await;
    assert_eq!(fx.graph.send_count(), 3);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn send_now_rows_still_count_to_the_daily_cap() {
    // GUARD: `decide_owner_send_now` keeps the cap check. A release that ignored the cap
    // would send both rows although the owner allows one new chat a day.
    let fx = fixture().await;
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SETTINGS,
        json!({"v": 1, "dailyNewChatCap": 1}),
    )
    .await
    .expect("owner sets the cap");
    let batch_id = approved_batch(&fx, &["+27820000021", "+27820000022"]).await;
    fx.command(&fx.owner, KIND_WHATSAPP_BATCH_DECISION, send_now(batch_id))
        .await
        .expect("owner releases the test batch");

    fx.run_sender(night()).await;
    assert_eq!(fx.graph.send_count(), 1, "the cap of 1 holds");
    fx.run_sender(night()).await;
    assert_eq!(
        fx.graph.send_count(),
        1,
        "the cap still holds on the next pass"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn only_the_owner_or_an_admin_can_send_now_never_an_agent() {
    // GUARD: the `is_owner_admin` check at the top of `handle_decision`, which also covers
    // `send_now`. An agent that could release a batch would defeat the owner's approval.
    let fx = fixture().await;
    let batch_id = approved_batch(&fx, &["+27820000031"]).await;

    let owned = Keys::generate();
    own_agent(&fx, &owned, &fx.owner).await;
    let member = Keys::generate();
    fx.state
        .db
        .add_member(
            fx.community(),
            fx.outreach_channel().await,
            &member.public_key().to_bytes(),
            MemberRole::Member,
            Some(&fx.owner.public_key().to_bytes()),
        )
        .await
        .expect("owner adds the agent to Outreach");
    for agent in [&owned, &member] {
        let refusal = rejection(
            fx.command(agent, KIND_WHATSAPP_BATCH_DECISION, send_now(batch_id))
                .await,
        );
        assert!(refusal.contains("only the owner or an admin"), "{refusal}");
    }

    assert!(
        batch_rows(&fx, batch_id)
            .await
            .iter()
            .all(|row| row.send_after.is_none()),
        "a refused release flags nothing"
    );
    fx.run_sender(night()).await;
    assert_eq!(fx.graph.send_count(), 0, "still waiting for 08:00");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn send_now_is_refused_for_a_batch_of_more_than_three_rows() {
    // GUARD: the `total > max_rows` check in `whatsapp_send_now_batch`. send_now is a test
    // release, not a way around the send window for a blast.
    let fx = fixture().await;
    let numbers = [
        "+27820000051",
        "+27820000052",
        "+27820000053",
        "+27820000054",
    ];
    let batch_id = approved_batch(&fx, &numbers).await;

    let refusal = rejection(
        fx.command(&fx.owner, KIND_WHATSAPP_BATCH_DECISION, send_now(batch_id))
            .await,
    );
    assert!(refusal.contains("at most 3 rows"), "{refusal}");
    assert!(
        batch_rows(&fx, batch_id)
            .await
            .iter()
            .all(|row| row.send_after.is_none()),
        "a refused release flags nothing"
    );
    fx.run_sender(night()).await;
    assert_eq!(fx.graph.send_count(), 0);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn send_now_is_refused_for_a_batch_that_is_not_approved() {
    // GUARD: the `approved` status check in `whatsapp_send_now_batch`. A pending batch has
    // not been approved, so releasing it would send what the owner never approved.
    let fx = fixture().await;
    let batch_id = Uuid::new_v4();
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH,
        batch(batch_id, &["+27820000061"]),
    )
    .await
    .expect("owner prepares a batch");

    let refusal = rejection(
        fx.command(&fx.owner, KIND_WHATSAPP_BATCH_DECISION, send_now(batch_id))
            .await,
    );
    assert!(refusal.contains("approved batch"), "{refusal}");
    let rows = batch_rows(&fx, batch_id).await;
    assert_eq!(rows[0].state, "held");
    assert!(rows[0].send_after.is_none());
    fx.run_sender(night()).await;
    fx.run_sender(base()).await;
    assert_eq!(fx.graph.send_count(), 0, "a pending batch never sends");

    // A rejected batch is refused the same way, and an unknown one too.
    let rejected = Uuid::new_v4();
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH,
        batch(rejected, &["+27820000062"]),
    )
    .await
    .expect("owner prepares a second batch");
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH_DECISION,
        json!({"v": 1, "batchId": rejected.to_string(), "decision": "reject"}),
    )
    .await
    .expect("owner rejects it");
    let refusal = rejection(
        fx.command(&fx.owner, KIND_WHATSAPP_BATCH_DECISION, send_now(rejected))
            .await,
    );
    assert!(refusal.contains("approved batch"), "{refusal}");
    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_BATCH_DECISION,
            send_now(Uuid::new_v4()),
        )
        .await,
    );
    assert!(refusal.contains("no such batch"), "{refusal}");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn owner_pause_command_stops_ready_rows_and_never_replays_an_expired_lease() {
    // GUARD: this sends the exact desktop `sendingPaused` settings payload through the signed
    // command handler, then exercises the production lease-expiry and sender paths. Removing
    // the handler field, the durable pause fence, or the sender pause check makes this fail.
    let fx = fixture().await;
    let batch_id = approved_batch(&fx, &["+27820000071", "+27820000072"]).await;
    let rows = batch_rows(&fx, batch_id).await;
    let lease = Uuid::new_v4();
    assert!(fx
        .state
        .db
        .whatsapp_claim_message(
            fx.community(),
            rows[0].id,
            fx.connection_id().await,
            lease,
            base() + Duration::minutes(1),
            base(),
        )
        .await
        .expect("claim the in-flight row"));

    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SETTINGS,
        json!({"v": 1, "sendingPaused": true}),
    )
    .await
    .expect("the owner pause command is accepted");

    let settings = fx
        .state
        .db
        .whatsapp_ensure_settings(fx.community())
        .await
        .expect("settings after owner pause");
    assert!(settings.send_paused, "the account is durably paused");
    assert_eq!(settings.pause_reason.as_deref(), Some("owner paused"));
    assert!(settings.owner_paused, "the owner pause has its own source");
    let owner_pubkey = fx.owner.public_key().to_bytes();
    assert_eq!(
        settings.owner_paused_by.as_deref(),
        Some(owner_pubkey.as_slice()),
        "the status identifies who paused sending"
    );
    assert!(
        settings.owner_paused_at.is_some(),
        "the status identifies when the owner pause started"
    );
    let status = connect::status_view(&fx.state, &fx.tenant)
        .await
        .expect("owner pause status projection");
    assert_eq!(status["sendingPaused"], json!(true));
    assert_eq!(status["pauseReason"], json!("owner paused"));
    assert_eq!(status["ownerPaused"], json!(true));
    assert_eq!(status["ownerPausedBy"], json!(hex::encode(owner_pubkey)));
    assert!(status["ownerPausedAt"].as_str().is_some());
    let (action, actor, detail): (String, Vec<u8>, Value) = sqlx::query_as(
        "SELECT action, actor_pubkey, detail FROM audit_log \
         WHERE community_id = $1 AND object_id = 'whatsapp-sending' \
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(fx.community().as_uuid())
    .fetch_one(&fx.pool)
    .await
    .expect("owner pause audit entry");
    assert_eq!(action, "whatsapp_sending_pause_changed");
    assert_eq!(actor, owner_pubkey);
    assert_eq!(detail["paused"], json!(true));
    assert_eq!(detail["reason"], json!("owner paused"));

    // The sender can have listed this row before the owner command committed. The production
    // claim is the final durable fence before Graph, so it must still refuse that race.
    assert!(
        !fx.state
            .db
            .whatsapp_claim_message(
                fx.community(),
                rows[1].id,
                fx.connection_id().await,
                Uuid::new_v4(),
                base() + Duration::minutes(3),
                base() + Duration::minutes(2),
            )
            .await
            .expect("paused rows cannot be claimed"),
        "the final claim fence rejects a row queued before the owner pause"
    );

    let mut last_phone_refresh = HashMap::new();
    let mut last_template_sync = HashMap::new();
    sender::tick(
        &fx.state,
        base() + Duration::minutes(2),
        &mut last_phone_refresh,
        &mut last_template_sync,
    )
    .await
    .expect("sender tick while paused");

    assert_eq!(
        fx.graph.send_count(),
        0,
        "a paused account reaches no Graph send"
    );
    let rows = batch_rows(&fx, batch_id).await;
    assert_eq!(
        rows[0].state, "unconfirmed",
        "an expired in-flight lease is never returned to the send queue"
    );
    assert_eq!(rows[1].state, "ready", "the untouched row stays queued");

    // The quality reader owns only its own source. Recovery must not erase the owner pause.
    connect::apply_phone_info(
        &fx.state,
        &fx.tenant,
        fx.connection_id().await,
        &PhoneInfo {
            display_phone_number: Some("+27 82 000 0000".into()),
            verified_name: Some("Horizon Labs".into()),
            quality_rating: Some("RED".into()),
            status: Some("CONNECTED".into()),
        },
    )
    .await;
    let quality_red = fx
        .state
        .db
        .whatsapp_ensure_settings(fx.community())
        .await
        .expect("settings after quality red");
    assert!(quality_red.owner_paused);
    assert!(fx.number().await.quality_paused);
    assert_eq!(quality_red.pause_reason.as_deref(), Some("owner paused"));

    connect::apply_phone_info(
        &fx.state,
        &fx.tenant,
        fx.connection_id().await,
        &PhoneInfo {
            display_phone_number: Some("+27 82 000 0000".into()),
            verified_name: Some("Horizon Labs".into()),
            quality_rating: Some("GREEN".into()),
            status: Some("CONNECTED".into()),
        },
    )
    .await;
    let quality_recovered = fx
        .state
        .db
        .whatsapp_ensure_settings(fx.community())
        .await
        .expect("settings after quality recovery");
    assert!(quality_recovered.owner_paused);
    assert!(!fx.number().await.quality_paused);
    assert!(quality_recovered.send_paused);

    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SETTINGS,
        json!({"v": 1, "sendingPaused": false}),
    )
    .await
    .expect("the owner resume command is accepted");
    let resumed = fx
        .state
        .db
        .whatsapp_ensure_settings(fx.community())
        .await
        .expect("settings after owner resume");
    assert!(!resumed.owner_paused);
    assert!(!fx.number().await.quality_paused);
    assert!(!resumed.send_paused);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn send_now_still_refuses_opted_out_contacts_and_a_stopped_number() {
    // GUARD: the opted_out check in `sender::process_community` runs before the new-chat
    // branch, and `send_paused` (quality RED) stops the whole pass. send_now skips only the
    // window and the gap.
    let fx = fixture().await;
    let batch_id = approved_batch(&fx, &["+27820000041", "+27820000042"]).await;
    assert_eq!(
        fx.deliver(APP_SECRET, &inbound("27820000041", "wamid.IN41", "STOP"))
            .await,
        StatusCode::OK
    );
    fx.command(&fx.owner, KIND_WHATSAPP_BATCH_DECISION, send_now(batch_id))
        .await
        .expect("owner releases the test batch");

    // Quality RED stops sending: nothing goes, not even the released rows.
    fx.state
        .db
        .whatsapp_set_number_quality_paused(fx.community(), fx.connection_id().await, true)
        .await
        .expect("quality stop");
    fx.run_sender(night()).await;
    assert_eq!(fx.graph.send_count(), 0, "a quality stop beats send_now");

    fx.state
        .db
        .whatsapp_set_number_quality_paused(fx.community(), fx.connection_id().await, false)
        .await
        .expect("quality recovers");
    fx.run_sender(night()).await;
    assert_eq!(
        fx.graph.send_count(),
        1,
        "only the contact who did not opt out is messaged"
    );
    let rows = batch_rows(&fx, batch_id).await;
    let opted_out = rows
        .iter()
        .find(|row| row.wa_id == "27820000041")
        .expect("the opted-out row");
    assert_eq!(opted_out.state, "skipped");
    assert!(
        opted_out
            .skip_reason
            .as_deref()
            .is_some_and(|reason| reason.contains("opted out")),
        "{:?}",
        opted_out.skip_reason
    );
}

/// Seed a contact created a day ago, with one inbound text, one inbound button and one sent
/// template, all a day old and all without a Colony message: what production held after the
/// first outreach batch on 30 Oct.
async fn seed_old_unposted_chat(fx: &Fixture, wa_id: &str, profile_name: &str) {
    let day_ago = Utc::now() - Duration::days(1);
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), wa_id, Some(profile_name))
        .await
        .expect("contact");
    sqlx::query(
        "UPDATE whatsapp_contacts SET created_at = $3 WHERE community_id = $1 AND wa_id = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(wa_id)
    .bind(day_ago)
    .execute(&fx.pool)
    .await
    .expect("backdate the contact");
    sqlx::query(
        "INSERT INTO whatsapp_messages \
         (community_id, id, wa_id, direction, kind, body, state, wamid, sent_at, created_at) \
         VALUES ($1, $2, $3, 'out', 'template', 'Hi, it is Sam.', 'read', $4, $5, $5)",
    )
    .bind(fx.community().as_uuid())
    .bind(Uuid::new_v4())
    .bind(wa_id)
    .bind(format!("wamid.OUT{wa_id}"))
    .bind(day_ago)
    .execute(&fx.pool)
    .await
    .expect("sent template");
    for (offset, kind, body) in [(60, "button", "Yes, call me"), (120, "text", "Thanks")] {
        fx.state
            .db
            .whatsapp_insert_inbound(
                fx.community(),
                wa_id,
                kind,
                body,
                &format!("wamid.IN{offset}{wa_id}"),
                day_ago + Duration::seconds(offset),
            )
            .await
            .expect("inbound")
            .expect("new row");
    }
}

async fn channel_events(
    fx: &Fixture,
    channel: Uuid,
    wa_id: &str,
) -> Vec<(String, DateTime<Utc>, Value)> {
    sqlx::query_as::<_, (String, DateTime<Utc>, Value)>(
        "SELECT content, created_at, tags FROM events \
         WHERE community_id = $1 AND channel_id = $2 AND kind = 9 \
           AND tags @> jsonb_build_array(jsonb_build_array('wa', $3::text)) \
         ORDER BY created_at, id",
    )
    .bind(fx.community().as_uuid())
    .bind(channel)
    .bind(wa_id)
    .fetch_all(&fx.pool)
    .await
    .expect("channel events")
}

async fn account_pause_notices(fx: &Fixture, channel: Uuid) -> Vec<(String, Value)> {
    sqlx::query_as::<_, (String, Value)>(
        "SELECT content, tags FROM events \
         WHERE community_id = $1 AND channel_id = $2 AND kind = 9 \
           AND tags @> jsonb_build_array(jsonb_build_array('wa-notice', 'account_sending_paused')) \
         ORDER BY created_at, id",
    )
    .bind(fx.community().as_uuid())
    .bind(channel)
    .fetch_all(&fx.pool)
    .await
    .expect("account-pause notices")
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn rows_unposted_for_a_day_post_by_themselves_under_the_replica_fence() {
    // GUARD (self-heal): production held three rows of a contact created a day earlier. The
    // thread root was signed with `contact.created_at` and each reply with the message time, so
    // the 960 s replica-fence floor refused every attempt, every 5 s, for ever.
    // `channel::fence_safe_time` stamps them inside the floor; `repair_unposted` then posts them.
    let fx = fence_fixture().await;
    let channel = fx.outreach_channel().await;
    let wa_id = "27683735905";
    seed_old_unposted_chat(&fx, wa_id, ".").await;
    assert!(channel_events(&fx, channel, wa_id).await.is_empty());

    let now = Utc::now();
    sender::repair_unposted(&fx.state, &fx.tenant, Some(channel), now).await;

    let contact = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), wa_id)
        .await
        .expect("contact")
        .expect("exists");
    let root = contact
        .thread_root_event_id
        .expect("the thread root is recorded");
    let events = channel_events(&fx, channel, wa_id).await;
    assert_eq!(events.len(), 4, "one root and three posts: {events:?}");
    let roots: Vec<_> = events
        .iter()
        .filter(|(content, _, _)| content.starts_with("WhatsApp: "))
        .collect();
    assert_eq!(roots.len(), 1, "exactly one thread root");
    // GUARD: a profile name of "." shows the number.
    assert_eq!(roots[0].0, "WhatsApp: +27683735905 (+27683735905)");
    let root_at = roots[0].1;
    let floor = Duration::seconds(buzz_db::replica_fence::CREATED_AT_FLOOR_SECS);
    for (content, at, _) in &events {
        assert!(now - *at < floor, "{content:?} at {at} is inside the fence");
        assert!(*at >= root_at, "{content:?} is never before its root");
    }
    for message in fx.thread(wa_id).await {
        let event = message
            .event_id
            .expect("every message has its Colony event");
        assert_ne!(event, root, "a reply, not the root");
    }

    // A second pass has nothing left to do: still one root, no duplicates.
    sender::repair_unposted(
        &fx.state,
        &fx.tenant,
        Some(channel),
        now + Duration::seconds(5),
    )
    .await;
    assert_eq!(channel_events(&fx, channel, wa_id).await.len(), 4);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_stale_contact_copy_joins_the_thread_root_that_already_won() {
    // GUARD: `ensure_thread_root` re-reads the contact before it posts, and
    // `whatsapp_set_thread_root` reports a lost compare-and-set, so two racing first posts end
    // with ONE recorded root and every reply under it.
    let fx = fence_fixture().await;
    let channel = fx.outreach_channel().await;
    let wa_id = "27683735906";
    seed_old_unposted_chat(&fx, wa_id, "Lerato").await;
    let stale = fx
        .state
        .db
        .whatsapp_get_contact(fx.community(), wa_id)
        .await
        .expect("contact")
        .expect("exists");
    assert!(stale.thread_root_event_id.is_none());

    let first = super::channel::ensure_thread_root(&fx.state, &fx.tenant, channel, &stale)
        .await
        .expect("first root");
    // The racer holds the same stale copy (no root yet) and must land on the same root.
    let second = super::channel::ensure_thread_root(&fx.state, &fx.tenant, channel, &stale)
        .await
        .expect("second root");
    assert_eq!(first, second);
    assert!(
        !fx.state
            .db
            .whatsapp_set_thread_root(fx.community(), wa_id, &[7u8; 32])
            .await
            .expect("set again"),
        "the first writer wins"
    );
    let roots = channel_events(&fx, channel, wa_id)
        .await
        .into_iter()
        .filter(|(content, _, _)| content.starts_with("WhatsApp: Lerato"))
        .count();
    assert_eq!(roots, 1);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_post_that_keeps_failing_backs_off_then_gives_up_without_starving_other_rows() {
    // GUARD: `repair_unposted` used to retry the same failing rows every 5 s for ever, and 25
    // such rows would have starved every row behind them (AGENTS.md rules 1 and 4).
    let fx = fixture().await;
    let wa_id = "27683735907";
    seed_old_unposted_chat(&fx, wa_id, "Thabo").await;
    // A channel that does not exist: every post is refused, which stands for a permanent failure.
    let missing = Some(Uuid::new_v4());
    let attempts = || async {
        sqlx::query_scalar::<_, i32>(
            "SELECT COALESCE(sum(post_attempts), 0)::int FROM whatsapp_messages \
             WHERE community_id = $1 AND wa_id = $2",
        )
        .bind(fx.community().as_uuid())
        .bind(wa_id)
        .fetch_one(&fx.pool)
        .await
        .expect("attempts")
    };

    let t0 = Utc::now();
    sender::repair_unposted(&fx.state, &fx.tenant, missing, t0).await;
    assert_eq!(attempts().await, 3, "each of the three rows tried once");
    // Inside the first backoff (5 s) nothing is tried.
    sender::repair_unposted(&fx.state, &fx.tenant, missing, t0 + Duration::seconds(2)).await;
    assert_eq!(attempts().await, 3, "no retry inside the backoff");
    // After it, each row is tried again, and the wait doubles.
    sender::repair_unposted(&fx.state, &fx.tenant, missing, t0 + Duration::seconds(6)).await;
    assert_eq!(attempts().await, 6);
    sender::repair_unposted(&fx.state, &fx.tenant, missing, t0 + Duration::seconds(10)).await;
    assert_eq!(attempts().await, 6, "the second wait is 10 s");

    // Hours apart the rows keep failing until they give up for good.
    let mut at = t0 + Duration::seconds(6);
    for _ in 0..40 {
        at += Duration::hours(2);
        sender::repair_unposted(&fx.state, &fx.tenant, missing, at).await;
    }
    let total = attempts().await;
    assert_eq!(
        total,
        3 * buzz_db::whatsapp::POST_MAX_ATTEMPTS,
        "stops at the cap"
    );
    let gave_up: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM whatsapp_messages \
         WHERE community_id = $1 AND wa_id = $2 AND post_gave_up_at IS NOT NULL",
    )
    .bind(fx.community().as_uuid())
    .bind(wa_id)
    .fetch_one(&fx.pool)
    .await
    .expect("gave up");
    assert_eq!(gave_up, 3);
    sender::repair_unposted(&fx.state, &fx.tenant, missing, at + Duration::days(30)).await;
    assert_eq!(attempts().await, total, "a row that gave up is not retried");

    // Backed-off rows leave the list, so a healthy row behind 25 failing ones is reached.
    let other = "27683735908";
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), other, Some("Nomsa"))
        .await
        .expect("contact");
    let mut ids = Vec::new();
    for index in 0..26 {
        let id = fx
            .state
            .db
            .whatsapp_insert_inbound(
                fx.community(),
                other,
                "text",
                "hello",
                &format!("wamid.STARVE{index:02}"),
                t0 + Duration::seconds(index),
            )
            .await
            .expect("inbound")
            .expect("new row");
        ids.push(id);
    }
    let now = t0;
    let first_page = fx
        .state
        .db
        .whatsapp_list_unposted(fx.community(), 25, now)
        .await
        .expect("list");
    assert_eq!(first_page.len(), 25);
    for message in &first_page {
        fx.state
            .db
            .whatsapp_note_post_failure(fx.community(), message.id, now)
            .await
            .expect("note failure");
    }
    let next = fx
        .state
        .db
        .whatsapp_list_unposted(fx.community(), 25, now)
        .await
        .expect("list");
    assert!(
        next.iter().any(|message| ids.contains(&message.id)),
        "a row behind the failing page is reached"
    );
    assert!(next
        .iter()
        .all(|m| !first_page.iter().any(|f| f.id == m.id)));
}

// ── Outreach desk: stage, label, views ─────────────────────────────────────────────────────

/// The contact as the app reads it (`thread` answer), with the desk fields.
async fn contact_json(fx: &Fixture, wa_id: &str) -> Value {
    crate::api::whatsapp::thread_view(&fx.state, fx.community(), wa_id, 50, true, Utc::now())
        .await
        .expect("thread view")["contact"]
        .clone()
}

/// The contact as desktop 3.0.38 reads it. `whatsappOutreachApi.test.mjs` binds this capability
/// marker to every desktop query; the no-marker helper above deliberately remains legacy-safe.
async fn contact_json_current_desktop(fx: &Fixture, wa_id: &str) -> Value {
    crate::api::whatsapp::thread_view_for_capability(
        &fx.state,
        fx.community(),
        wa_id,
        50,
        true,
        Utc::now(),
        crate::whatsapp::desk::StageSupport::CURRENT,
    )
    .await
    .expect("current desktop thread view")["contact"]
        .clone()
}

/// An inbound button tap with an explicit time and the message it answers.
fn tap_at(
    from: &str,
    wamid: &str,
    title: &str,
    context: Option<&str>,
    at: DateTime<Utc>,
) -> String {
    let mut message = json!({"from": from, "id": wamid, "timestamp": at.timestamp().to_string(),
                      "type": "button", "button": {"text": title, "payload": "x"}});
    if let Some(context) = context {
        message["context"] = json!({"from": "27820000000", "id": context});
    }
    json!({"object": "whatsapp_business_account", "entry": [{"id": WABA_ID, "changes": [{
    "field": "messages",
    "value": {
        "messaging_product": "whatsapp",
        "metadata": {"display_phone_number": "27820000000", "phone_number_id": PHONE_ID},
        "contacts": [{"profile": {"name": "Naledi"}, "wa_id": from}],
        "messages": [message]
    }}]}]})
    .to_string()
}

/// An outbound template row that reached the contact, as a delivered opener does.
async fn seed_opener(fx: &Fixture, wa_id: &str, wamid: &str, state: &str, code: Option<&str>) {
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), wa_id, None)
        .await
        .expect("contact");
    sqlx::query(
        "INSERT INTO whatsapp_messages (community_id, id, wa_id, direction, kind, body, \
             template_name, template_language, state, wamid, error_code, sent_at, created_at) \
         VALUES ($1, $2, $3, 'out', 'template', 'Hi', 'intro', 'en', $4, $5, $6, now() - interval '2 hours', now() - interval '2 hours')",
    )
    .bind(fx.community().as_uuid())
    .bind(Uuid::new_v4())
    .bind(wa_id)
    .bind(state)
    .bind(wamid)
    .bind(code)
    .execute(&fx.pool)
    .await
    .expect("seed opener");
}

async fn set_template_buttons(fx: &Fixture, buttons: Value) {
    sqlx::query(
        "UPDATE whatsapp_templates SET buttons = $2 WHERE community_id = $1 AND name = 'intro'",
    )
    .bind(fx.community().as_uuid())
    .bind(buttons)
    .execute(&fx.pool)
    .await
    .expect("set template buttons");
}

fn update(wa_id: &str, body: Value) -> Value {
    let mut content = json!({"v": 1, "waId": wa_id});
    content
        .as_object_mut()
        .expect("object")
        .extend(body.as_object().expect("object").clone());
    content
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn only_people_who_may_reply_can_change_a_stage_or_name_and_every_change_is_audited() {
    // GUARD: `Access::can_send` check in `handle_contact_update`. Without it the plain member
    // below moves the card.
    let fx = fixture().await;
    let wa = "27821230101";
    seed_opener(&fx, wa, "wamid.OUT-A", "delivered", None).await;

    let member = Keys::generate();
    let refusal = rejection(
        fx.command(
            &member,
            KIND_WHATSAPP_CONTACT_UPDATE,
            update(wa, json!({"stage": "client"})),
        )
        .await,
    );
    assert!(
        refusal.contains("only the owner, admins, their agents and Outreach members"),
        "{refusal}"
    );
    let refusal = rejection(
        fx.command(
            &member,
            KIND_WHATSAPP_CONTACT_UPDATE,
            update(wa, json!({"label": "Mine now"})),
        )
        .await,
    );
    assert!(refusal.contains("only the owner"), "{refusal}");
    let view = contact_json(&fx, wa).await;
    assert_eq!(view["stage"], "contacted", "a refused change moves nothing");
    assert_eq!(view["label"], Value::Null);

    // Owner, admin, Scout (an agent owned by the owner) and an Outreach channel member.
    let admin = Keys::generate();
    fx.state
        .db
        .add_relay_member(
            fx.community(),
            &admin.public_key().to_hex(),
            "admin",
            Some(&fx.owner.public_key().to_hex()),
        )
        .await
        .expect("admin");
    let scout = Keys::generate();
    own_agent(&fx, &scout, &fx.owner).await;
    let outreach = Keys::generate();
    fx.state
        .db
        .add_member(
            fx.community(),
            fx.outreach_channel().await,
            &outreach.public_key().to_bytes(),
            MemberRole::Member,
            Some(&fx.owner.public_key().to_bytes()),
        )
        .await
        .expect("outreach member");
    for (who, keys, stage) in [
        ("owner", &fx.owner, "replied"),
        ("admin", &admin, "wants_call"),
        ("scout", &scout, "quote_sent"),
        ("outreach member", &outreach, "no_thanks"),
    ] {
        fx.command(
            keys,
            KIND_WHATSAPP_CONTACT_UPDATE,
            update(wa, json!({"stage": stage})),
        )
        .await
        .unwrap_or_else(|error| panic!("{who} may set a stage: {error:?}"));
        let view = contact_json(&fx, wa).await;
        assert_eq!(view["stage"], stage, "{who}");
        assert_eq!(view["stageSetBy"], keys.public_key().to_hex(), "{who}");
    }

    // Facts cannot be set; neither can a word that is not a stage.
    for bad in ["queued", "stopped", "not_on_whatsapp", "won", "none"] {
        let refusal = rejection(
            fx.command(
                &fx.owner,
                KIND_WHATSAPP_CONTACT_UPDATE,
                update(wa, json!({"stage": bad})),
            )
            .await,
        );
        assert!(refusal.contains("stage must be"), "{bad}: {refusal}");
    }
    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_CONTACT_UPDATE,
            update(wa, json!({})),
        )
        .await,
    );
    assert!(refusal.contains("nothing to change"), "{refusal}");

    // Label: set shows everywhere, the profile name stays secondary, null clears it.
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_CONTACT_UPDATE,
        update(wa, json!({"label": "  Plane   Tree Hotel "})),
    )
    .await
    .expect("rename");
    let view = contact_json(&fx, wa).await;
    assert_eq!(view["label"], "Plane Tree Hotel");
    assert_eq!(view["displayName"], "Plane Tree Hotel");
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_CONTACT_UPDATE,
        update(wa, json!({"label": null})),
    )
    .await
    .expect("clear");
    let view = contact_json(&fx, wa).await;
    assert_eq!(view["label"], Value::Null);
    assert_eq!(
        view["displayName"], "+27821230101",
        "no profile name yet: the number"
    );
    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_CONTACT_UPDATE,
            update(wa, json!({"label": "   "})),
        )
        .await,
    );
    assert!(refusal.contains("label is empty"), "{refusal}");
    let unknown = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_CONTACT_UPDATE,
            update("27821239999", json!({"stage": "client"})),
        )
        .await,
    );
    assert!(unknown.contains("no such contact"), "{unknown}");

    // Audit: 4 stage changes + set label + clear label, none for the refused ones.
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE community_id = $1 AND action = 'whatsapp_contact_updated'",
    )
    .bind(fx.community().as_uuid())
    .fetch_one(&fx.pool)
    .await
    .expect("audit count");
    assert_eq!(audited, 6, "every accepted change is audited");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_manual_stage_holds_against_older_facts_and_gives_way_to_a_newer_positive_tap() {
    // GUARD: precedence in `buzz_core::whatsapp_stage::derive_stage`, read through the view.
    let fx = fixture().await;
    let wa = "27821230102";
    seed_opener(&fx, wa, "wamid.OUT-B", "delivered", None).await;
    set_template_buttons(
        &fx,
        json!([{"type": "QUICK_REPLY", "text": "Yes, call me"}, {"type": "QUICK_REPLY", "text": "No thanks"}]),
    )
    .await;
    let view = contact_json(&fx, wa).await;
    assert_eq!(view["stage"], "contacted");
    assert_eq!(view["stageSetBy"], "auto");
    assert!(view["lastContactedAt"].is_string());
    assert_eq!(view["lastOutboundState"], "delivered");

    // The owner moves it to call_booked; a plain reply later does not pull it back.
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_CONTACT_UPDATE,
        update(wa, json!({"stage": "call_booked"})),
    )
    .await
    .expect("move");
    assert_eq!(
        fx.deliver(APP_SECRET, &inbound(wa, "wamid.IN-B1", "ok thanks"))
            .await,
        StatusCode::OK
    );
    let view = contact_json(&fx, wa).await;
    assert_eq!(
        view["stage"], "call_booked",
        "never backwards automatically"
    );
    assert_eq!(view["stageSetBy"], fx.owner.public_key().to_hex());
    assert!(view["lastReplyAt"].is_string());

    // Moved down by hand, the owner's word beats the older reply too.
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_CONTACT_UPDATE,
        update(wa, json!({"stage": "contacted"})),
    )
    .await
    .expect("move down");
    assert_eq!(contact_json(&fx, wa).await["stage"], "contacted");

    // A NEWER tap on the first quick-reply button implies a later stage and wins.
    let later = Utc::now() + Duration::minutes(5);
    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &tap_at(
                wa,
                "wamid.IN-B2",
                "Yes, call me",
                Some("wamid.OUT-B"),
                later
            )
        )
        .await,
        StatusCode::OK
    );
    let view = contact_json(&fx, wa).await;
    assert_eq!(view["stage"], "wants_call");
    assert_eq!(view["stageSetBy"], "auto");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn no_thanks_and_stop_both_opt_out_but_read_as_different_stages() {
    // GUARD: `classify_opt_out` stores the reason; `OptOutKind::from_reason` reads it.
    let fx = fixture().await;
    let community = fx.community();
    let reason_of = |wa: &'static str| {
        let fx = &fx;
        async move {
            fx.state
                .db
                .whatsapp_get_contact(fx.community(), wa)
                .await
                .expect("contact")
                .expect("exists")
        }
    };

    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &button_tap("27821230111", "wamid.IN-N1", "No thanks")
        )
        .await,
        StatusCode::OK
    );
    let contact = reason_of("27821230111").await;
    assert!(
        contact.opted_out_at.is_some(),
        "No thanks still blocks sending"
    );
    assert_eq!(contact.opt_out_reason.as_deref(), Some("no_thanks"));
    assert_eq!(contact_json(&fx, "27821230111").await["stage"], "no_thanks");
    assert_eq!(contact_json(&fx, "27821230111").await["optedOut"], true);

    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &button_tap("27821230112", "wamid.IN-N2", "Stop messages")
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        reason_of("27821230112").await.opt_out_reason.as_deref(),
        Some("stop")
    );
    assert_eq!(contact_json(&fx, "27821230112").await["stage"], "stopped");

    assert_eq!(
        fx.deliver(APP_SECRET, &inbound("27821230113", "wamid.IN-N3", "STOP"))
            .await,
        StatusCode::OK
    );
    assert_eq!(contact_json(&fx, "27821230113").await["stage"], "stopped");

    // A row from before the desk ("asked to stop") reads as stopped.
    fx.state
        .db
        .whatsapp_ensure_contact(community, "27821230114", Some("Old"))
        .await
        .expect("contact");
    fx.state
        .db
        .whatsapp_opt_out(community, "27821230114", "asked to stop", Utc::now())
        .await
        .expect("opt out");
    assert_eq!(contact_json(&fx, "27821230114").await["stage"], "stopped");

    // An opted-out contact cannot be moved by hand: the stage would show nothing.
    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_CONTACT_UPDATE,
            update("27821230111", json!({"stage": "client"})),
        )
        .await,
    );
    assert!(refusal.contains("cannot be changed"), "{refusal}");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_tap_on_the_templates_first_quick_reply_button_wants_a_call() {
    // GUARD: `tap_means_wants_call` reads the stored template buttons through the tapped
    // message; the literal texts are only the fallback for an unknown template.
    let fx = fixture().await;
    for (wa, wamid) in [
        ("27821230121", "wamid.OUT-W1"),
        ("27821230122", "wamid.OUT-W2"),
        ("27821230123", "wamid.OUT-W3"),
    ] {
        seed_opener(&fx, wa, wamid, "delivered", None).await;
    }
    let now = Utc::now();

    // First button "Send me a quote" (not a literal text we know): tapping it counts.
    set_template_buttons(
        &fx,
        json!([{"type": "QUICK_REPLY", "text": "Send me a quote"}, {"type": "QUICK_REPLY", "text": "No thanks"}]),
    )
    .await;
    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &tap_at(
                "27821230121",
                "wamid.IN-W1",
                "Send me a quote",
                Some("wamid.OUT-W1"),
                now
            )
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        contact_json(&fx, "27821230121").await["stage"],
        "wants_call"
    );

    // The literal "Yes, call me" on a template whose first button is something else is just a reply.
    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &tap_at(
                "27821230122",
                "wamid.IN-W2",
                "Yes, call me",
                Some("wamid.OUT-W2"),
                now
            )
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(contact_json(&fx, "27821230122").await["stage"], "replied");

    // Redelivery of the same tap changes nothing (idempotent).
    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &tap_at(
                "27821230121",
                "wamid.IN-W1",
                "Send me a quote",
                Some("wamid.OUT-W1"),
                now
            )
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        contact_json(&fx, "27821230121").await["stage"],
        "wants_call"
    );

    // No context (template unknown): the literal fallback applies.
    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &tap_at("27821230123", "wamid.IN-W3", "Yes, tell me more", None, now)
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        contact_json(&fx, "27821230123").await["stage"],
        "wants_call"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_failed_send_with_the_meta_undeliverable_code_is_not_on_whatsapp_until_a_later_send_lands(
) {
    let fx = fixture().await;
    let wa = "27821230131";
    seed_opener(&fx, wa, "wamid.OUT-F1", "failed", Some("131026")).await;
    assert_eq!(contact_json(&fx, wa).await["stage"], "not_on_whatsapp");
    assert_eq!(contact_json(&fx, wa).await["lastOutboundState"], "failed");

    // Another failure code (a spam block) is not "not on WhatsApp".
    let other = "27821230132";
    seed_opener(&fx, other, "wamid.OUT-F2", "failed", Some("131049")).await;
    assert_ne!(contact_json(&fx, other).await["stage"], "not_on_whatsapp");

    // A newer message that reached the contact clears it.
    sqlx::query(
        "INSERT INTO whatsapp_messages (community_id, id, wa_id, direction, kind, body, state, wamid, sent_at, created_at) \
         VALUES ($1, $2, $3, 'out', 'text', 'Hello again', 'sent', 'wamid.OUT-F3', now(), now())",
    )
    .bind(fx.community().as_uuid())
    .bind(Uuid::new_v4())
    .bind(wa)
    .execute(&fx.pool)
    .await
    .expect("later send");
    assert_eq!(contact_json(&fx, wa).await["stage"], "contacted");

    // A manual move is refused while the number is unreachable.
    let blocked = "27821230133";
    seed_opener(&fx, blocked, "wamid.OUT-F4", "failed", Some("131026")).await;
    let refusal = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_CONTACT_UPDATE,
            update(blocked, json!({"stage": "client"})),
        )
        .await,
    );
    assert!(refusal.contains("cannot be changed"), "{refusal}");
}

/// A contact linked to the lead at `stage`, with the lead record stored the way production
/// stores it: inside a channel of the company. Returns the lead id.
async fn seed_contact_with_lead(
    fx: &Fixture,
    wa_id: &str,
    business: &str,
    stage: ProspectStage,
) -> String {
    let channel = fx.outreach_channel().await;
    let lead_id = seed_prospect_head_staged(
        fx,
        Some(channel),
        &format!("+{wa_id}"),
        business,
        "active",
        None,
        "Hospitality",
        "Guesthouse",
        stage,
    )
    .await;
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), wa_id, Some("Meta profile"))
        .await
        .expect("contact");
    sqlx::query(
        "UPDATE whatsapp_contacts SET lead_id = $3 \
         WHERE community_id = $1 AND wa_id = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(wa_id)
    .bind(&lead_id)
    .execute(&fx.pool)
    .await
    .expect("link the contact to its lead");
    lead_id
}

/// The customer record of `lead_id` with one booked call, stored the way production stores
/// it: relay signed, outside every channel.
async fn seed_customer_record_with_a_booked_call(fx: &Fixture, lead_id: &str) {
    let at = base().timestamp();
    let relay = fx.state.relay_keypair.public_key().to_hex();
    let source = CustomerSource {
        party_id: lead_id.to_owned(),
        prospect: None,
        clients: Vec::new(),
        proposals: Vec::new(),
        acceptances: Vec::new(),
        payments: Vec::new(),
        invoices: Vec::new(),
        jobs: Vec::new(),
        whatsapp: None,
    };
    let manual = ManualState {
        milestones: vec![Milestone {
            milestone_id: "1".repeat(64),
            kind: MilestoneKind::CallBooked,
            title: None,
            at,
            note: None,
            file_ref: None,
            by_pubkey: relay.clone(),
            recorded_at: at,
        }],
        ..ManualState::default()
    };
    let head = compute_customer_record(&source, &manual, at, &relay, None);
    let d_tag = customer_d_tag(lead_id).expect("customer d tag");
    let event = EventBuilder::new(
        Kind::Custom(KIND_CUSTOMER_HEAD as u16),
        serde_json::to_string(&head).expect("serialize customer head"),
    )
    .tags(vec![
        Tag::parse(["d", d_tag.as_str()]).expect("customer d tag")
    ])
    .sign_with_keys(&fx.state.relay_keypair)
    .expect("sign customer head");
    let (_, inserted) = fx
        .state
        .db
        .replace_parameterized_event(fx.community(), &event, &d_tag, None)
        .await
        .expect("insert customer head");
    assert!(inserted, "the fixture customer head is stored");
}

/// Turn co-founder mode on through the production settings command.
async fn enable_cofounder(fx: &Fixture) {
    let event = buzz_sdk::company_records::build_cofounder_action(
        &CofounderSettings {
            enabled: true,
            ..CofounderSettings::default()
        },
        None,
    )
    .expect("build co-founder action")
    .sign_with_keys(&fx.owner)
    .expect("sign co-founder action");
    let auth = IngestAuth::Http {
        pubkey: fx.owner.public_key(),
        scopes: vec![buzz_auth::Scope::MessagesWrite],
        auth_method: HttpAuthMethod::DevPubkey,
    };
    crate::handlers::company_cofounder::handle(&fx.tenant, &fx.state, event, auth)
        .await
        .expect("enable co-founder mode");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_contact_linked_to_a_lead_shows_its_business_and_stage_on_the_desk() {
    // GUARD: production stores every lead record inside a channel of the company and every
    // customer record outside channels. The desk looked for both outside channels, so it found
    // no lead at all: no business name, no website, and a lost lead or a booked call never
    // moved the stage. The thread view, the list and the counts all read through `desk::load`.
    let fx = fixture().await;
    enable_cofounder(&fx).await;
    let open = "27821230001";
    let lost = "27821230002";
    let booked = "27821230003";
    seed_contact_with_lead(&fx, open, "Plane Tree Hotel", ProspectStage::Qualified).await;
    seed_contact_with_lead(&fx, lost, "Closed Gate Lodge", ProspectStage::Lost).await;
    let booked_lead = seed_contact_with_lead(
        &fx,
        booked,
        "Jacaranda Guesthouse",
        ProspectStage::Qualified,
    )
    .await;
    seed_customer_record_with_a_booked_call(&fx, &booked_lead).await;
    // A contact without a lead keeps working and carries no business fields.
    let unlinked = "27821230004";
    fx.state
        .db
        .whatsapp_ensure_contact(fx.community(), unlinked, Some("Thabo"))
        .await
        .expect("contact");

    // The thread view.
    let contact = contact_json_current_desktop(&fx, open).await;
    assert_eq!(contact["businessName"], "Plane Tree Hotel", "{contact}");
    assert_eq!(contact["website"], "https://example.test");
    assert_eq!(contact["stage"], "none");
    let contact = contact_json_current_desktop(&fx, lost).await;
    assert_eq!(contact["businessName"], "Closed Gate Lodge");
    assert_eq!(contact["stage"], "no_thanks", "a lost lead: {contact}");
    let contact = contact_json_current_desktop(&fx, booked).await;
    assert_eq!(contact["businessName"], "Jacaranda Guesthouse");
    assert_eq!(contact["stage"], "call_booked", "a booked call: {contact}");
    let contact = contact_json_current_desktop(&fx, unlinked).await;
    assert!(contact.get("businessName").is_none(), "{contact}");
    assert_eq!(contact["stage"], "none");

    // The list and the counts, in one answer.
    let page = crate::api::whatsapp::contacts_page_view(
        &fx.state,
        fx.community(),
        200,
        None,
        true,
        Utc::now(),
        crate::whatsapp::desk::StageSupport::CURRENT,
    )
    .await
    .expect("contacts page");
    let listed: HashMap<String, (Value, Value)> = page["contacts"]
        .as_array()
        .expect("contacts")
        .iter()
        .map(|row| {
            (
                row["waId"].as_str().expect("waId").to_owned(),
                (row["businessName"].clone(), row["stage"].clone()),
            )
        })
        .collect();
    assert_eq!(listed.len(), 4);
    assert_eq!(listed[open], (json!("Plane Tree Hotel"), json!("none")));
    assert_eq!(
        listed[lost],
        (json!("Closed Gate Lodge"), json!("no_thanks"))
    );
    assert_eq!(
        listed[booked],
        (json!("Jacaranda Guesthouse"), json!("call_booked"))
    );
    assert_eq!(listed[unlinked], (Value::Null, json!("none")));
    assert_eq!(page["totalContacts"], 4);
    assert_eq!(page["stageCounts"]["none"], 2);
    assert_eq!(page["stageCounts"]["no_thanks"], 1);
    assert_eq!(page["stageCounts"]["call_booked"], 1);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn contact_pages_and_stage_counts_cover_every_contact_not_one_capped_page() {
    // GUARD: the desktop used to ask for one page of 200 and count its stages, so a community
    // with 429 contacts read 62 Contacted instead of 174. Paging must reach every contact
    // exactly once, and the counts must come from all of them whatever the page size.
    const TOTAL: usize = 450;
    let fx = fixture().await;
    for i in 0..TOTAL {
        let wa = format!("2782{i:07}");
        match i % 5 {
            // Never messaged.
            0 => {
                fx.state
                    .db
                    .whatsapp_ensure_contact(fx.community(), &wa, None)
                    .await
                    .expect("contact");
            }
            // Opener delivered.
            1 => seed_opener(&fx, &wa, &format!("wamid.PAGE-{i}"), "delivered", None).await,
            // Opener failed for a reason other than "not on WhatsApp".
            2 => {
                seed_opener(
                    &fx,
                    &wa,
                    &format!("wamid.PAGE-{i}"),
                    "failed",
                    Some("131049"),
                )
                .await
            }
            // Opener failed because the number is not on WhatsApp.
            3 => {
                seed_opener(
                    &fx,
                    &wa,
                    &format!("wamid.PAGE-{i}"),
                    "failed",
                    Some("131026"),
                )
                .await
            }
            // They wrote first.
            _ => {
                fx.state
                    .db
                    .whatsapp_ensure_contact(fx.community(), &wa, None)
                    .await
                    .expect("contact");
                fx.state
                    .db
                    .whatsapp_touch_inbound(
                        fx.community(),
                        &wa,
                        base() + Duration::hours((i / 50) as i64),
                    )
                    .await
                    .expect("inbound");
            }
        }
    }
    // Fifty contacts share each creation time, so the `wa_id` tie-break decides their order.
    sqlx::query(
        "UPDATE whatsapp_contacts \
         SET created_at = $2::timestamptz + (substr(wa_id, 5)::bigint / 50) * interval '1 hour' \
         WHERE community_id = $1",
    )
    .bind(fx.community().as_uuid())
    .bind(base())
    .execute(&fx.pool)
    .await
    .expect("share creation times");
    let now = Utc::now();

    // A cursor this relay did not issue is refused, never read as the first page.
    let refused = crate::api::whatsapp::contacts_page_view(
        &fx.state,
        fx.community(),
        200,
        Some("not-a-cursor"),
        false,
        now,
        crate::whatsapp::desk::StageSupport::CURRENT,
    )
    .await
    .expect_err("a malformed cursor is a 400");
    assert_eq!(refused.0, StatusCode::BAD_REQUEST);

    // (a) Paging through `nextCursor` returns every contact exactly once, in list order.
    let mut seen: Vec<String> = Vec::new();
    let mut listed_stages: HashMap<String, u64> = HashMap::new();
    let mut listed_failed_not_contacted = 0u64;
    let mut before: Option<String> = None;
    let mut pages = 0;
    loop {
        let page = crate::api::whatsapp::contacts_page_view(
            &fx.state,
            fx.community(),
            200,
            before.as_deref(),
            false,
            now,
            crate::whatsapp::desk::StageSupport::CURRENT,
        )
        .await
        .expect("contacts page");
        assert!(
            page.get("stageCounts").is_none(),
            "counts are opt in: {page}"
        );
        for contact in page["contacts"].as_array().expect("contacts") {
            seen.push(contact["waId"].as_str().expect("waId").to_owned());
            let stage = contact["stage"].as_str().expect("stage").to_owned();
            if stage == "none" && contact["lastOutboundState"] == "failed" {
                listed_failed_not_contacted += 1;
            }
            *listed_stages.entry(stage).or_insert(0) += 1;
        }
        pages += 1;
        assert!(pages <= 3, "450 contacts fit three pages of 200");
        match page["nextCursor"].as_str() {
            Some(cursor) => before = Some(cursor.to_owned()),
            None => break,
        }
    }
    assert_eq!(pages, 3);
    assert_eq!(seen.len(), TOTAL);
    assert_eq!(
        seen.iter().collect::<std::collections::HashSet<_>>().len(),
        TOTAL,
        "no contact appears on two pages"
    );
    let expected_order: Vec<String> = sqlx::query_scalar(
        "SELECT wa_id FROM whatsapp_contacts WHERE community_id = $1 \
         ORDER BY GREATEST(last_inbound_at, last_outbound_at, created_at) DESC, wa_id DESC",
    )
    .bind(fx.community().as_uuid())
    .fetch_all(&fx.pool)
    .await
    .expect("expected order");
    assert_eq!(seen, expected_order);

    // (b) Counts cover all 450 contacts however small the page, and equal the full list.
    let counted = crate::api::whatsapp::contacts_page_view(
        &fx.state,
        fx.community(),
        1,
        None,
        true,
        now,
        crate::whatsapp::desk::StageSupport::CURRENT,
    )
    .await
    .expect("counted contacts");
    assert_eq!(counted["contacts"].as_array().map(Vec::len), Some(1));
    assert!(counted["nextCursor"].is_string());
    assert_eq!(counted["totalContacts"], TOTAL);
    assert_eq!(counted["countsTruncated"], false);
    let stage_counts = counted["stageCounts"].as_object().expect("stageCounts");
    let from_counts: HashMap<String, u64> = stage_counts
        .iter()
        .map(|(stage, n)| (stage.clone(), n.as_u64().expect("count")))
        .collect();
    assert_eq!(from_counts.values().sum::<u64>(), TOTAL as u64);
    assert_eq!(from_counts, listed_stages);
    assert_eq!(
        counted["failedNotContacted"].as_u64(),
        Some(listed_failed_not_contacted)
    );
    assert_eq!(listed_failed_not_contacted, (TOTAL / 5) as u64);
    for stage in ["contacted", "replied", "not_on_whatsapp"] {
        assert_eq!(from_counts[stage], (TOTAL / 5) as u64, "{stage}");
    }

    // A legacy caller (no queued capability) gets the same totals.
    let legacy = crate::api::whatsapp::contacts_page_view(
        &fx.state,
        fx.community(),
        1,
        None,
        true,
        now,
        crate::whatsapp::desk::StageSupport::LEGACY,
    )
    .await
    .expect("legacy counts");
    assert_eq!(legacy["totalContacts"], TOTAL);

    // The bound: chunk edges do not change the numbers, and a cap below the community size
    // counts exactly that many and says the numbers are a floor.
    let chunked = super::desk::stage_counts_bounded(
        &fx.state,
        fx.community(),
        super::desk::StageSupport::CURRENT,
        450,
        100,
    )
    .await
    .expect("chunked counts");
    assert_eq!(chunked.total, TOTAL as u64);
    assert!(
        !chunked.truncated,
        "a cap equal to the size is not a truncation"
    );
    let expected_by_stage: std::collections::BTreeMap<String, u64> =
        from_counts.iter().map(|(k, v)| (k.clone(), *v)).collect();
    assert_eq!(chunked.by_stage, expected_by_stage);
    let capped = super::desk::stage_counts_bounded(
        &fx.state,
        fx.community(),
        super::desk::StageSupport::CURRENT,
        300,
        100,
    )
    .await
    .expect("capped counts");
    assert_eq!(capped.total, 300);
    assert!(capped.truncated);
}

/// Give `keys` a profile name, as their profile event would.
async fn name_user(fx: &Fixture, keys: &Keys, name: &str) {
    sqlx::query(
        "INSERT INTO users (community_id, pubkey, display_name) VALUES ($1, $2, $3) \
         ON CONFLICT (community_id, pubkey) DO UPDATE SET display_name = EXCLUDED.display_name",
    )
    .bind(fx.community().as_uuid())
    .bind(keys.public_key().to_bytes().to_vec())
    .bind(name)
    .execute(&fx.pool)
    .await
    .expect("name the user");
}

/// The "a call was given to you" notices in the Outreach channel, oldest first.
async fn call_notices(fx: &Fixture) -> Vec<(String, Value)> {
    let channel = fx.outreach_channel().await;
    sqlx::query_as::<_, (String, Value)>(
        "SELECT content, tags FROM events \
         WHERE community_id = $1 AND channel_id = $2 AND kind = 9 \
           AND tags @> jsonb_build_array(jsonb_build_array('wa-notice', 'call_assigned')) \
         ORDER BY created_at, id",
    )
    .bind(fx.community().as_uuid())
    .bind(channel)
    .fetch_all(&fx.pool)
    .await
    .expect("call notices")
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_lead_ready_to_call_carries_its_brief_and_goes_only_to_a_person() {
    // GUARD: three seams of "Ready to call".
    // 1. `find_call_closer` in `handle_contact_update`: a call goes to a person who can open
    //    Outreach. Without it the agent and the plain member below are accepted.
    // 2. The single `whatsapp_set_contact_desk` write: a refused brief moves no stage.
    // 3. `StageSupport` in the contact views: an app that did not ask for `ready_to_call`
    //    reads `wants_call`, in the contact and in the counts.
    let fx = fixture().await;
    let wa = "27821230401";
    seed_opener(&fx, wa, "wamid.OUT-RTC-1", "delivered", None).await;
    let channel = fx.outreach_channel().await;
    let owner_hex = fx.owner.public_key().to_hex();
    let owner_bytes = fx.owner.public_key().to_bytes();
    name_user(&fx, &fx.owner, "Basheer").await;

    let closer = Keys::generate();
    let closer_hex = closer.public_key().to_hex();
    fx.state
        .db
        .add_relay_member(fx.community(), &closer_hex, "admin", Some(&owner_hex))
        .await
        .expect("admin");
    name_user(&fx, &closer, "Zaina").await;
    let outreach = Keys::generate();
    let outreach_hex = outreach.public_key().to_hex();
    fx.state
        .db
        .add_member(
            fx.community(),
            channel,
            &outreach.public_key().to_bytes(),
            MemberRole::Member,
            Some(&owner_bytes),
        )
        .await
        .expect("outreach member");
    // An agent of the owner that also sits in the Outreach channel, a plain member and a
    // stranger: none of them is a person who can be given a call.
    let scout = Keys::generate();
    own_agent(&fx, &scout, &fx.owner).await;
    fx.state
        .db
        .add_member(
            fx.community(),
            channel,
            &scout.public_key().to_bytes(),
            MemberRole::Member,
            Some(&owner_bytes),
        )
        .await
        .expect("agent in the channel");
    let plain = Keys::generate();
    fx.state
        .db
        .add_relay_member(
            fx.community(),
            &plain.public_key().to_hex(),
            "member",
            Some(&owner_hex),
        )
        .await
        .expect("plain member");
    let stranger = Keys::generate();

    let closers = fx
        .state
        .db
        .whatsapp_list_call_closers(fx.community(), Some(channel), 200)
        .await
        .expect("closers");
    let listed: Vec<(&str, &str)> = closers
        .iter()
        .map(|closer| (closer.pubkey.as_str(), closer.role.as_str()))
        .collect();
    assert_eq!(
        listed,
        vec![
            (owner_hex.as_str(), "owner"),
            (closer_hex.as_str(), "admin"),
            (outreach_hex.as_str(), "member"),
        ],
        "owner, admin and Outreach member; never the agent or the plain member"
    );
    assert_eq!(closers[1].display_name.as_deref(), Some("Zaina"));

    // The owner prepares the call: name, stage, link, note and person in one command.
    let done = fx
        .command(
            &fx.owner,
            KIND_WHATSAPP_CONTACT_UPDATE,
            update(
                wa,
                json!({
                    "stage": "ready_to_call",
                    "label": "Acme Furniture",
                    "callBrief": {
                        "link": " https://preview.signalstory.example/acme ",
                        "note": "Site preview is ready.\r\nThey want the booking page first.",
                        "assignee": closer_hex,
                    },
                }),
            ),
        )
        .await
        .expect("ready to call");
    for part in [
        "stage ready_to_call",
        "call link set",
        "call note set",
        "call given to Zaina",
        "they were told in Outreach",
    ] {
        assert!(done.message.contains(part), "{part}: {}", done.message);
    }
    let view = contact_json_current_desktop(&fx, wa).await;
    assert_eq!(view["stage"], "ready_to_call");
    assert_eq!(view["stageSetBy"], owner_hex);
    assert_eq!(
        view["callBrief"]["link"],
        "https://preview.signalstory.example/acme"
    );
    assert_eq!(
        view["callBrief"]["note"],
        "Site preview is ready.\nThey want the booking page first."
    );
    assert_eq!(view["callBrief"]["assigneePubkey"], closer_hex);
    assert_eq!(view["callBrief"]["updatedBy"], owner_hex);

    // An app that did not ask for the new stage still shows the lead, as "Wants a call".
    let older = contact_json(&fx, wa).await;
    assert_eq!(older["stage"], "wants_call");
    assert_eq!(older["callBrief"]["assigneePubkey"], closer_hex);
    let current_counts = crate::api::whatsapp::contacts_page_view(
        &fx.state,
        fx.community(),
        50,
        None,
        true,
        Utc::now(),
        super::desk::StageSupport::CURRENT,
    )
    .await
    .expect("current counts");
    assert_eq!(current_counts["stageCounts"]["ready_to_call"], 1);
    assert!(current_counts["stageCounts"].get("wants_call").is_none());
    let older_counts = crate::api::whatsapp::contacts_page_view(
        &fx.state,
        fx.community(),
        50,
        None,
        true,
        Utc::now(),
        super::desk::StageSupport::LEGACY,
    )
    .await
    .expect("older counts");
    assert_eq!(older_counts["stageCounts"]["wants_call"], 1);
    assert!(older_counts["stageCounts"].get("ready_to_call").is_none());

    // She is told once, by a notice that mentions her and carries the brief.
    let notices = call_notices(&fx).await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    let (text, tags) = &notices[0];
    assert_eq!(
        text,
        "Ready to call: Acme Furniture (+27821230401). Basheer gave you this call.\n\
         Link: https://preview.signalstory.example/acme\n\
         Brief: Site preview is ready.\nThey want the booking page first."
    );
    let has_tag = |name: &str, value: &str| {
        tags.as_array()
            .expect("tags")
            .iter()
            .any(|tag| tag == &json!([name, value]))
    };
    assert!(has_tag("p", &closer_hex), "{tags}");
    assert!(has_tag("wa-call", wa), "{tags}");
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log \
         WHERE community_id = $1 AND action = 'whatsapp_contact_updated' \
           AND detail->'call_brief'->>'assignee' = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(&closer_hex)
    .fetch_one(&fx.pool)
    .await
    .expect("audit rows");
    assert_eq!(
        audited, 1,
        "the assignment is audited with who got the call"
    );

    // A call never goes to an agent, a plain member or a stranger, and a refused brief moves
    // nothing: the stage asked for in the same command is not stored either.
    for (who, key) in [
        ("agent", scout.public_key().to_hex()),
        ("plain member", plain.public_key().to_hex()),
        ("stranger", stranger.public_key().to_hex()),
    ] {
        let refusal = rejection(
            fx.command(
                &fx.owner,
                KIND_WHATSAPP_CONTACT_UPDATE,
                update(
                    wa,
                    json!({"stage": "call_booked", "callBrief": {"assignee": key}}),
                ),
            )
            .await,
        );
        assert!(
            refusal.contains("An agent cannot be given a call"),
            "{who}: {refusal}"
        );
    }
    for (bad, want) in [
        (json!({"link": "preview.example/acme"}), "full web address"),
        (json!({"link": "javascript:alert(1)"}), "full web address"),
        (
            json!({"link": "https://preview.example/a b"}),
            "full web address",
        ),
        (json!({"link": "  "}), "link is empty"),
        (json!({"note": "   "}), "note is empty"),
        (json!({"note": "x".repeat(2001)}), "longer than 2000"),
        (json!({"assignee": "abc"}), "64 character hex pubkey"),
        (json!({}), "callBrief is empty"),
    ] {
        let refusal = rejection(
            fx.command(
                &fx.owner,
                KIND_WHATSAPP_CONTACT_UPDATE,
                update(wa, json!({"stage": "call_booked", "callBrief": bad})),
            )
            .await,
        );
        assert!(refusal.contains(want), "{want}: {refusal}");
    }
    let view = contact_json_current_desktop(&fx, wa).await;
    assert_eq!(
        view["stage"], "ready_to_call",
        "a refused brief moves no stage"
    );
    assert_eq!(view["callBrief"]["assigneePubkey"], closer_hex);
    assert_eq!(call_notices(&fx).await.len(), 1);

    // The brief is changed later on its own: the link goes, the rest stays, nobody is told
    // again.
    fx.command(
        &closer,
        KIND_WHATSAPP_CONTACT_UPDATE,
        update(wa, json!({"callBrief": {"link": null}})),
    )
    .await
    .expect("the closer edits the brief");
    let view = contact_json_current_desktop(&fx, wa).await;
    assert_eq!(view["stage"], "ready_to_call");
    assert_eq!(view["callBrief"]["link"], Value::Null);
    assert_eq!(
        view["callBrief"]["note"],
        "Site preview is ready.\nThey want the booking page first."
    );
    assert_eq!(view["callBrief"]["assigneePubkey"], closer_hex);
    assert_eq!(view["callBrief"]["updatedBy"], closer_hex);
    assert_eq!(call_notices(&fx).await.len(), 1);

    // A second lead: the call is given first and the lead becomes ready later. Each moment
    // tells her once.
    let second = "27821230402";
    seed_opener(&fx, second, "wamid.OUT-RTC-2", "delivered", None).await;
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_CONTACT_UPDATE,
        update(second, json!({"callBrief": {"assignee": closer_hex}})),
    )
    .await
    .expect("give the call");
    // Notices posted within one second have no order among themselves: find them by text.
    let told = |notices: &[(String, Value)], wanted: &str| {
        notices.iter().filter(|(text, _)| text == wanted).count()
    };
    let notices = call_notices(&fx).await;
    assert_eq!(notices.len(), 2, "{notices:?}");
    assert_eq!(
        told(
            &notices,
            "Lead given to you: +27821230402. Basheer gave you this call."
        ),
        1,
        "{notices:?}"
    );
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_CONTACT_UPDATE,
        update(second, json!({"stage": "ready_to_call"})),
    )
    .await
    .expect("ready");
    let notices = call_notices(&fx).await;
    assert_eq!(notices.len(), 3, "{notices:?}");
    assert_eq!(
        told(
            &notices,
            "Ready to call: +27821230402. Basheer gave you this call."
        ),
        1,
        "{notices:?}"
    );

    // Nobody is told about their own change.
    let third = "27821230403";
    seed_opener(&fx, third, "wamid.OUT-RTC-3", "delivered", None).await;
    let own = fx
        .command(
            &closer,
            KIND_WHATSAPP_CONTACT_UPDATE,
            update(
                third,
                json!({"stage": "ready_to_call", "callBrief": {"assignee": closer_hex}}),
            ),
        )
        .await
        .expect("she takes a lead herself");
    assert!(!own.message.contains("told"), "{}", own.message);
    assert_eq!(call_notices(&fx).await.len(), 3);

    // The lead moves on the way it always did, and keeps its brief.
    fx.command(
        &closer,
        KIND_WHATSAPP_CONTACT_UPDATE,
        update(wa, json!({"stage": "call_booked"})),
    )
    .await
    .expect("call booked");
    let view = contact_json_current_desktop(&fx, wa).await;
    assert_eq!(view["stage"], "call_booked");
    assert_eq!(view["callBrief"]["assigneePubkey"], closer_hex);
    // Clearing the person leaves the note, and the brief is gone once nothing is left.
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_CONTACT_UPDATE,
        update(wa, json!({"callBrief": {"assignee": null, "note": null}})),
    )
    .await
    .expect("clear the brief");
    assert_eq!(
        contact_json_current_desktop(&fx, wa).await["callBrief"],
        Value::Null
    );
}

async fn batch_row_for(
    fx: &Fixture,
    batch_id: Uuid,
    wa_id: &str,
) -> buzz_db::whatsapp::WhatsappMessage {
    batch_rows(fx, batch_id)
        .await
        .into_iter()
        .find(|row| row.wa_id == wa_id)
        .expect("the batch has a row for this number")
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn waiting_messages_leave_the_queue_by_industry_and_are_never_sent() {
    let fx = fixture().await;
    let agent = Keys::generate();
    fx.state
        .db
        .add_member(
            fx.community(),
            fx.outreach_channel().await,
            &agent.public_key().to_bytes(),
            MemberRole::Member,
            Some(&fx.owner.public_key().to_bytes()),
        )
        .await
        .expect("agent joins Outreach");
    let outsider = Keys::generate();

    let leads = [
        (
            "27821230101",
            "Sofa Fix",
            "Furniture",
            "Furniture & Upholstery Repair Businesses",
        ),
        (
            "27821230102",
            "Couch Care",
            "Furniture",
            "Furniture & Upholstery Repair Businesses",
        ),
        (
            "27821230103",
            "Key Kings",
            "Repair & Personal Services",
            "Locksmith Businesses",
        ),
        (
            "27821230104",
            "Wash House",
            "Repair & Personal Services",
            "Laundry services",
        ),
        (
            "27821230105",
            "Talent Co",
            "Professional Services",
            "Recruitment Agencies",
        ),
    ];
    // GUARD: the lead lookup in `queue::load` must find a lead record that sits inside a
    // channel. That is where production stores every lead; a lookup limited to events outside
    // channels labels nothing, and the whole queue reads as "No lead record". The last lead
    // is stored outside channels, so both shapes are read.
    let lead_channel = fx.outreach_channel().await;
    let mut rows = Vec::new();
    for (index, (wa_id, name, industry, vertical)) in leads.into_iter().enumerate() {
        let phone = format!("+{wa_id}");
        let stored_in = (index < 4).then_some(lead_channel);
        let lead = seed_prospect_head_stored(
            &fx, stored_in, &phone, name, "active", None, industry, vertical,
        )
        .await;
        rows.push(json!({"to": phone, "leadId": lead, "params": ["Thabo"]}));
    }
    let batch_id = Uuid::new_v4();
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH,
        json!({
            "v": 1,
            "batchId": batch_id.to_string(),
            "template": "intro",
            "language": "en",
            "rows": rows,
        }),
    )
    .await
    .expect("the owner prepares the batch");
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH_DECISION,
        json!({"v": 1, "batchId": batch_id.to_string(), "decision": "approve"}),
    )
    .await
    .expect("the owner approves the batch");

    // The read behind `whatsapp queue`: every waiting message, grouped by its lead's industry.
    let waiting = super::queue::load(&fx.state, fx.community(), None)
        .await
        .expect("queue read");
    let view = super::queue::summary_view(&waiting);
    assert_eq!(view["queued"], 5);
    assert_eq!(view["groups"][0]["industry"], "Furniture");
    assert_eq!(view["groups"][0]["queued"], 2);
    let named: Vec<&str> = view["groups"]
        .as_array()
        .expect("groups")
        .iter()
        .filter_map(|group| group["vertical"].as_str())
        .collect();
    for vertical in [
        "Furniture & Upholstery Repair Businesses",
        "Locksmith Businesses",
        "Laundry services",
        "Recruitment Agencies",
    ] {
        assert!(named.contains(&vertical), "{vertical} missing in {named:?}");
    }
    assert!(
        waiting.iter().all(|row| row.labels.is_some()),
        "every waiting message carries the industry of its lead: {view}"
    );

    // GUARD: `can_send` in `handle_queue_removal`. A member outside Outreach cannot touch the
    // queue, not even to shrink it.
    let refused = rejection(
        fx.command(
            &outsider,
            KIND_WHATSAPP_BATCH_DECISION,
            json!({"v": 1, "decision": "remove_queued", "all": true}),
        )
        .await,
    );
    assert!(refused.starts_with("restricted:"), "{refused}");

    // GUARD: the unmatched-name refusal in `queue::plan`. "Locks" names nothing that waits, so
    // the whole command is refused instead of keeping furniture only.
    let mistyped = rejection(
        fx.command(
            &agent,
            KIND_WHATSAPP_BATCH_DECISION,
            json!({"v": 1, "decision": "remove_queued", "keep": ["Furniture", "Locks"]}),
        )
        .await,
    );
    assert!(
        mistyped.starts_with("invalid: no waiting message is in: Locks"),
        "{mistyped}"
    );
    assert!(
        batch_rows(&fx, batch_id)
            .await
            .iter()
            .all(|row| row.state == "ready"),
        "a refused command leaves every row waiting"
    );

    // The owner's agent keeps furniture (named by industry) and locksmiths (named by vertical,
    // in another letter case): laundry and recruitment leave the queue.
    let kept = fx
        .command(
            &agent,
            KIND_WHATSAPP_BATCH_DECISION,
            json!({
                "v": 1,
                "decision": "remove_queued",
                "keep": ["furniture", "LOCKSMITH businesses"],
            }),
        )
        .await
        .expect("the agent shrinks the queue");
    assert!(
        kept.message
            .starts_with("removed 2 waiting message(s); 3 stay queued"),
        "{}",
        kept.message
    );
    for gone in ["27821230104", "27821230105"] {
        let row = batch_row_for(&fx, batch_id, gone).await;
        assert_eq!(row.state, "skipped");
        assert_eq!(
            row.skip_reason.as_deref(),
            Some("removed from the queue by the Outreach team")
        );
        // GUARD: the state change in `whatsapp_remove_queued_rows`. The sender's final claim
        // reads only waiting rows, so a row that left the queue can never be sent.
        assert!(
            !fx.state
                .db
                .whatsapp_claim_message(
                    fx.community(),
                    row.id,
                    fx.connection_id().await,
                    Uuid::new_v4(),
                    base() + Duration::minutes(2),
                    base(),
                )
                .await
                .expect("claim result"),
            "a removed row is never claimed for sending"
        );
    }
    for stays in ["27821230101", "27821230102", "27821230103"] {
        assert_eq!(batch_row_for(&fx, batch_id, stays).await.state, "ready");
    }

    // The owner takes the locksmith out by name, inside this one batch.
    let remove_locksmiths = json!({
        "v": 1,
        "decision": "remove_queued",
        "batchId": batch_id.to_string(),
        "remove": ["Locksmith Businesses"],
    });
    let owner_removed = fx
        .command(
            &fx.owner,
            KIND_WHATSAPP_BATCH_DECISION,
            remove_locksmiths.clone(),
        )
        .await
        .expect("the owner shrinks the queue");
    assert_eq!(
        owner_removed.message,
        "removed 1 waiting message(s); 2 stay queued: Furniture & Upholstery Repair Businesses 2"
    );
    assert_eq!(
        batch_row_for(&fx, batch_id, "27821230103")
            .await
            .skip_reason
            .as_deref(),
        Some("removed from the queue by the owner or an admin")
    );

    // A repeat names an industry that no longer waits: refused, and furniture stays.
    let repeat = rejection(
        fx.command(&fx.owner, KIND_WHATSAPP_BATCH_DECISION, remove_locksmiths)
            .await,
    );
    assert!(
        repeat.starts_with("invalid: no waiting message is in: Locksmith Businesses"),
        "{repeat}"
    );

    // Whatever the sender does next, it only ever reaches the numbers that stayed.
    for _ in 0..3 {
        fx.run_sender(Utc::now()).await;
    }
    let sent_to: Vec<String> = fx
        .graph
        .sends
        .lock()
        .expect("sends")
        .iter()
        .map(|send| match send {
            SendRequest::Text { to, .. } | SendRequest::Template { to, .. } => to.clone(),
        })
        .collect();
    assert!(
        sent_to
            .iter()
            .all(|to| to == "27821230101" || to == "27821230102"),
        "only the furniture leads are ever sent: {sent_to:?}"
    );
}

// ── several numbers per company ───────────────────────────────────────────────

impl Fixture {
    /// Deliver a signed webhook body to ONE number's own URL.
    async fn deliver_to(&self, connection_id: Uuid, body: &str) -> StatusCode {
        let request = Request::builder()
            .method("POST")
            .uri(format!("/hooks/whatsapp/{connection_id}"))
            .header(header::HOST, &self.host)
            .header(
                "x-hub-signature-256",
                signature(APP_SECRET, body.as_bytes()),
            )
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .expect("webhook request");
        self.webhook_router()
            .oneshot(request)
            .await
            .expect("webhook response")
            .status()
    }

    /// The stored number with this Meta phone number id.
    async fn connection_for(&self, phone_number_id: &str) -> buzz_db::whatsapp::WhatsappConnection {
        self.state
            .db
            .whatsapp_get_connection_by_phone(self.community(), phone_number_id)
            .await
            .expect("connection lookup")
            .expect("the number is connected")
    }

    /// Meta phone number ids of the company's numbers, oldest first.
    async fn phone_ids(&self) -> Vec<String> {
        self.state
            .db
            .whatsapp_list_connections(self.community())
            .await
            .expect("connections")
            .into_iter()
            .map(|connection| connection.phone_number_id)
            .collect()
    }

    /// The number a contact talks to.
    async fn contact_number(&self, wa_id: &str) -> Option<Uuid> {
        self.state
            .db
            .whatsapp_get_contact(self.community(), wa_id)
            .await
            .expect("contact lookup")
            .expect("contact exists")
            .connection_id
    }

    /// The number that carried a message.
    async fn message_number(&self, message_id: Uuid) -> Option<Uuid> {
        self.state
            .db
            .whatsapp_message_connection(self.community(), message_id)
            .await
            .expect("message number lookup")
    }

    /// The owner releases an approved batch with Send now.
    async fn release(&self, batch_id: Uuid) {
        self.command(
            &self.owner,
            KIND_WHATSAPP_BATCH_DECISION,
            send_now(batch_id),
        )
        .await
        .expect("owner releases the batch");
    }

    async fn status(&self) -> Value {
        connect::status_view(&self.state, &self.tenant)
            .await
            .expect("status")
    }

    /// The owner pauses or resumes one number through the signed settings command.
    async fn pause_number(&self, connection_id: Uuid, paused: bool) {
        self.command(
            &self.owner,
            KIND_WHATSAPP_SETTINGS,
            json!({
                "v": 1,
                "numberPause": {"connectionId": connection_id.to_string(), "paused": paused},
            }),
        )
        .await
        .expect("number pause command");
    }
}

/// Add numbers of one WhatsApp account through the production add path, reusing the first
/// number's key and secret.
async fn add_numbers(fx: &Fixture, waba_id: &str, phone_ids: &[&str]) -> Value {
    let ids: Vec<String> = phone_ids.iter().map(|id| (*id).to_string()).collect();
    let input = numbers::validate_add_input(waba_id, &ids, None, None).expect("valid add input");
    numbers::add_numbers(&fx.state, &fx.tenant, &fx.owner.public_key(), input)
        .await
        .expect("numbers are added")
}

fn reading(quality: &str) -> PhoneInfo {
    PhoneInfo {
        display_phone_number: Some("+27 82 000 0000".into()),
        verified_name: Some("Horizon Labs".into()),
        quality_rating: Some(quality.into()),
        status: Some("CONNECTED".into()),
    }
}

/// An approved batch of one named template.
async fn approved_template_batch(fx: &Fixture, template: &str, numbers: &[&str]) -> Uuid {
    let batch_id = Uuid::new_v4();
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH,
        json!({
            "v": 1,
            "batchId": batch_id.to_string(),
            "template": template,
            "language": "en",
            "rows": numbers.iter().map(|n| json!({"to": n, "params": ["Thabo"]})).collect::<Vec<_>>(),
        }),
    )
    .await
    .expect("owner prepares a template batch");
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_BATCH_DECISION,
        json!({"v": 1, "batchId": batch_id.to_string(), "decision": "approve"}),
    )
    .await
    .expect("owner approves the template batch");
    batch_id
}

/// `(name, accounts)` of each listed template.
fn template_wabas(templates: &[buzz_db::whatsapp::WhatsappTemplate]) -> Vec<(String, Vec<String>)> {
    templates
        .iter()
        .map(|template| (template.name.clone(), template.waba_ids.clone()))
        .collect()
}

fn promo_template() -> RemoteTemplate {
    RemoteTemplate {
        name: "promo".into(),
        language: "en".into(),
        category: "MARKETING".into(),
        status: "APPROVED".into(),
        body: "Hello {{1}}, a promotion from Horizon.".into(),
        buttons: json!([]),
    }
}

/// What the strict status parsers of the desktops before several numbers need.
fn assert_old_desktops_accept(status: &Value) {
    let object = status.as_object().expect("the status is an object");
    assert!(object["connected"].is_boolean(), "{status}");
    assert!(
        object["connectionId"].is_null() || object["connectionId"].is_string(),
        "{status}"
    );
    for key in ["dailyNewChatCap", "newChatsSentToday", "accountRetryCount"] {
        assert!(object[key].as_i64().is_some(), "{key}: {status}");
    }
    assert!(object["sendingPaused"].is_boolean(), "{status}");
    assert!(object["ownerPaused"].is_boolean(), "{status}");
    assert!(
        object["pauseReason"].is_null() || object["pauseReason"].is_string(),
        "{status}"
    );
    // Their quality parser throws on anything but these four.
    assert!(
        object["quality"].is_null()
            || matches!(object["quality"].as_str(), Some("GREEN" | "YELLOW" | "RED")),
        "quality: {}",
        object["quality"]
    );
    for key in [
        "displayPhoneNumber",
        "verifiedName",
        "phoneStatus",
        "outreachChannelId",
        "templatesSyncedAt",
        "webhookUrl",
    ] {
        assert!(
            object[key].is_null() || object[key].is_string(),
            "{key}: {status}"
        );
    }
    assert!(object["templates"].is_array(), "{status}");
    for issue in object["issues"].as_array().expect("issues are an array") {
        for key in ["code", "message", "at"] {
            assert!(issue[key].is_string(), "issue {key}: {issue}");
        }
    }
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_second_and_third_number_join_a_company_that_has_one() {
    // GUARD: `whatsapp_insert_connection` no longer fences one number per company, and
    // `numbers::add_numbers` wires each number to its own URL.
    let fx = fixture().await;
    let first = fx.connection_for(PHONE_ID).await;
    fx.graph.set_phone(PHONE_ID_2, "+27 65 074 5377", "GREEN");
    fx.graph.set_phone(PHONE_ID_3, "+27 64 545 8994", "GREEN");
    let subscribed_before = fx.graph.subscribed.lock().expect("subscribed").len();

    let added = add_numbers(&fx, WABA_ID, &[PHONE_ID_2, PHONE_ID_3]).await;
    let results = added["results"].as_array().expect("results");
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(|result| result["ok"] == json!(true)));
    assert_eq!(fx.phone_ids().await, vec![PHONE_ID, PHONE_ID_2, PHONE_ID_3]);

    // Each number has its own URL and its own sealed copy of the key and secret.
    let second = fx.connection_for(PHONE_ID_2).await;
    let third = fx.connection_for(PHONE_ID_3).await;
    assert_eq!(results[0]["connectionId"], json!(second.id.to_string()));
    assert_ne!(first.id, second.id);
    let overrides = fx.graph.overrides.lock().expect("overrides").clone();
    for connection in [&first, &second, &third] {
        let expected = format!("/hooks/whatsapp/{}", connection.id);
        assert!(
            overrides.iter().any(
                |(phone, uri)| *phone == connection.phone_number_id && uri.ends_with(&expected)
            ),
            "{} has its own webhook URL: {overrides:?}",
            connection.phone_number_id
        );
    }
    let kek = &KEK;
    let (token, secret) = connect::open_secrets(kek, *fx.community().as_uuid(), &third)
        .expect("the new number's secrets open under its own id");
    assert_eq!((token.as_str(), secret.as_str()), (TOKEN, APP_SECRET));
    assert_ne!(
        first.sealed_token, third.sealed_token,
        "each number is sealed on its own"
    );
    assert_eq!(
        fx.graph.subscribed.lock().expect("subscribed").len(),
        subscribed_before + 1,
        "the app is subscribed once per account in an add, not once per number"
    );
    assert_eq!(
        fx.state
            .db
            .whatsapp_get_connection(fx.community())
            .await
            .expect("oldest number")
            .expect("connected")
            .id,
        first.id
    );

    // The first number keeps working.
    let batch_id = approved_batch(&fx, &["+27820003501"]).await;
    fx.release(batch_id).await;
    fx.run_sender(night()).await;
    assert_eq!(fx.graph.send_phone_ids(), vec![PHONE_ID.to_string()]);

    // A number that is already in the company is refused cleanly and nothing else changes.
    let again = add_numbers(&fx, WABA_ID, &[PHONE_ID_2]).await;
    assert_eq!(again["results"][0]["ok"], json!(false));
    assert_eq!(
        again["results"][0]["code"],
        json!("whatsapp_number_already_connected")
    );
    assert_eq!(fx.phone_ids().await.len(), 3);
    // The first number can no longer be connected a second time either.
    let input = connect::validate_input(TOKEN, PHONE_ID, WABA_ID, APP_SECRET).expect("input");
    let error = connect::connect(&fx.state, &fx.tenant, &fx.owner.public_key(), input)
        .await
        .expect_err("a company with numbers cannot connect its first number again");
    assert_eq!(error.code(), "whatsapp_already_connected");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn rows_without_a_number_go_to_the_least_used_sending_number_and_record_it() {
    // GUARD: `sender::choose_number` and the number recorded by `whatsapp_claim_message`.
    let fx = fixture().await;
    add_numbers(&fx, WABA_ID, &[PHONE_ID_2, PHONE_ID_3]).await;
    let batch_id = approved_batch(&fx, &["+27820003001", "+27820003002", "+27820003003"]).await;
    fx.release(batch_id).await;
    fx.run_sender(night()).await;

    assert_eq!(
        fx.graph.send_phone_ids(),
        vec![
            PHONE_ID.to_string(),
            PHONE_ID_2.to_string(),
            PHONE_ID_3.to_string()
        ],
        "each number carries one new chat, the oldest first on a tie"
    );
    let ids = [
        fx.connection_for(PHONE_ID).await.id,
        fx.connection_for(PHONE_ID_2).await.id,
        fx.connection_for(PHONE_ID_3).await.id,
    ];
    for (row, expected) in batch_rows(&fx, batch_id).await.iter().zip(ids) {
        assert_eq!(
            fx.message_number(row.id).await,
            Some(expected),
            "the claim records the number on the message"
        );
        assert_eq!(
            fx.contact_number(&row.wa_id).await,
            Some(expected),
            "and on the contact, in the same step"
        );
    }
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_contact_with_a_number_is_served_only_by_it_and_waits_while_it_is_paused() {
    // GUARD: the pinned branch of `sender::choose_number`, the paused-number filter of
    // `whatsapp_list_sendable` and the number checks of `whatsapp_claim_message`.
    let fx = fixture().await;
    add_numbers(&fx, WABA_ID, &[PHONE_ID_2]).await;
    let first = fx.connection_for(PHONE_ID).await;
    let second = fx.connection_for(PHONE_ID_2).await;
    let wa = "27820003101";
    assert_eq!(
        fx.deliver_to(
            second.id,
            &inbound_on(PHONE_ID_2, wa, "wamid.IN3101", "hello")
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(fx.contact_number(wa).await, Some(second.id));

    fx.pause_number(second.id, true).await;
    let status = fx.status().await;
    assert_eq!(
        status["sendingPaused"],
        json!(false),
        "one paused number does not pause the company"
    );
    assert_eq!(status["numbers"][1]["sending"], json!(false));
    assert_eq!(status["numbers"][1]["pauseReason"], json!("owner"));

    // The owner's reply is accepted and waits for its own number.
    let queued = fx
        .command(
            &fx.owner,
            KIND_WHATSAPP_SEND_REQUEST,
            json!({
                "v": 1,
                "requestId": Uuid::new_v4().to_string(),
                "to": format!("+{wa}"),
                "text": "Hi Thabo",
            }),
        )
        .await
        .expect("the reply is accepted while its number is paused");
    let row_id = Uuid::parse_str(
        queued
            .message
            .strip_prefix("queued: ")
            .expect("queued message id"),
    )
    .expect("message id");
    fx.run_sender(Utc::now()).await;
    assert_eq!(fx.graph.send_count(), 0, "the reply waits for number 2");
    assert_eq!(
        fx.state
            .db
            .whatsapp_list_sendable(fx.community(), 25)
            .await
            .expect("sendable")
            .len(),
        0,
        "a row of a paused number is not offered to the sender"
    );

    // The final claim refuses the other number and the paused number.
    for number in [&first, &second] {
        assert!(
            !fx.state
                .db
                .whatsapp_claim_message(
                    fx.community(),
                    row_id,
                    number.id,
                    Uuid::new_v4(),
                    Utc::now() + Duration::minutes(2),
                    Utc::now(),
                )
                .await
                .expect("claim result"),
            "{} cannot claim the row of a contact pinned to number 2 while it is paused",
            number.phone_number_id
        );
    }

    // Another contact's row still leaves, from the number that can send.
    let batch_id = approved_batch(&fx, &["+27820003102"]).await;
    fx.release(batch_id).await;
    fx.run_sender(night()).await;
    assert_eq!(fx.graph.send_phone_ids(), vec![PHONE_ID.to_string()]);

    // Resumed, number 2 sends its own contact's reply and nobody else's.
    fx.pause_number(second.id, false).await;
    fx.run_sender(Utc::now()).await;
    assert_eq!(
        fx.graph.send_phone_ids(),
        vec![PHONE_ID.to_string(), PHONE_ID_2.to_string()]
    );
    assert_eq!(fx.message_number(row_id).await, Some(second.id));
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_paused_numbers_backlog_does_not_crowd_the_other_numbers_out_of_the_page() {
    // GUARD: the paused-number filter of `whatsapp_list_sendable`. Without it the oldest row
    // (number 2's) fills the page and the row of the sending number never reaches the sender.
    let fx = fixture().await;
    add_numbers(&fx, WABA_ID, &[PHONE_ID_2]).await;
    let first = fx.connection_for(PHONE_ID).await;
    let second = fx.connection_for(PHONE_ID_2).await;
    let paused_wa = "27820003201";
    let sending_wa = "27820003202";
    assert_eq!(
        fx.deliver_to(
            second.id,
            &inbound_on(PHONE_ID_2, paused_wa, "wamid.IN3201", "hi")
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        fx.deliver_to(
            first.id,
            &inbound_on(PHONE_ID, sending_wa, "wamid.IN3202", "hi")
        )
        .await,
        StatusCode::OK
    );
    for wa in [paused_wa, sending_wa] {
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_SEND_REQUEST,
            json!({
                "v": 1,
                "requestId": Uuid::new_v4().to_string(),
                "to": format!("+{wa}"),
                "text": "Hi",
            }),
        )
        .await
        .expect("reply accepted");
    }
    fx.pause_number(second.id, true).await;
    let page = fx
        .state
        .db
        .whatsapp_list_sendable(fx.community(), 1)
        .await
        .expect("sendable page");
    assert_eq!(page.len(), 1);
    assert_eq!(
        page[0].wa_id, sending_wa,
        "the one slot goes to the number that can send"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_pause_on_one_number_leaves_the_other_numbers_sending() {
    // GUARD: per number pauses (`whatsapp_set_number_quality_paused`, `mark_account_unhealthy_in`
    // and the token pause), per number issues, and the sender continuing past a refused number.
    let fx = fixture().await;
    add_numbers(&fx, WABA_ID, &[PHONE_ID_2, PHONE_ID_3]).await;
    let n1 = fx.connection_for(PHONE_ID).await;
    let n2 = fx.connection_for(PHONE_ID_2).await;
    let n3 = fx.connection_for(PHONE_ID_3).await;

    // 1. RED stops number 1 and only number 1.
    connect::apply_phone_info(&fx.state, &fx.tenant, n1.id, &reading("RED")).await;
    assert!(fx.connection_for(PHONE_ID).await.quality_paused);
    assert!(!fx.connection_for(PHONE_ID_2).await.is_paused());
    let status = fx.status().await;
    assert_eq!(
        status["sendingPaused"],
        json!(false),
        "two numbers still send"
    );
    assert_eq!(
        status["connectionId"],
        json!(n2.id.to_string()),
        "the singletons describe the first number that can send"
    );
    assert_eq!(status["numbers"][0]["sending"], json!(false));
    assert_eq!(status["numbers"][0]["pauseReason"], json!("quality"));
    assert_eq!(status["numbers"][1]["sending"], json!(true));
    assert_old_desktops_accept(&status);

    // 2. Number 2 reading GREEN cannot lift number 1's RED stop.
    connect::apply_phone_info(&fx.state, &fx.tenant, n2.id, &reading("GREEN")).await;
    assert!(
        fx.connection_for(PHONE_ID).await.quality_paused,
        "GUARD: another number's GREEN reading never clears this number's stop"
    );

    // 3. Number 2's YELLOW issue does not overwrite number 1's RED issue.
    connect::apply_phone_info(&fx.state, &fx.tenant, n2.id, &reading("YELLOW")).await;
    let issues = fx
        .state
        .db
        .whatsapp_ensure_settings(fx.community())
        .await
        .expect("settings")
        .issues;
    assert!(
        connect::has_number_issue(&issues, "quality_red", n1.id),
        "{issues}"
    );
    assert!(
        connect::has_number_issue(&issues, "quality_yellow", n2.id),
        "{issues}"
    );
    assert!(
        !connect::has_number_issue(&issues, "quality_red", n2.id),
        "{issues}"
    );
    connect::apply_phone_info(&fx.state, &fx.tenant, n2.id, &reading("GREEN")).await;

    // 4. A batch goes out only from the numbers that can send.
    let batch_id = approved_batch(&fx, &["+27820003301", "+27820003302"]).await;
    fx.release(batch_id).await;
    fx.run_sender(night()).await;
    assert_eq!(
        fx.graph.send_phone_ids(),
        vec![PHONE_ID_2.to_string(), PHONE_ID_3.to_string()],
        "number 1 is stopped, so its rows go from the other two"
    );

    // 5. Meta refuses number 2's account: number 2 stops, number 3 keeps sending in the
    // same pass.
    fx.graph.send_refusals.lock().expect("refusals").insert(
        PHONE_ID_2.to_string(),
        GraphError::Rejected {
            http_status: 400,
            code: Some(131_042),
            message: "Business eligibility payment issue".into(),
        },
    );
    let batch_id = approved_batch(&fx, &["+27820003303", "+27820003304"]).await;
    fx.release(batch_id).await;
    fx.run_sender(night()).await;
    assert_eq!(
        fx.graph.send_phone_ids(),
        vec![
            PHONE_ID_2.to_string(),
            PHONE_ID_3.to_string(),
            PHONE_ID_2.to_string(),
            PHONE_ID_3.to_string()
        ],
        "number 2 was refused and number 3 sent in the same pass"
    );
    assert!(fx.connection_for(PHONE_ID_2).await.meta_paused);
    assert!(!fx.connection_for(PHONE_ID_3).await.is_paused());
    assert!(fx.connection_for(PHONE_ID).await.quality_paused);
    let states: Vec<String> = batch_rows(&fx, batch_id)
        .await
        .into_iter()
        .map(|row| row.state)
        .collect();
    assert_eq!(states, vec!["failed", "sent"]);
    let status = fx.status().await;
    assert_eq!(status["sendingPaused"], json!(false));
    assert_eq!(
        status["numbers"][1]["pauseReason"],
        json!("payment"),
        "131042 is a payment problem: only that number reads payment"
    );
    assert_eq!(status["numbers"][0]["pauseReason"], json!("quality"));
    assert_eq!(status["numbers"][2]["pauseReason"], Value::Null);
    assert_eq!(
        status["sendHealth"]["connectionId"],
        json!(n2.id.to_string()),
        "the account notice names the number Meta refused"
    );

    // 6. An expired key stops number 3 only. Number 1 keeps reading RED at Meta.
    fx.graph.set_phone(PHONE_ID, "+27 61 534 0627", "RED");
    fx.graph
        .rejected_phones
        .lock()
        .expect("rejected phones")
        .insert(PHONE_ID_3.to_string());
    connect::refresh_phone_info(&fx.state, &fx.tenant)
        .await
        .expect("one refused key does not fail the refresh");
    assert!(fx.connection_for(PHONE_ID_3).await.token_paused);
    assert!(!fx.connection_for(PHONE_ID_2).await.token_paused);
    assert!(fx.connection_for(PHONE_ID).await.quality_paused);
    let issues = fx
        .state
        .db
        .whatsapp_ensure_settings(fx.community())
        .await
        .expect("settings")
        .issues;
    assert!(
        connect::has_number_issue(&issues, "token_expired", n3.id),
        "{issues}"
    );
    assert!(
        !connect::has_number_issue(&issues, "token_expired", n2.id),
        "{issues}"
    );
    let status = fx.status().await;
    assert_eq!(
        status["sendingPaused"],
        json!(true),
        "the company is paused only when no number can send"
    );
    assert_eq!(status["numbers"][2]["pauseReason"], json!("token"));
    assert_eq!(
        status["pauseReason"],
        json!("Quality rating is RED. Sending stopped.")
    );
    assert_old_desktops_accept(&status);

    // 7. Meta restored number 2's account: resuming lifts only that stop.
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SETTINGS,
        json!({"v": 1, "resumeAndRetry": true}),
    )
    .await
    .expect("the owner resumes after the payment fix");
    assert!(!fx.connection_for(PHONE_ID_2).await.meta_paused);
    assert!(fx.connection_for(PHONE_ID_3).await.token_paused);
    assert!(fx.connection_for(PHONE_ID).await.quality_paused);
    assert_eq!(fx.status().await["sendingPaused"], json!(false));
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn an_inbound_message_moves_the_contact_to_the_receiving_number_and_the_reply_leaves_from_it()
{
    // GUARD: the number written by `whatsapp_record_inbound_safety` and the message number set
    // in `inbound::handle_message`.
    let fx = fixture().await;
    add_numbers(&fx, WABA_ID, &[PHONE_ID_2]).await;
    let first = fx.connection_for(PHONE_ID).await;
    let second = fx.connection_for(PHONE_ID_2).await;
    let wa = "27820004001";
    let now = Utc::now().timestamp();

    assert_eq!(
        fx.deliver_to(
            first.id,
            &inbound_on_at(PHONE_ID, wa, "wamid.IN4001", "hello", now - 60)
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(fx.contact_number(wa).await, Some(first.id));
    let thread = fx.thread(wa).await;
    assert_eq!(
        fx.message_number(thread[0].id).await,
        Some(first.id),
        "the message records the number that received it"
    );

    // A later message on number 2 moves the contact there.
    assert_eq!(
        fx.deliver_to(
            second.id,
            &inbound_on_at(PHONE_ID_2, wa, "wamid.IN4002", "are you there", now)
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(fx.contact_number(wa).await, Some(second.id));

    // An older message redelivered on number 1 does not move it back.
    assert_eq!(
        fx.deliver_to(
            first.id,
            &inbound_on_at(PHONE_ID, wa, "wamid.IN4000", "first hello", now - 600)
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        fx.contact_number(wa).await,
        Some(second.id),
        "the latest inbound wins"
    );

    // The owner's reply leaves from number 2.
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SEND_REQUEST,
        json!({
            "v": 1,
            "requestId": Uuid::new_v4().to_string(),
            "to": format!("+{wa}"),
            "text": "Yes, I am here",
        }),
    )
    .await
    .expect("the reply is accepted");
    fx.run_sender(Utc::now()).await;
    assert_eq!(fx.graph.send_phone_ids(), vec![PHONE_ID_2.to_string()]);

    // The contact views name the number.
    let view =
        crate::api::whatsapp::thread_view(&fx.state, fx.community(), wa, 50, true, Utc::now())
            .await
            .expect("thread view");
    assert_eq!(view["contact"]["numberId"], json!(second.id.to_string()));
    assert_eq!(view["contact"]["fromNumber"], json!("+27 82 000 0000"));
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn templates_sync_per_account_and_a_template_only_leaves_from_a_number_whose_account_has_it()
{
    // GUARD: `whatsapp_replace_templates` scoped to one account, and the template rule of
    // `sender::choose_number`.
    let fx = fixture().await;
    fx.graph
        .waba_templates
        .lock()
        .expect("waba templates")
        .insert(WABA_ID_2.to_string(), vec![promo_template()]);
    add_numbers(&fx, WABA_ID_2, &[PHONE_ID_2]).await;

    let templates = fx
        .state
        .db
        .whatsapp_list_templates(fx.community())
        .await
        .expect("templates");
    assert_eq!(
        template_wabas(&templates),
        vec![
            ("intro".to_string(), vec![WABA_ID.to_string()]),
            ("promo".to_string(), vec![WABA_ID_2.to_string()]),
        ]
    );

    // A sync of every account wipes nobody's templates.
    connect::sync_templates(&fx.state, &fx.tenant)
        .await
        .expect("sync every account");
    let templates = fx
        .state
        .db
        .whatsapp_list_templates(fx.community())
        .await
        .expect("templates");
    assert_eq!(templates.len(), 2);

    // When account 2 lists nothing, only account 2's templates go.
    fx.graph
        .waba_templates
        .lock()
        .expect("waba templates")
        .insert(WABA_ID_2.to_string(), Vec::new());
    connect::sync_templates(&fx.state, &fx.tenant)
        .await
        .expect("sync again");
    let templates = fx
        .state
        .db
        .whatsapp_list_templates(fx.community())
        .await
        .expect("templates");
    assert_eq!(
        template_wabas(&templates),
        vec![("intro".to_string(), vec![WABA_ID.to_string()])],
        "GUARD: account 2's sync never deletes account 1's templates"
    );
    let status_templates = fx.status().await["templates"].clone();
    assert_eq!(status_templates[0]["wabaIds"], json!([WABA_ID]));

    fx.graph
        .waba_templates
        .lock()
        .expect("waba templates")
        .insert(WABA_ID_2.to_string(), vec![promo_template()]);
    connect::sync_templates(&fx.state, &fx.tenant)
        .await
        .expect("sync restores promo");

    // `intro` exists only on account 1, so both rows leave from number 1 even though number 2
    // has sent fewer chats.
    let intro = approved_batch(&fx, &["+27820003401", "+27820003402"]).await;
    fx.release(intro).await;
    fx.run_sender(night()).await;
    assert_eq!(
        fx.graph.send_phone_ids(),
        vec![PHONE_ID.to_string(), PHONE_ID.to_string()]
    );
    // `promo` exists only on account 2: it leaves from number 2 although number 1 is older.
    let promo = approved_template_batch(&fx, "promo", &["+27820003403"]).await;
    fx.release(promo).await;
    fx.run_sender(night()).await;
    assert_eq!(
        fx.graph.send_phone_ids().last().map(String::as_str),
        Some(PHONE_ID_2)
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn removing_one_number_deletes_only_that_row_and_a_failed_add_rolls_back_only_that_number() {
    // GUARD: `whatsapp_remove_connection` deletes one row, and `wire_number` rolls back only
    // the number that failed.
    let fx = fixture().await;
    add_numbers(&fx, WABA_ID, &[PHONE_ID_2]).await;
    let first = fx.connection_for(PHONE_ID).await;
    let second = fx.connection_for(PHONE_ID_2).await;

    // A failed add rolls back only the failed number: the first of two stays.
    fx.graph
        .refused_overrides
        .lock()
        .expect("refused overrides")
        .insert(PHONE_ID_3.to_string());
    let added = add_numbers(&fx, WABA_ID, &["1000004", PHONE_ID_3]).await;
    assert_eq!(added["results"][0]["ok"], json!(true));
    assert_eq!(added["results"][1]["ok"], json!(false));
    assert_eq!(
        fx.phone_ids().await,
        vec![
            PHONE_ID.to_string(),
            PHONE_ID_2.to_string(),
            "1000004".to_string()
        ],
        "the failed number left no row and the other numbers are untouched"
    );

    // A contact on each of the first two numbers.
    let on_first = "27820003601";
    let on_second = "27820003602";
    assert_eq!(
        fx.deliver_to(
            first.id,
            &inbound_on(PHONE_ID, on_first, "wamid.IN3601", "hi")
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        fx.deliver_to(
            second.id,
            &inbound_on(PHONE_ID_2, on_second, "wamid.IN3602", "hi")
        )
        .await,
        StatusCode::OK
    );
    let history = fx.thread(on_second).await;
    assert_eq!(history.len(), 1);

    numbers::remove_number(&fx.state, &fx.tenant, second.id)
        .await
        .expect("remove number 2");
    assert_eq!(
        fx.phone_ids().await,
        vec![PHONE_ID.to_string(), "1000004".to_string()],
        "only number 2's row is gone"
    );
    assert_eq!(
        *fx.graph.cleared_phones.lock().expect("cleared phones"),
        vec![PHONE_ID_2.to_string()],
        "only number 2's webhook override was cleared"
    );
    assert_eq!(
        fx.contact_number(on_second).await,
        None,
        "its contacts lose the number"
    );
    assert_eq!(fx.contact_number(on_first).await, Some(first.id));
    assert_eq!(
        fx.thread(on_second).await.len(),
        1,
        "the message history stays"
    );
    // Number 1 still receives.
    assert_eq!(
        fx.deliver_to(
            first.id,
            &inbound_on(PHONE_ID, on_first, "wamid.IN3603", "again")
        )
        .await,
        StatusCode::OK
    );
    // The removed number's URL is gone.
    assert_eq!(
        fx.deliver_to(
            second.id,
            &inbound_on(PHONE_ID_2, on_second, "wamid.IN3604", "x")
        )
        .await,
        StatusCode::NOT_FOUND
    );
    let missing = numbers::remove_number(&fx.state, &fx.tenant, second.id)
        .await
        .expect_err("a removed number cannot be removed again");
    assert_eq!(missing.code(), "whatsapp_number_not_found");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn the_status_lists_every_number_and_old_desktops_still_parse_it() {
    // GUARD: `connect::status_view` keeps its singletons meaning what they meant, never shows
    // UNKNOWN quality, and adds `numbers`.
    let fx = fixture().await;
    fx.graph.set_phone(PHONE_ID, "+27 61 534 0627", "GREEN");
    fx.graph.set_phone(PHONE_ID_2, "+27 65 074 5377", "YELLOW");
    fx.graph.set_phone(PHONE_ID_3, "+27 64 545 8994", "UNKNOWN");
    connect::refresh_phone_info(&fx.state, &fx.tenant)
        .await
        .expect("refresh the first number");
    add_numbers(&fx, WABA_ID, &[PHONE_ID_2, PHONE_ID_3]).await;
    let n1 = fx.connection_for(PHONE_ID).await;
    let n2 = fx.connection_for(PHONE_ID_2).await;

    let status = fx.status().await;
    assert_old_desktops_accept(&status);
    let numbers = status["numbers"].as_array().expect("numbers");
    assert_eq!(numbers.len(), 3);
    assert_eq!(
        numbers
            .iter()
            .map(|number| number["displayPhoneNumber"].as_str().expect("number"))
            .collect::<Vec<_>>(),
        vec!["+27 61 534 0627", "+27 65 074 5377", "+27 64 545 8994"],
        "oldest first"
    );
    for number in numbers {
        for key in [
            "connectionId",
            "displayPhoneNumber",
            "verifiedName",
            "wabaId",
            "quality",
            "phoneStatus",
            "sending",
            "pauseReason",
            "pauseDetail",
            "newChatsSentToday",
        ] {
            assert!(number.get(key).is_some(), "{key} is in {number}");
        }
        assert_eq!(number["wabaId"], json!(WABA_ID));
        assert_eq!(number["sending"], json!(true));
        assert!(number["pauseReason"].is_null() && number["pauseDetail"].is_null());
    }
    assert_eq!(numbers[1]["quality"], json!("YELLOW"));
    assert_eq!(
        numbers[2]["quality"],
        Value::Null,
        "an unrated number is null, never UNKNOWN"
    );
    assert_eq!(status["connectionId"], json!(n1.id.to_string()));
    assert_eq!(status["quality"], json!("GREEN"));
    assert_eq!(status["connected"], json!(true));
    assert_eq!(status["sendingPaused"], json!(false));
    assert_eq!(status["pauseReason"], Value::Null);

    // The singletons follow the first number that can send.
    fx.pause_number(n1.id, true).await;
    let status = fx.status().await;
    assert_eq!(status["connectionId"], json!(n2.id.to_string()));
    assert_eq!(status["quality"], json!("YELLOW"));
    assert_eq!(status["numbers"][0]["pauseReason"], json!("owner"));
    assert_eq!(status["numbers"][0]["pauseDetail"], json!("owner paused"));
    assert_eq!(status["sendingPaused"], json!(false));
    assert_old_desktops_accept(&status);

    // The company total counts every number's new chats.
    let batch_id = approved_batch(&fx, &["+27820003701", "+27820003702"]).await;
    fx.release(batch_id).await;
    fx.run_sender(Utc::now()).await;
    let status = fx.status().await;
    assert_eq!(status["newChatsSentToday"], json!(2));
    assert_eq!(status["numbers"][1]["newChatsSentToday"], json!(1));
    assert_eq!(status["numbers"][2]["newChatsSentToday"], json!(1));
    assert_eq!(status["numbers"][0]["newChatsSentToday"], json!(0));

    // Every number paused is a paused company, with a reason.
    for number in [PHONE_ID_2, PHONE_ID_3] {
        fx.pause_number(fx.connection_for(number).await.id, true)
            .await;
    }
    let status = fx.status().await;
    assert_eq!(status["sendingPaused"], json!(true));
    assert_eq!(status["pauseReason"], json!("owner paused"));
    assert_eq!(
        status["ownerPaused"],
        json!(false),
        "this is not the company wide pause"
    );
    assert_old_desktops_accept(&status);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn available_numbers_come_from_meta_with_ready_and_in_colony_marked() {
    // GUARD: `numbers::available_numbers` and `numbers::graph_error_for_waba`.
    let fx = fixture().await;
    let n1 = fx.connection_for(PHONE_ID).await;
    let listing = |id: &str, platform: &str, status: &str, quality: &str| RemotePhoneNumber {
        id: id.into(),
        display_phone_number: Some(format!("+27 {id}")),
        verified_name: Some("Horizon Systems".into()),
        quality_rating: Some(quality.into()),
        status: Some(status.into()),
        platform_type: Some(platform.into()),
    };
    fx.graph.waba_numbers.lock().expect("waba numbers").insert(
        WABA_ID.to_string(),
        Ok(vec![
            listing(PHONE_ID, "CLOUD_API", "CONNECTED", "RED"),
            listing("1000009", "CLOUD_API", "CONNECTED", "UNKNOWN"),
            listing("1000010", "NOT_APPLICABLE", "PENDING", "GREEN"),
        ]),
    );

    // No account named: every connected account, with the stored key.
    let input = numbers::validate_available_input(None, &[], None).expect("input");
    let all = numbers::available_numbers(&fx.state, &fx.tenant, input)
        .await
        .expect("available numbers");
    let accounts = all["accounts"].as_array().expect("accounts");
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0]["wabaId"], json!(WABA_ID));
    let listed = accounts[0]["numbers"].as_array().expect("numbers");
    assert_eq!(
        listed[0]["connectionId"],
        json!(n1.id.to_string()),
        "already in Colony"
    );
    assert_eq!(listed[0]["quality"], json!("RED"));
    assert_eq!(listed[0]["ready"], json!(true));
    assert_eq!(listed[1]["connectionId"], Value::Null);
    assert_eq!(listed[1]["ready"], json!(true));
    assert_eq!(listed[1]["quality"], Value::Null, "never UNKNOWN");
    assert_eq!(
        listed[2]["ready"],
        json!(false),
        "a number still on the phone app is not ready"
    );
    assert_eq!(
        fx.graph.listed.lock().expect("listed").clone(),
        vec![(WABA_ID.to_string(), TOKEN.to_string())]
    );

    // Another account with a key given in the request.
    let input = numbers::validate_available_input(Some(WABA_ID_2), &[], Some("EAAB-other-key"))
        .expect("input");
    let other = numbers::available_numbers(&fx.state, &fx.tenant, input)
        .await
        .expect("another account");
    assert_eq!(other["accounts"][0]["wabaId"], json!(WABA_ID_2));
    assert_eq!(
        fx.graph.listed.lock().expect("listed").last().cloned(),
        Some((WABA_ID_2.to_string(), "EAAB-other-key".to_string()))
    );

    // Without a key the stored key of an existing number is used.
    let input = numbers::validate_available_input(Some(WABA_ID_2), &[], None).expect("input");
    numbers::available_numbers(&fx.state, &fx.tenant, input)
        .await
        .expect("another account with the stored key");
    assert_eq!(
        fx.graph.listed.lock().expect("listed").last().cloned(),
        Some((WABA_ID_2.to_string(), TOKEN.to_string()))
    );

    // Meta refusing the account is its own plain error, not a key problem.
    fx.graph.waba_numbers.lock().expect("waba numbers").insert(
        "2000004".to_string(),
        Err(GraphError::Rejected {
            http_status: 400,
            code: Some(100),
            message: "Unsupported get request".into(),
        }),
    );
    let input = numbers::validate_available_input(Some("2000004"), &[], None).expect("input");
    let error = numbers::available_numbers(&fx.state, &fx.tenant, input)
        .await
        .expect_err("the account is not visible");
    assert_eq!(error.code(), "whatsapp_waba_not_visible");
    assert!(
        error.message().contains("system user"),
        "{}",
        error.message()
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_webhook_account_update_refreshes_every_number_of_that_account_only() {
    // GUARD: `inbound::process_payload` refreshes by account (`refresh_waba_phone_info`).
    let fx = fixture().await;
    add_numbers(&fx, WABA_ID, &[PHONE_ID_2]).await;
    add_numbers(&fx, WABA_ID_2, &[PHONE_ID_3]).await;
    fx.graph.set_phone(PHONE_ID, "+27 61 534 0627", "RED");
    fx.graph.set_phone(PHONE_ID_2, "+27 65 074 5377", "YELLOW");
    fx.graph.set_phone(PHONE_ID_3, "+27 64 545 8994", "RED");
    let first = fx.connection_for(PHONE_ID).await;

    let payload = json!({"object": "whatsapp_business_account", "entry": [{"id": WABA_ID,
        "changes": [{"field": "account_update", "value": {"event": "VERIFIED_ACCOUNT"}}]}]})
    .to_string();
    assert_eq!(fx.deliver_to(first.id, &payload).await, StatusCode::OK);

    let n1 = fx.connection_for(PHONE_ID).await;
    let n2 = fx.connection_for(PHONE_ID_2).await;
    let n3 = fx.connection_for(PHONE_ID_3).await;
    assert_eq!(n1.quality_rating, "RED");
    assert!(n1.quality_paused);
    assert_eq!(
        n2.quality_rating, "YELLOW",
        "the other number of the account is refreshed too"
    );
    assert_eq!(
        n3.quality_rating, "GREEN",
        "a number of another account is not read by this account's update"
    );
    assert!(!n3.quality_paused);
}

// ── addenda: real account layout, payment, health ─────────────────────────────

const WABA_ID_3: &str = "2000004";
const WABA_ID_4: &str = "2000005";

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_new_number_in_its_own_account_gets_the_templates_copied_and_can_send() {
    // GUARD (A): `numbers::copy_templates` copies the oldest number's templates into a new
    // account that has none. GUARD (B): `numbers[].templatesApproved`.
    let fx = fixture().await;
    fx.graph
        .waba_templates
        .lock()
        .expect("waba templates")
        .insert(WABA_ID_2.to_string(), Vec::new());

    let added = add_numbers(&fx, WABA_ID_2, &[PHONE_ID_2]).await;
    assert_eq!(added["results"][0]["ok"], json!(true));
    assert_eq!(added["results"][0]["templatesCopied"], json!(1));
    assert_eq!(added["results"][0]["templatesFailed"], json!(0));
    assert_eq!(
        *fx.graph.migrations.lock().expect("migrations"),
        vec![(WABA_ID_2.to_string(), WABA_ID.to_string(), 1)],
        "copied from the oldest number's account into the new one"
    );
    let templates = fx
        .state
        .db
        .whatsapp_list_templates(fx.community())
        .await
        .expect("templates");
    assert_eq!(templates.len(), 1);
    assert_eq!(
        templates[0].waba_ids,
        vec![WABA_ID.to_string(), WABA_ID_2.to_string()]
    );
    let status = fx.status().await;
    assert_eq!(status["numbers"][0]["templatesApproved"], json!(1));
    assert_eq!(status["numbers"][1]["templatesApproved"], json!(1));

    // The new number sends the copied template: two rows, one per number.
    let batch_id = approved_batch(&fx, &["+27820005001", "+27820005002"]).await;
    fx.release(batch_id).await;
    fx.run_sender(night()).await;
    assert_eq!(
        fx.graph.send_phone_ids(),
        vec![PHONE_ID.to_string(), PHONE_ID_2.to_string()]
    );

    // A copy that Meta refuses never fails the add; the number stays with no templates.
    *fx.graph.migrate_refusal.lock().expect("refusal") = Some(GraphError::Rejected {
        http_status: 400,
        code: Some(100),
        message: "cannot migrate".into(),
    });
    fx.graph
        .waba_templates
        .lock()
        .expect("waba templates")
        .insert(WABA_ID_3.to_string(), Vec::new());
    let added = add_numbers(&fx, WABA_ID_3, &[PHONE_ID_3]).await;
    assert_eq!(added["results"][0]["ok"], json!(true), "{added}");
    assert_eq!(added["results"][0]["templatesCopied"], json!(0));
    assert_eq!(added["results"][0]["templatesFailed"], json!(1));
    assert_eq!(fx.phone_ids().await.len(), 3);
    assert_eq!(
        fx.status().await["numbers"][2]["templatesApproved"],
        json!(0)
    );

    // An account that already has templates is left alone.
    let calls = fx.graph.migrations.lock().expect("migrations").len();
    fx.graph
        .waba_templates
        .lock()
        .expect("waba templates")
        .insert(WABA_ID_4.to_string(), vec![promo_template()]);
    let added = add_numbers(&fx, WABA_ID_4, &["1000004"]).await;
    assert_eq!(added["results"][0]["templatesCopied"], json!(0));
    assert_eq!(
        fx.graph.migrations.lock().expect("migrations").len(),
        calls,
        "no copy when the account already has templates"
    );
    // A number that failed reports zero copied and zero failed.
    let again = add_numbers(&fx, WABA_ID_4, &["1000004"]).await;
    assert_eq!(again["results"][0]["ok"], json!(false));
    assert_eq!(again["results"][0]["templatesCopied"], json!(0));
    assert_eq!(again["results"][0]["templatesFailed"], json!(0));
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_blocked_payment_method_pauses_only_that_number_and_clears_by_itself() {
    // GUARD (F): `connect::check_waba_health` on add and on refresh, `plan_health`, and the
    // health columns of the number. Other blocks read "meta"; limited does not pause.
    let fx = fixture().await;
    fx.graph.set_health(
        WABA_ID_2,
        "BLOCKED",
        &[(141006, "There is an error with the payment method.")],
    );
    add_numbers(&fx, WABA_ID_2, &[PHONE_ID_2]).await;
    let second = fx.connection_for(PHONE_ID_2).await;
    assert!(second.health_payment);
    let status = fx.status().await;
    assert_eq!(status["numbers"][1]["sending"], json!(false));
    assert_eq!(status["numbers"][1]["pauseReason"], json!("payment"));
    assert_eq!(
        status["numbers"][1]["pauseDetail"],
        json!("There is an error with the payment method.")
    );
    assert_eq!(status["numbers"][0]["sending"], json!(true));
    assert_eq!(status["sendingPaused"], json!(false));
    assert_old_desktops_accept(&status);

    // Only the other number sends.
    let batch_id = approved_batch(&fx, &["+27820005101", "+27820005102"]).await;
    fx.release(batch_id).await;
    fx.run_sender(night()).await;
    assert_eq!(
        fx.graph.send_phone_ids(),
        vec![PHONE_ID.to_string(), PHONE_ID.to_string()]
    );

    // Meta reports the account available again: the pause clears without any owner action.
    fx.graph.set_health(WABA_ID_2, "AVAILABLE", &[]);
    connect::refresh_phone_info(&fx.state, &fx.tenant)
        .await
        .expect("refresh");
    assert!(!fx.connection_for(PHONE_ID_2).await.is_paused());
    assert_eq!(fx.status().await["numbers"][1]["sending"], json!(true));

    // Another block pauses as "meta" with Meta's words.
    fx.graph
        .set_health(WABA_ID_2, "BLOCKED", &[(141010, "Account restricted")]);
    connect::refresh_phone_info(&fx.state, &fx.tenant)
        .await
        .expect("refresh");
    let status = fx.status().await;
    assert_eq!(status["numbers"][1]["pauseReason"], json!("meta"));
    assert_eq!(
        status["numbers"][1]["pauseDetail"],
        json!("Account restricted")
    );
    assert_eq!(status["numbers"][0]["sending"], json!(true));

    // Limited does not pause.
    fx.graph
        .set_health(WABA_ID_2, "LIMITED", &[(141000, "Limited for now")]);
    connect::refresh_phone_info(&fx.state, &fx.tenant)
        .await
        .expect("refresh");
    assert!(!fx.connection_for(PHONE_ID_2).await.is_paused());

    // A health block never clears a refused send's pause: the owner's resume does that.
    fx.state
        .db
        .whatsapp_set_number_owner_paused(
            fx.community(),
            second.id,
            true,
            &fx.owner.public_key().to_bytes(),
            Utc::now(),
        )
        .await
        .expect("owner pause");
    fx.graph.set_health(WABA_ID_2, "AVAILABLE", &[]);
    connect::refresh_phone_info(&fx.state, &fx.tenant)
        .await
        .expect("refresh");
    assert!(
        fx.connection_for(PHONE_ID_2).await.owner_paused,
        "a healthy account does not lift the owner's pause"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn available_numbers_can_list_several_accounts_in_one_call() {
    // GUARD (D): `wabaIds` lists every account, an account Meta refuses says so on its own
    // entry, and a single refused account still fails the request.
    let fx = fixture().await;
    let listing = |id: &str| RemotePhoneNumber {
        id: id.into(),
        display_phone_number: Some(format!("+27 {id}")),
        verified_name: None,
        quality_rating: Some("UNKNOWN".into()),
        status: Some("CONNECTED".into()),
        platform_type: Some("CLOUD_API".into()),
    };
    {
        let mut numbers = fx.graph.waba_numbers.lock().expect("waba numbers");
        numbers.insert(WABA_ID_2.to_string(), Ok(vec![listing("111")]));
        numbers.insert(WABA_ID_3.to_string(), Ok(vec![listing("222")]));
        numbers.insert(
            WABA_ID_4.to_string(),
            Err(GraphError::Rejected {
                http_status: 400,
                code: Some(100),
                message: "not visible".into(),
            }),
        );
    }
    let ids = vec![
        WABA_ID_2.to_string(),
        WABA_ID_3.to_string(),
        WABA_ID_4.to_string(),
    ];
    let input = numbers::validate_available_input(None, &ids, None).expect("input");
    let listed = numbers::available_numbers(&fx.state, &fx.tenant, input)
        .await
        .expect("several accounts");
    let accounts = listed["accounts"].as_array().expect("accounts");
    assert_eq!(accounts.len(), 3);
    assert_eq!(accounts[0]["wabaId"], json!(WABA_ID_2));
    assert_eq!(accounts[0]["numbers"][0]["phoneNumberId"], json!("111"));
    assert_eq!(accounts[0]["numbers"][0]["ready"], json!(true));
    assert_eq!(accounts[0]["numbers"][0]["quality"], Value::Null);
    assert_eq!(accounts[1]["numbers"][0]["phoneNumberId"], json!("222"));
    assert_eq!(
        accounts[2]["error"]["code"],
        json!("whatsapp_waba_not_visible")
    );
    assert_eq!(accounts[2]["numbers"], json!([]));
    // `wabaId` still works, alone it fails as before.
    let input = numbers::validate_available_input(Some(WABA_ID_4), &[], None).expect("input");
    let error = numbers::available_numbers(&fx.state, &fx.tenant, input)
        .await
        .expect_err("a single refused account fails the request");
    assert_eq!(error.code(), "whatsapp_waba_not_visible");
}

// ── addendum 3 and 4: daily cap and templates per number ──────────────────────

impl Fixture {
    /// The owner sets one number's cap through the signed settings command.
    async fn set_number_cap(
        &self,
        connection_id: Uuid,
        cap: i64,
    ) -> Result<IngestResult, IngestError> {
        self.command(
            &self.owner,
            KIND_WHATSAPP_SETTINGS,
            json!({
                "v": 1,
                "numberCap": {"connectionId": connection_id.to_string(), "dailyNewChatCap": cap},
            }),
        )
        .await
    }

    async fn number_cap(&self, phone_number_id: &str) -> i32 {
        self.connection_for(phone_number_id)
            .await
            .daily_new_chat_cap
    }
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn each_number_has_its_own_cap_and_a_number_at_its_cap_takes_no_new_chat() {
    // GUARD: `choose_number` skips a number that used its own cap, the per number counts in
    // `process_community`, and `numbers[].dailyNewChatCap` / `newChatsLeftToday`.
    let fx = fixture().await;
    add_numbers(&fx, WABA_ID, &[PHONE_ID_2, PHONE_ID_3]).await;
    let n1 = fx.connection_for(PHONE_ID).await;
    let n2 = fx.connection_for(PHONE_ID_2).await;
    let n3 = fx.connection_for(PHONE_ID_3).await;
    assert_eq!(
        n3.daily_new_chat_cap, 30,
        "a number added later starts at 30"
    );
    fx.set_number_cap(n1.id, 1).await.expect("cap 1");
    fx.set_number_cap(n2.id, 1).await.expect("cap 1");
    fx.set_number_cap(n3.id, 0).await.expect("cap 0");

    let batch_id = approved_batch(&fx, &["+27820006001", "+27820006002", "+27820006003"]).await;
    fx.release(batch_id).await;
    fx.run_sender(Utc::now()).await;
    assert_eq!(
        fx.graph.send_phone_ids(),
        vec![PHONE_ID.to_string(), PHONE_ID_2.to_string()],
        "each number sends its one chat and number 3 (cap 0) none"
    );
    let rows = batch_rows(&fx, batch_id).await;
    assert_eq!(
        rows[2].state, "ready",
        "the third row waits for tomorrow or a bigger cap"
    );
    let status = fx.status().await;
    let caps: Vec<Value> = status["numbers"]
        .as_array()
        .expect("numbers")
        .iter()
        .map(|number| number["dailyNewChatCap"].clone())
        .collect();
    assert_eq!(caps, vec![json!(1), json!(1), json!(0)]);
    for number in status["numbers"].as_array().expect("numbers") {
        assert_eq!(number["newChatsLeftToday"], json!(0), "{number}");
    }
    assert_eq!(status["numbers"][0]["newChatsSentToday"], json!(1));
    assert_eq!(
        status["dailyNewChatCap"],
        json!(2),
        "old desktops see the sum of the caps"
    );
    assert_eq!(
        status["newChatsSentToday"],
        json!(2),
        "and the company total sent"
    );
    assert_old_desktops_accept(&status);

    // Number 3 gets room: it takes the waiting row, and nobody else does.
    fx.set_number_cap(n3.id, 5).await.expect("cap 5");
    fx.run_sender(Utc::now()).await;
    assert_eq!(
        fx.graph.send_phone_ids().last().map(String::as_str),
        Some(PHONE_ID_3)
    );
    assert_eq!(
        fx.status().await["numbers"][2]["newChatsLeftToday"],
        json!(4)
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn an_unassigned_row_goes_to_the_number_with_the_most_chats_left() {
    // GUARD: ranking by cap minus sent, not by sent alone.
    let fx = fixture().await;
    add_numbers(&fx, WABA_ID, &[PHONE_ID_2]).await;
    let n1 = fx.connection_for(PHONE_ID).await;
    let n2 = fx.connection_for(PHONE_ID_2).await;
    fx.set_number_cap(n1.id, 5).await.expect("cap 5");
    fx.set_number_cap(n2.id, 50).await.expect("cap 50");
    let batch_id = approved_batch(&fx, &["+27820006101", "+27820006102", "+27820006103"]).await;
    fx.release(batch_id).await;
    fx.run_sender(night()).await;
    assert_eq!(
        fx.graph.send_phone_ids(),
        vec![PHONE_ID_2.to_string(); 3],
        "50 left beats 5 left on every row; the least used rule would alternate"
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn every_number_paces_its_own_new_chats_in_parallel() {
    // GUARD: per number `last_new_chat` and `sent_today` in `process_community`. With one
    // company wide gap only one new chat leaves per pass.
    let fx = fixture().await;
    add_numbers(&fx, WABA_ID, &[PHONE_ID_2]).await;
    let batch_id = approved_batch(
        &fx,
        &[
            "+27820006201",
            "+27820006202",
            "+27820006203",
            "+27820006204",
        ],
    )
    .await;
    fx.run_sender(base()).await;
    assert_eq!(
        fx.graph.send_phone_ids(),
        vec![PHONE_ID.to_string(), PHONE_ID_2.to_string()],
        "both numbers send their first new chat in the same pass"
    );
    fx.run_sender(base() + Duration::seconds(1)).await;
    assert_eq!(
        fx.graph.send_count(),
        2,
        "each number waits for its own gap"
    );
    fx.run_sender(base() + Duration::minutes(7)).await;
    assert_eq!(
        fx.graph.send_phone_ids(),
        vec![
            PHONE_ID.to_string(),
            PHONE_ID_2.to_string(),
            PHONE_ID.to_string(),
            PHONE_ID_2.to_string()
        ]
    );
    let states: Vec<String> = batch_rows(&fx, batch_id)
        .await
        .into_iter()
        .map(|row| row.state)
        .collect();
    assert!(states.iter().all(|state| state == "sent"), "{states:?}");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn the_legacy_cap_sets_every_number_and_number_cap_sets_one() {
    // GUARD: `whatsapp_set_daily_cap` writes every number, `whatsapp_set_number_daily_cap`
    // one, and the settings command validates the new field.
    let fx = fixture().await;
    add_numbers(&fx, WABA_ID, &[PHONE_ID_2]).await;
    let n2 = fx.connection_for(PHONE_ID_2).await;
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_SETTINGS,
        json!({"v": 1, "dailyNewChatCap": 7}),
    )
    .await
    .expect("legacy cap");
    assert_eq!(fx.number_cap(PHONE_ID).await, 7);
    assert_eq!(
        fx.number_cap(PHONE_ID_2).await,
        7,
        "the legacy cap sets every number"
    );
    fx.set_number_cap(n2.id, 3).await.expect("number cap");
    assert_eq!(fx.number_cap(PHONE_ID).await, 7);
    assert_eq!(fx.number_cap(PHONE_ID_2).await, 3);
    assert_eq!(
        fx.status().await["dailyNewChatCap"],
        json!(10),
        "sum of the sending numbers"
    );
    // A number added later starts at 30, whatever the company set before.
    add_numbers(&fx, WABA_ID, &[PHONE_ID_3]).await;
    assert_eq!(fx.number_cap(PHONE_ID_3).await, 30);
    // The sum follows the numbers that can send.
    fx.pause_number(n2.id, true).await;
    assert_eq!(fx.status().await["dailyNewChatCap"], json!(37));

    let too_big = rejection(fx.set_number_cap(n2.id, 1001).await);
    assert!(too_big.contains("0 through 1000"), "{too_big}");
    let unknown = rejection(fx.set_number_cap(Uuid::new_v4(), 5).await);
    assert!(unknown.contains("no such number"), "{unknown}");
    let mixed = rejection(
        fx.command(
            &fx.owner,
            KIND_WHATSAPP_SETTINGS,
            json!({
                "v": 1,
                "dailyNewChatCap": 9,
                "numberCap": {"connectionId": n2.id.to_string(), "dailyNewChatCap": 5},
            }),
        )
        .await,
    );
    assert!(mixed.contains("on its own"), "{mixed}");
    // Only the owner or an admin may change a cap.
    let member = Keys::generate();
    let denied = rejection(
        fx.command(
            &member,
            KIND_WHATSAPP_SETTINGS,
            json!({
                "v": 1,
                "numberCap": {"connectionId": n2.id.to_string(), "dailyNewChatCap": 5},
            }),
        )
        .await,
    );
    assert!(denied.contains("owner or an admin"), "{denied}");
    assert_eq!(fx.number_cap(PHONE_ID_2).await, 3);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn templates_can_be_read_per_number_and_the_merged_list_says_which_numbers_have_each() {
    // GUARD: `whatsapp_list_templates_for_waba`, `templates_view` with a connection id, and
    // `merged_templates_json`.
    let fx = fixture().await;
    fx.graph
        .waba_templates
        .lock()
        .expect("waba templates")
        .insert(WABA_ID_2.to_string(), vec![promo_template()]);
    add_numbers(&fx, WABA_ID_2, &[PHONE_ID_2]).await;
    let n1 = fx.connection_for(PHONE_ID).await;
    let n2 = fx.connection_for(PHONE_ID_2).await;

    let names = |view: &Value| -> Vec<String> {
        view["templates"]
            .as_array()
            .expect("templates")
            .iter()
            .map(|template| template["name"].as_str().expect("name").to_string())
            .collect()
    };
    let first = crate::api::whatsapp::templates_view(
        &fx.state,
        fx.community(),
        Some(n1.id.to_string().as_str()),
    )
    .await
    .expect("number 1 templates");
    assert_eq!(
        names(&first),
        vec!["intro"],
        "exactly that number's account"
    );
    assert_eq!(first["connectionId"], json!(n1.id.to_string()));
    assert_eq!(first["templates"][0]["status"], json!("APPROVED"));
    let second = crate::api::whatsapp::templates_view(
        &fx.state,
        fx.community(),
        Some(n2.id.to_string().as_str()),
    )
    .await
    .expect("number 2 templates");
    assert_eq!(names(&second), vec!["promo"]);

    // The merged list keeps one entry per name and language, with the numbers that have it.
    let merged = crate::api::whatsapp::templates_view(&fx.state, fx.community(), None)
        .await
        .expect("merged templates");
    assert_eq!(names(&merged), vec!["intro", "promo"]);
    assert_eq!(
        merged["templates"][0]["numbers"],
        json!([{"connectionId": n1.id.to_string(), "status": "APPROVED"}])
    );
    assert_eq!(
        merged["templates"][1]["numbers"],
        json!([{"connectionId": n2.id.to_string(), "status": "APPROVED"}]),
        "a number that is not listed does not have the template"
    );
    let status = fx.status().await;
    assert_eq!(
        status["templates"][1]["numbers"][0]["connectionId"],
        json!(n2.id.to_string())
    );

    // One rename applies on every number.
    fx.graph
        .waba_templates
        .lock()
        .expect("waba templates")
        .insert(
            WABA_ID_2.to_string(),
            vec![promo_template(), {
                let mut intro = fx.graph.default_templates().remove(0);
                intro.status = "APPROVED".into();
                intro
            }],
        );
    connect::sync_templates(&fx.state, &fx.tenant)
        .await
        .expect("sync every account");
    fx.state
        .db
        .whatsapp_set_template_title(fx.community(), "intro", "en", "Our opener")
        .await
        .expect("rename");
    for number in [&n1, &n2] {
        let view = crate::api::whatsapp::templates_view(
            &fx.state,
            fx.community(),
            Some(number.id.to_string().as_str()),
        )
        .await
        .expect("templates");
        let intro = view["templates"]
            .as_array()
            .expect("templates")
            .iter()
            .find(|template| template["name"] == "intro")
            .expect("intro on both numbers")
            .clone();
        assert_eq!(
            intro["title"],
            json!("Our opener"),
            "{}",
            number.phone_number_id
        );
    }

    // An unknown number is its own refusal.
    let (status, _) = crate::api::whatsapp::templates_view(
        &fx.state,
        fx.community(),
        Some(Uuid::new_v4().to_string().as_str()),
    )
    .await
    .expect_err("unknown number");
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// ── Design pipeline ────────────────────────────────────────────────────────────────────────
//
// A lead is approved for a website design, an agent (the designer) claims it and reports the
// canvas, an owner approves it, the designer claims the hosting and reports the site. Every
// test below fails when the rule it names is removed.

/// A company with an owner, an admin, a plain Outreach member and two agents of the owner that
/// sit in the Outreach channel: `designer` (Dana) and `other_agent` (Rex).
struct DesignWorld {
    fx: Fixture,
    admin: Keys,
    member: Keys,
    designer: Keys,
    other_agent: Keys,
}

impl DesignWorld {
    fn designer_hex(&self) -> String {
        self.designer.public_key().to_hex()
    }

    fn owner_hex(&self) -> String {
        self.fx.owner.public_key().to_hex()
    }

    fn admin_hex(&self) -> String {
        self.admin.public_key().to_hex()
    }
}

/// An agent of the owner that is a member of the Outreach channel, with a profile name.
async fn agent_in_outreach(fx: &Fixture, name: &str) -> Keys {
    let agent = Keys::generate();
    own_agent(fx, &agent, &fx.owner).await;
    name_user(fx, &agent, name).await;
    let channel = fx.outreach_channel().await;
    fx.state
        .db
        .add_member(
            fx.community(),
            channel,
            &agent.public_key().to_bytes(),
            MemberRole::Member,
            Some(&fx.owner.public_key().to_bytes()),
        )
        .await
        .expect("agent in the Outreach channel");
    agent
}

async fn design_world() -> DesignWorld {
    let fx = fixture().await;
    let channel = fx.outreach_channel().await;
    let owner_hex = fx.owner.public_key().to_hex();
    let owner_bytes = fx.owner.public_key().to_bytes();
    name_user(&fx, &fx.owner, "Basheer").await;
    let admin = Keys::generate();
    fx.state
        .db
        .add_relay_member(
            fx.community(),
            &admin.public_key().to_hex(),
            "admin",
            Some(&owner_hex),
        )
        .await
        .expect("admin");
    name_user(&fx, &admin, "Zaina").await;
    let member = Keys::generate();
    fx.state
        .db
        .add_member(
            fx.community(),
            channel,
            &member.public_key().to_bytes(),
            MemberRole::Member,
            Some(&owner_bytes),
        )
        .await
        .expect("plain Outreach member");
    name_user(&fx, &member, "Lebo").await;
    let designer = agent_in_outreach(&fx, "Dana").await;
    let other_agent = agent_in_outreach(&fx, "Rex").await;
    DesignWorld {
        fx,
        admin,
        member,
        designer,
        other_agent,
    }
}

/// A delivered opener and a linked lead, so the business has a name and a website.
async fn design_lead(w: &DesignWorld, wa: &str, business: &str) {
    seed_opener(&w.fx, wa, &format!("wamid.OUT-{wa}"), "delivered", None).await;
    let lead = seed_prospect_head(&w.fx, wa, business, "active").await;
    w.fx.state
        .db
        .whatsapp_set_lead(w.fx.community(), wa, &lead)
        .await
        .expect("link the lead");
}

/// The owner moves `wa` to `approved_for_design` for `designer`.
async fn request_design(
    w: &DesignWorld,
    wa: &str,
    designer: &Keys,
    note: &str,
) -> Result<IngestResult, IngestError> {
    w.fx.command(
        &w.fx.owner,
        KIND_WHATSAPP_CONTACT_UPDATE,
        update(
            wa,
            json!({
                "stage": "approved_for_design",
                "designBrief": {
                    "note": note,
                    "links": ["https://facebook.com/acme"],
                    "designer": designer.public_key().to_hex(),
                },
            }),
        ),
    )
    .await
}

/// One design step sent by `keys` (designReady, designFailed, designApprove ...).
async fn design_step(
    w: &DesignWorld,
    keys: &Keys,
    wa: &str,
    body: Value,
) -> Result<IngestResult, IngestError> {
    w.fx.command(keys, KIND_WHATSAPP_CONTACT_UPDATE, update(wa, body))
        .await
}

/// `design next` (or `design host-next`) as `keys` at `now`.
async fn claim(
    w: &DesignWorld,
    keys: &Keys,
    kind: super::design::ClaimKind,
    now: DateTime<Utc>,
) -> Value {
    super::design::claim_next(&w.fx.state, &w.fx.tenant, &keys.public_key(), kind, now)
        .await
        .expect("claim")
}

/// The design notices of one name in the Outreach channel, oldest first. Notices posted within
/// one second have no order among themselves, so a test never asserts on an index.
async fn design_notices(fx: &Fixture, name: &str) -> Vec<(String, Value)> {
    let channel = fx.outreach_channel().await;
    sqlx::query_as::<_, (String, Value)>(
        "SELECT content, tags FROM events \
         WHERE community_id = $1 AND channel_id = $2 AND kind = 9 \
           AND tags @> jsonb_build_array(jsonb_build_array('wa-notice', $3::text)) \
         ORDER BY created_at, id",
    )
    .bind(fx.community().as_uuid())
    .bind(channel)
    .bind(name)
    .fetch_all(&fx.pool)
    .await
    .expect("design notices")
}

/// The notice mentions `pubkey` (a `p` tag).
fn mentions(tags: &Value, pubkey: &str) -> bool {
    tags.as_array()
        .expect("tags")
        .iter()
        .any(|tag| tag == &json!(["p", pubkey]))
}

/// The notice names the contact (`wa-design` tag).
fn names_contact(tags: &Value, wa: &str) -> bool {
    tags.as_array()
        .expect("tags")
        .iter()
        .any(|tag| tag == &json!(["wa-design", wa]))
}

/// The design brief of `wa` as the current desktop reads it.
async fn design_brief(fx: &Fixture, wa: &str) -> Value {
    contact_json_current_desktop(fx, wa).await["designBrief"].clone()
}

async fn stage_of(fx: &Fixture, wa: &str) -> String {
    contact_json_current_desktop(fx, wa).await["stage"]
        .as_str()
        .expect("stage")
        .to_owned()
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_lead_moves_to_approved_for_design_with_its_brief_and_the_designer_is_told() {
    // GUARD: R2 and R3 and R11.
    // 1. `require_designer` in `handle_contact_update`: the designer is an agent that sits in
    //    the Outreach channel. Without it the person, the outside agent and the stranger below
    //    are accepted.
    // 2. The single `whatsapp_set_contact_desk` write: a refused brief moves no stage.
    // 3. `announce` after the write: one `design_requested` notice that mentions the designer.
    // 4. `StageSupport.design`: an app without the marker reads `wants_call`.
    let w = design_world().await;
    let fx = &w.fx;
    let wa = "27821230501";
    design_lead(&w, wa, "Acme Furniture").await;
    let designer_hex = w.designer_hex();
    assert_eq!(stage_of(fx, wa).await, "contacted");

    // The designers are the agents of the Outreach channel: not the owner, the admin or the
    // plain member (people), and not an agent outside the channel.
    let outsider = Keys::generate();
    own_agent(fx, &outsider, &fx.owner).await;
    let channel = fx.outreach_channel().await;
    let designers = fx
        .state
        .db
        .whatsapp_list_designers(fx.community(), Some(channel), 200)
        .await
        .expect("designers");
    let listed: Vec<(&str, Option<&str>)> = designers
        .iter()
        .map(|designer| (designer.pubkey.as_str(), designer.display_name.as_deref()))
        .collect();
    let rex_hex = w.other_agent.public_key().to_hex();
    assert_eq!(
        listed.len(),
        2,
        "only the two agents in the channel: {listed:?}"
    );
    assert!(listed.contains(&(designer_hex.as_str(), Some("Dana"))));
    assert!(listed.contains(&(rex_hex.as_str(), Some("Rex"))));

    // Refusals store nothing: not a person, not an agent outside the channel, not a stranger.
    for (who, key) in [
        ("the owner", w.owner_hex()),
        ("an admin", w.admin_hex()),
        ("a plain member", w.member.public_key().to_hex()),
        (
            "an agent outside the channel",
            outsider.public_key().to_hex(),
        ),
        ("a stranger", Keys::generate().public_key().to_hex()),
    ] {
        let refusal = rejection(
            fx.command(
                &fx.owner,
                KIND_WHATSAPP_CONTACT_UPDATE,
                update(
                    wa,
                    json!({"stage": "approved_for_design", "designBrief": {"designer": key}}),
                ),
            )
            .await,
        );
        assert!(
            refusal.contains("member of the Outreach channel"),
            "{who}: {refusal}"
        );
    }
    let nine: Vec<String> = (0..9).map(|n| format!("https://example.com/{n}")).collect();
    for (bad, want) in [
        (
            json!({"stage": "approved_for_design"}),
            "designBrief is required",
        ),
        (
            json!({"stage": "client", "designBrief": {"designer": designer_hex}}),
            "goes with stage approved_for_design",
        ),
        (
            json!({"designBrief": {"designer": designer_hex}, "label": "Acme"}),
            "goes with stage approved_for_design",
        ),
        (
            json!({"stage": "approved_for_design", "designBrief": {"note": "x"}}),
            "designer is required",
        ),
        (
            json!({"stage": "approved_for_design", "designBrief": {"designer": "abc"}}),
            "64 character hex",
        ),
        (
            json!({"stage": "approved_for_design", "designBrief": {"designer": designer_hex, "note": "x".repeat(4001)}}),
            "longer than 4000",
        ),
        (
            json!({"stage": "approved_for_design", "designBrief": {"designer": designer_hex, "links": nine}}),
            "more than 8",
        ),
        (
            json!({"stage": "approved_for_design", "designBrief": {"designer": designer_hex, "links": ["javascript:alert(1)"]}}),
            "full web addresses",
        ),
    ] {
        let refusal = rejection(
            fx.command(
                &fx.owner,
                KIND_WHATSAPP_CONTACT_UPDATE,
                update(wa, bad.clone()),
            )
            .await,
        );
        assert!(refusal.contains(want), "{bad}: {refusal}");
    }
    assert_eq!(
        stage_of(fx, wa).await,
        "contacted",
        "a refused brief moves no stage"
    );
    assert_eq!(design_brief(fx, wa).await, Value::Null);
    assert!(design_notices(fx, "design_requested").await.is_empty());

    // The owner asks for a design: stage and brief land together.
    let done = fx
        .command(
            &fx.owner,
            KIND_WHATSAPP_CONTACT_UPDATE,
            update(
                wa,
                json!({
                    "stage": "approved_for_design",
                    "designBrief": {
                        "note": "  Open since 1998.\r\nHas a Facebook page.  ",
                        "links": [" https://facebook.com/acme ", "https://instagram.com/acme"],
                        "designer": designer_hex,
                    },
                }),
            ),
        )
        .await
        .expect("design requested");
    for part in [
        "stage approved_for_design",
        "design given to Dana",
        "the designer told in Outreach",
    ] {
        assert!(done.message.contains(part), "{part}: {}", done.message);
    }
    let view = contact_json_current_desktop(fx, wa).await;
    assert_eq!(view["stage"], "approved_for_design");
    assert_eq!(view["stageSetBy"], w.owner_hex());
    let brief = &view["designBrief"];
    assert_eq!(brief["note"], "Open since 1998.\nHas a Facebook page.");
    assert_eq!(
        brief["links"],
        json!(["https://facebook.com/acme", "https://instagram.com/acme"])
    );
    assert_eq!(brief["designer"], designer_hex);
    assert!(brief["requestedAt"].as_i64().expect("requestedAt") > 0);
    assert_eq!(brief["attempts"], 0);
    for empty in [
        "startedAt",
        "failedReason",
        "canvasUrl",
        "readyAt",
        "approvedAt",
        "approvedBy",
        "hostStartedAt",
        "hostFailedReason",
        "siteUrl",
        "hostedAt",
    ] {
        assert_eq!(brief[empty], Value::Null, "{empty}");
    }
    assert_eq!(brief["hostAttempts"], 0);

    // An app that did not ask for the design stages still shows the lead, as "Wants a call".
    let older = contact_json(fx, wa).await;
    assert_eq!(older["stage"], "wants_call");
    assert_eq!(older["designBrief"]["designer"], designer_hex);
    let current_counts = crate::api::whatsapp::contacts_page_view(
        &fx.state,
        fx.community(),
        50,
        None,
        true,
        Utc::now(),
        super::desk::StageSupport::CURRENT,
    )
    .await
    .expect("current counts");
    assert_eq!(current_counts["stageCounts"]["approved_for_design"], 1);
    assert!(current_counts["stageCounts"].get("wants_call").is_none());
    let older_counts = crate::api::whatsapp::contacts_page_view(
        &fx.state,
        fx.community(),
        50,
        None,
        true,
        Utc::now(),
        super::desk::StageSupport::LEGACY,
    )
    .await
    .expect("older counts");
    assert_eq!(older_counts["stageCounts"]["wants_call"], 1);
    assert!(older_counts["stageCounts"]
        .get("approved_for_design")
        .is_none());

    // One notice, to the designer and nobody else, that names the business and the command.
    let notices = design_notices(fx, "design_requested").await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    let (text, tags) = &notices[0];
    assert!(text.contains("Acme Furniture"), "{text}");
    assert!(text.contains("colony whatsapp design next"), "{text}");
    assert!(mentions(tags, &designer_hex), "{tags}");
    assert!(!mentions(tags, &w.owner_hex()), "{tags}");
    assert!(names_contact(tags, wa), "{tags}");
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log \
         WHERE community_id = $1 AND action = 'whatsapp_contact_updated' \
           AND detail->'design_request'->>'designer' = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(&designer_hex)
    .fetch_one(&fx.pool)
    .await
    .expect("audit rows");
    assert_eq!(audited, 1, "the request is audited with who got the design");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn design_next_gives_each_waiting_lead_to_exactly_one_caller_oldest_first() {
    // GUARD: R4. `whatsapp_design_claim_next` is one statement with `FOR UPDATE SKIP LOCKED`:
    // without the lock the concurrent callers below receive the same contact twice.
    use super::design::ClaimKind::Design;
    let w = design_world().await;
    let fx = &w.fx;
    let first = "27821230511";
    let second = "27821230512";
    design_lead(&w, first, "Acme Furniture").await;
    design_lead(&w, second, "Bolt Plumbing").await;

    // Nothing waits, and nothing waits for an agent that was not given a lead.
    assert_eq!(
        claim(&w, &w.designer, Design, Utc::now()).await,
        json!({"contact": null})
    );
    request_design(&w, first, &w.designer, "First note")
        .await
        .expect("first");
    request_design(&w, second, &w.designer, "Second note")
        .await
        .expect("second");
    assert_eq!(
        claim(&w, &w.other_agent, Design, Utc::now()).await["contact"],
        Value::Null,
        "only the designer a lead was given to can take it"
    );
    assert_eq!(
        claim(&w, &w.member, Design, Utc::now()).await["contact"],
        Value::Null
    );
    assert_eq!(
        claim(&w, &w.fx.owner, Design, Utc::now()).await["contact"],
        Value::Null
    );

    // Oldest first, with the whole brief.
    let taken = claim(&w, &w.designer, Design, Utc::now()).await;
    let contact = &taken["contact"];
    assert_eq!(contact["id"], first);
    assert_eq!(contact["phone"], "+27821230511");
    assert_eq!(contact["businessName"], "Acme Furniture");
    assert_eq!(contact["website"], "https://example.test");
    assert_eq!(contact["address"], "Sandton");
    assert_eq!(contact["category"], "Hospitality");
    assert_eq!(contact["city"], Value::Null);
    assert_eq!(contact["googleMapsUrl"], Value::Null);
    let brief = &contact["designBrief"];
    assert_eq!(brief["note"], "First note");
    assert_eq!(brief["links"], json!(["https://facebook.com/acme"]));
    assert_eq!(brief["designer"], w.designer_hex());
    assert_eq!(brief["attempts"], 1);
    assert!(brief["startedAt"].as_i64().is_some(), "{brief}");
    let next = claim(&w, &w.designer, Design, Utc::now()).await;
    assert_eq!(next["contact"]["id"], second);
    assert_eq!(
        claim(&w, &w.designer, Design, Utc::now()).await["contact"],
        Value::Null,
        "both are claimed now"
    );
    assert_eq!(design_brief(fx, first).await["attempts"], 1);

    // Concurrent callers never get the same contact. Five rounds of four callers for one
    // waiting lead each: exactly one wins every round.
    for round in 0..5 {
        let wa = format!("2782123052{round}");
        design_lead(&w, &wa, "Race Hardware").await;
        request_design(&w, &wa, &w.designer, "Race")
            .await
            .expect("race request");
        let (a, b, c, d) = tokio::join!(
            claim(&w, &w.designer, Design, Utc::now()),
            claim(&w, &w.designer, Design, Utc::now()),
            claim(&w, &w.designer, Design, Utc::now()),
            claim(&w, &w.designer, Design, Utc::now()),
        );
        let winners: Vec<&Value> = [&a, &b, &c, &d]
            .into_iter()
            .map(|answer| &answer["contact"])
            .filter(|contact| !contact.is_null())
            .collect();
        assert_eq!(winners.len(), 1, "round {round}: {a} {b} {c} {d}");
        assert_eq!(winners[0]["id"], wa);
        assert_eq!(design_brief(fx, &wa).await["attempts"], 1, "claimed once");
    }

    // Two waiting leads and three callers: two different winners, one empty answer.
    let one = "27821230531";
    let two = "27821230532";
    for wa in [one, two] {
        design_lead(&w, wa, "Pair Traders").await;
        request_design(&w, wa, &w.designer, "Pair")
            .await
            .expect("pair request");
    }
    let (a, b, c) = tokio::join!(
        claim(&w, &w.designer, Design, Utc::now()),
        claim(&w, &w.designer, Design, Utc::now()),
        claim(&w, &w.designer, Design, Utc::now()),
    );
    let mut ids: Vec<String> = [&a, &b, &c]
        .into_iter()
        .filter_map(|answer| answer["contact"]["id"].as_str().map(str::to_owned))
        .collect();
    ids.sort();
    assert_eq!(ids, vec![one.to_owned(), two.to_owned()], "{a} {b} {c}");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn only_the_assigned_designer_finishes_a_design_and_a_failed_one_waits_for_the_owner() {
    // GUARD: R5 and R6.
    // 1. `designer = $3 AND design_started_at IS NOT NULL` in the finish statements: another
    //    agent, and the designer before claiming, are refused.
    // 2. `clean_canvas_url`: only a Claude artifact address.
    // 3. `design_failed_reason IS NULL` in the claim: a failed lead is not claimable again until
    //    the owner asks again, and asking again resets the run.
    use super::design::ClaimKind::Design;
    let w = design_world().await;
    let fx = &w.fx;
    let wa = "27821230541";
    design_lead(&w, wa, "Acme Furniture").await;
    request_design(&w, wa, &w.designer, "Make it warm")
        .await
        .expect("request");
    let canvas = "https://claude.ai/artifact/abc123";
    let ready = |url: &str| json!({"designReady": {"canvasUrl": url}});

    // Before it is claimed nobody can finish it, not even the designer.
    let refusal = rejection(design_step(&w, &w.designer, wa, ready(canvas)).await);
    assert!(refusal.contains("not claimed by you"), "{refusal}");
    let taken = claim(&w, &w.designer, Design, Utc::now()).await;
    assert_eq!(taken["contact"]["id"], wa);

    // Another agent, a person and a plain member cannot finish it.
    for (who, keys) in [
        ("another agent", &w.other_agent),
        ("the owner", &w.fx.owner),
        ("a plain member", &w.member),
    ] {
        let refusal = rejection(design_step(&w, keys, wa, ready(canvas)).await);
        assert!(refusal.contains("only the designer"), "{who}: {refusal}");
        let refusal =
            rejection(design_step(&w, keys, wa, json!({"designFailed": {"reason": "No"}})).await);
        assert!(refusal.contains("only the designer"), "{who}: {refusal}");
    }
    assert_eq!(stage_of(fx, wa).await, "approved_for_design");

    // The address must be a Claude artifact; nothing is stored for a refused one.
    for bad in [
        "https://example.com/artifact/abc",
        "http://claude.ai/artifact/abc",
        "https://claude.ai/chat/abc",
        "https://claude.ai.evil.example/artifact/abc",
        "javascript:alert(1)",
        "",
    ] {
        let refusal = rejection(design_step(&w, &w.designer, wa, ready(bad)).await);
        assert!(refusal.contains("canvasUrl must be"), "{bad}: {refusal}");
    }
    assert_eq!(stage_of(fx, wa).await, "approved_for_design");
    assert!(design_notices(fx, "design_ready").await.is_empty());

    // The designer finishes: stage, canvas and ready time in one write, claim cleared, and one
    // notice that mentions the owner and the admin, not the designer.
    let done = design_step(
        &w,
        &w.designer,
        wa,
        ready(" https://claude.ai/code/artifact/abc-123 "),
    )
    .await
    .expect("design ready");
    assert!(done.message.contains("design ready"), "{}", done.message);
    assert!(
        done.message.contains("the owners told in Outreach"),
        "{}",
        done.message
    );
    let view = contact_json_current_desktop(fx, wa).await;
    assert_eq!(view["stage"], "design_ready");
    assert_eq!(view["stageSetBy"], w.designer_hex());
    let brief = &view["designBrief"];
    assert_eq!(
        brief["canvasUrl"],
        "https://claude.ai/code/artifact/abc-123"
    );
    assert!(brief["readyAt"].as_i64().is_some());
    assert_eq!(brief["startedAt"], Value::Null, "the claim is cleared");
    let notices = design_notices(fx, "design_ready").await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    let (text, tags) = &notices[0];
    assert_eq!(
        text,
        "Design ready for Acme Furniture: https://claude.ai/code/artifact/abc-123"
    );
    assert!(mentions(tags, &w.owner_hex()), "{tags}");
    assert!(mentions(tags, &w.admin_hex()), "{tags}");
    assert!(!mentions(tags, &w.designer_hex()), "{tags}");
    assert!(names_contact(tags, wa), "{tags}");
    // It cannot be finished twice.
    assert!(design_step(&w, &w.designer, wa, ready(canvas))
        .await
        .is_err());

    // A reply after the design is ready does not move the lead back (R1).
    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &inbound(wa, "wamid.IN-DES-1", "Please send the design")
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(stage_of(fx, wa).await, "design_ready");

    // A second lead: the designer fails it. It stays approved, with the reason, and the owners
    // are told.
    let failing = "27821230542";
    design_lead(&w, failing, "Bolt Plumbing").await;
    request_design(&w, failing, &w.designer, "Make it blue")
        .await
        .expect("request");
    assert_eq!(
        claim(&w, &w.designer, Design, Utc::now()).await["contact"]["id"],
        failing
    );
    let too_long = "x".repeat(501);
    for bad in ["   ", too_long.as_str()] {
        let refusal = rejection(
            design_step(
                &w,
                &w.designer,
                failing,
                json!({"designFailed": {"reason": bad}}),
            )
            .await,
        );
        assert!(refusal.contains("reason"), "{refusal}");
    }
    let done = design_step(
        &w,
        &w.designer,
        failing,
        json!({"designFailed": {"reason": "  Design is not\navailable "}}),
    )
    .await
    .expect("design failed");
    assert!(
        done.message.contains("design marked failed"),
        "{}",
        done.message
    );
    assert_eq!(stage_of(fx, failing).await, "approved_for_design");
    let brief = design_brief(fx, failing).await;
    assert_eq!(brief["failedReason"], "Design is not available");
    assert_eq!(brief["startedAt"], Value::Null);
    let notices = design_notices(fx, "design_failed").await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(
        notices[0].0,
        "Design failed for Bolt Plumbing: Design is not available"
    );
    assert!(mentions(&notices[0].1, &w.owner_hex()));
    assert!(mentions(&notices[0].1, &w.admin_hex()));

    // A failed lead is not claimable again, however often the designer asks.
    for _ in 0..3 {
        assert_eq!(
            claim(&w, &w.designer, Design, Utc::now()).await["contact"],
            Value::Null
        );
    }
    // The owner asks again with a new note: the run is reset and the lead can be claimed.
    request_design(&w, failing, &w.designer, "Make it green")
        .await
        .expect("ask again");
    let brief = design_brief(fx, failing).await;
    assert_eq!(brief["note"], "Make it green");
    assert_eq!(brief["failedReason"], Value::Null);
    assert_eq!(brief["attempts"], 0);
    let again = claim(&w, &w.designer, Design, Utc::now()).await;
    assert_eq!(again["contact"]["id"], failing);
    assert_eq!(again["contact"]["designBrief"]["attempts"], 1);
    assert_eq!(design_notices(fx, "design_requested").await.len(), 3);
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn only_an_owner_or_admin_approves_a_ready_design_and_a_redo_clears_it() {
    // GUARD: R7.
    // 1. `is_owner_admin` in `DesignCommand::Approve`: the designer (an agent) and a plain
    //    member cannot approve.
    // 2. `stage() != DesignReady`: an unfinished design cannot be approved.
    // 3. The approve statement refuses a second approval until hosting failed.
    // 4. Sending the lead back to `approved_for_design` resets the run and clears the canvas.
    use super::design::ClaimKind::Design;
    let w = design_world().await;
    let fx = &w.fx;
    let wa = "27821230551";
    design_lead(&w, wa, "Acme Furniture").await;
    let approve = json!({"designApprove": true});

    // Not ready yet: nobody can approve it.
    let refusal = rejection(design_step(&w, &fx.owner, wa, approve.clone()).await);
    assert!(refusal.contains("only a lead in Design Ready"), "{refusal}");
    request_design(&w, wa, &w.designer, "Warm")
        .await
        .expect("request");
    let refusal = rejection(design_step(&w, &fx.owner, wa, approve.clone()).await);
    assert!(refusal.contains("only a lead in Design Ready"), "{refusal}");
    claim(&w, &w.designer, Design, Utc::now()).await;
    design_step(
        &w,
        &w.designer,
        wa,
        json!({"designReady": {"canvasUrl": "https://claude.ai/artifact/abc"}}),
    )
    .await
    .expect("ready");

    // Agents and plain members cannot approve; a refused approval stores nothing.
    for (who, keys) in [
        ("the designer", &w.designer),
        ("another agent", &w.other_agent),
        ("a plain member", &w.member),
    ] {
        let refusal = rejection(design_step(&w, keys, wa, approve.clone()).await);
        assert!(
            refusal.contains("only the owner or an admin"),
            "{who}: {refusal}"
        );
    }
    assert_eq!(design_brief(fx, wa).await["approvedAt"], Value::Null);
    assert!(design_notices(fx, "design_host_requested").await.is_empty());
    // A step sent with another one is refused as a whole.
    let refusal = rejection(
        design_step(
            &w,
            &fx.owner,
            wa,
            json!({"designApprove": true, "stage": "shown"}),
        )
        .await,
    );
    assert!(refusal.contains("sent on its own"), "{refusal}");

    // An admin approves: who and when are stored, and the designer is told to host it.
    let done = design_step(&w, &w.admin, wa, approve.clone())
        .await
        .expect("approved");
    assert!(done.message.contains("design approved"), "{}", done.message);
    assert!(
        done.message.contains("the designer told in Outreach"),
        "{}",
        done.message
    );
    let brief = design_brief(fx, wa).await;
    assert!(brief["approvedAt"].as_i64().is_some());
    assert_eq!(brief["approvedBy"], w.admin_hex());
    assert_eq!(stage_of(fx, wa).await, "design_ready");
    let notices = design_notices(fx, "design_host_requested").await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(
        notices[0].0,
        "Host the approved design for Acme Furniture: run colony whatsapp design host-next"
    );
    assert!(mentions(&notices[0].1, &w.designer_hex()));
    assert!(!mentions(&notices[0].1, &w.owner_hex()));
    // Approving twice is refused: it would restart a hosting that is under way.
    let refusal = rejection(design_step(&w, &fx.owner, wa, approve.clone()).await);
    assert!(refusal.contains("already approved"), "{refusal}");
    assert_eq!(design_notices(fx, "design_host_requested").await.len(), 1);

    // The owner is not happy with the design: sending it back with a new note resets the run
    // and clears the canvas and the approval.
    request_design(&w, wa, &w.designer, "Make it darker")
        .await
        .expect("redo");
    let brief = design_brief(fx, wa).await;
    assert_eq!(brief["note"], "Make it darker");
    for cleared in [
        "canvasUrl",
        "readyAt",
        "approvedAt",
        "approvedBy",
        "startedAt",
    ] {
        assert_eq!(brief[cleared], Value::Null, "{cleared}");
    }
    assert_eq!(brief["attempts"], 0);
    assert_eq!(stage_of(fx, wa).await, "approved_for_design");
    // It is a lead waiting for a design again, and not one waiting to be hosted.
    use super::design::ClaimKind::Host;
    assert_eq!(
        claim(&w, &w.designer, Host, Utc::now()).await["contact"],
        Value::Null
    );
    assert_eq!(
        claim(&w, &w.designer, Design, Utc::now()).await["contact"]["id"],
        wa
    );
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn an_approved_design_is_claimed_for_hosting_and_finished_with_a_site_or_a_failure() {
    // GUARD: R8.
    // 1. `design_approved_at IS NOT NULL` in the host claim: an unapproved design is not given
    //    out for hosting.
    // 2. `clean_site_url`: https only.
    // 3. `design_host_failed_reason IS NULL`: a failed hosting is not claimable again until the
    //    owner approves again.
    use super::design::ClaimKind::{Design, Host};
    let w = design_world().await;
    let fx = &w.fx;
    let wa = "27821230561";
    design_lead(&w, wa, "Acme Furniture").await;
    request_design(&w, wa, &w.designer, "Warm")
        .await
        .expect("request");
    claim(&w, &w.designer, Design, Utc::now()).await;
    let canvas = "https://claude.ai/artifact/abc";
    design_step(
        &w,
        &w.designer,
        wa,
        json!({"designReady": {"canvasUrl": canvas}}),
    )
    .await
    .expect("ready");

    // Ready but not approved: nothing to host.
    assert_eq!(
        claim(&w, &w.designer, Host, Utc::now()).await["contact"],
        Value::Null
    );
    design_step(&w, &fx.owner, wa, json!({"designApprove": true}))
        .await
        .expect("approve");
    // Only the designer takes it, and it comes with the canvas.
    assert_eq!(
        claim(&w, &w.other_agent, Host, Utc::now()).await["contact"],
        Value::Null
    );
    assert_eq!(
        claim(&w, &fx.owner, Host, Utc::now()).await["contact"],
        Value::Null
    );
    let taken = claim(&w, &w.designer, Host, Utc::now()).await;
    assert_eq!(taken["contact"]["id"], wa);
    assert_eq!(taken["contact"]["businessName"], "Acme Furniture");
    assert_eq!(taken["contact"]["designBrief"]["canvasUrl"], canvas);
    assert_eq!(taken["contact"]["designBrief"]["hostAttempts"], 1);
    assert!(taken["contact"]["designBrief"]["hostStartedAt"]
        .as_i64()
        .is_some());
    assert_eq!(
        claim(&w, &w.designer, Host, Utc::now()).await["contact"],
        Value::Null
    );
    // The design claim and the hosting claim are different queues.
    assert_eq!(
        claim(&w, &w.designer, Design, Utc::now()).await["contact"],
        Value::Null
    );

    // Another agent cannot report the site; the address must be https.
    let site = "https://acme.signalstory.co.za";
    let hosted = |url: &str| json!({"designHosted": {"siteUrl": url}});
    let refusal = rejection(design_step(&w, &w.other_agent, wa, hosted(site)).await);
    assert!(refusal.contains("only the designer"), "{refusal}");
    for bad in [
        "http://acme.signalstory.co.za",
        "acme.signalstory.co.za",
        "javascript:alert(1)",
        "https://user:pass@acme.signalstory.co.za",
        "",
    ] {
        let refusal = rejection(design_step(&w, &w.designer, wa, hosted(bad)).await);
        assert!(refusal.contains("siteUrl must be"), "{bad}: {refusal}");
    }
    assert_eq!(stage_of(fx, wa).await, "design_ready");

    // The designer reports a failure first: the lead stays Design Ready, the reason is stored,
    // the owners are told, and the hosting is not claimable again.
    let done = design_step(
        &w,
        &w.designer,
        wa,
        json!({"designHostFailed": {"reason": "Domain not set up"}}),
    )
    .await
    .expect("host failed");
    assert!(
        done.message.contains("hosting marked failed"),
        "{}",
        done.message
    );
    assert_eq!(stage_of(fx, wa).await, "design_ready");
    let brief = design_brief(fx, wa).await;
    assert_eq!(brief["hostFailedReason"], "Domain not set up");
    assert_eq!(brief["hostStartedAt"], Value::Null);
    let notices = design_notices(fx, "design_host_failed").await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(
        notices[0].0,
        "Hosting failed for Acme Furniture: Domain not set up"
    );
    assert!(mentions(&notices[0].1, &w.owner_hex()));
    for _ in 0..3 {
        assert_eq!(
            claim(&w, &w.designer, Host, Utc::now()).await["contact"],
            Value::Null
        );
    }
    // The owner approves again ("try again"): a fresh hosting run, claimable once more.
    design_step(&w, &fx.owner, wa, json!({"designApprove": true}))
        .await
        .expect("try again");
    let brief = design_brief(fx, wa).await;
    assert_eq!(brief["hostFailedReason"], Value::Null);
    assert_eq!(brief["hostAttempts"], 0);
    assert_eq!(design_notices(fx, "design_host_requested").await.len(), 2);
    let retaken = claim(&w, &w.designer, Host, Utc::now()).await;
    assert_eq!(retaken["contact"]["id"], wa);

    // The site goes live: Ready to Show, with the address and one notice to the owners.
    let done = design_step(&w, &w.designer, wa, hosted(&format!(" {site} ")))
        .await
        .expect("hosted");
    assert!(
        done.message.contains("site live, ready to show"),
        "{}",
        done.message
    );
    let view = contact_json_current_desktop(fx, wa).await;
    assert_eq!(view["stage"], "ready_to_show");
    assert_eq!(view["stageSetBy"], w.designer_hex());
    assert_eq!(view["designBrief"]["siteUrl"], site);
    assert!(view["designBrief"]["hostedAt"].as_i64().is_some());
    assert_eq!(view["designBrief"]["hostStartedAt"], Value::Null);
    let notices = design_notices(fx, "site_live").await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(
        notices[0].0,
        "Site live for Acme Furniture: https://acme.signalstory.co.za"
    );
    assert!(mentions(&notices[0].1, &w.owner_hex()));
    assert!(mentions(&notices[0].1, &w.admin_hex()));
    // It cannot be finished twice, and "shown" is set by hand afterwards.
    assert!(design_step(&w, &w.designer, wa, hosted(site))
        .await
        .is_err());
    fx.command(
        &fx.owner,
        KIND_WHATSAPP_CONTACT_UPDATE,
        update(wa, json!({"stage": "shown"})),
    )
    .await
    .expect("shown");
    assert_eq!(stage_of(fx, wa).await, "shown");
    // A booked call after "shown" moves it on; a reply does not (R1).
    assert_eq!(
        fx.deliver(
            APP_SECRET,
            &inbound(wa, "wamid.IN-DES-2", "Please send the link")
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(stage_of(fx, wa).await, "shown");
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn the_reconciler_tells_the_designer_again_releases_stale_claims_and_stops_after_three_tries()
{
    // GUARD: R9. Every limit is a stored timestamp, so `reconcile_in` is driven with a virtual
    // `now` and no sleeps, and it holds no state of its own: a relay restart changes nothing.
    // 1. Ten minutes unclaimed: tell the designer again, at most three times in all.
    // 2. Thirty minutes claimed: release the claim and tell again, counted in the same three.
    // 3. After three: `failedReason` and one `design_failed` notice, and then silence.
    use super::design::ClaimKind::{Design, Host};
    let w = design_world().await;
    let fx = &w.fx;
    let community = Some(fx.community());
    let t0 = Utc::now();
    let at = |minutes: i64| t0 + Duration::minutes(minutes);
    let reconcile = |minutes: i64| {
        let state = fx.state.clone();
        async move {
            super::design::reconcile_in(&state, at(minutes), community)
                .await
                .expect("reconcile")
        }
    };

    // (a) Never claimed.
    let wa = "27821230571";
    design_lead(&w, wa, "Acme Furniture").await;
    request_design(&w, wa, &w.designer, "Warm")
        .await
        .expect("request");
    assert_eq!(design_notices(fx, "design_requested").await.len(), 1);
    assert_eq!(reconcile(9).await.mentioned, 0, "nine minutes is not ten");
    assert_eq!(design_notices(fx, "design_requested").await.len(), 1);
    assert_eq!(reconcile(11).await.mentioned, 1);
    assert_eq!(design_notices(fx, "design_requested").await.len(), 2);
    assert_eq!(
        reconcile(15).await.mentioned,
        0,
        "not again four minutes later"
    );
    assert_eq!(reconcile(22).await.mentioned, 1);
    assert_eq!(design_notices(fx, "design_requested").await.len(), 3);
    let report = reconcile(26).await;
    assert_eq!((report.mentioned, report.exhausted.designs), (0, 0));
    // The third mention was ten minutes ago and still nobody claimed: the run fails.
    let report = reconcile(33).await;
    assert_eq!(report.exhausted.designs, 1);
    assert_eq!(report.mentioned, 0);
    let brief = design_brief(fx, wa).await;
    assert_eq!(
        brief["failedReason"],
        "Designer did not finish after 3 tries"
    );
    assert_eq!(stage_of(fx, wa).await, "approved_for_design");
    let failed = design_notices(fx, "design_failed").await;
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(
        failed[0].0,
        "Design failed for Acme Furniture: Designer did not finish after 3 tries"
    );
    assert!(mentions(&failed[0].1, &w.owner_hex()));
    // Silence from now on, and the failed lead is not claimable.
    for minutes in [40, 70, 200] {
        let report = reconcile(minutes).await;
        assert_eq!(
            (report.mentioned, report.exhausted.designs, report.noticed),
            (0, 0, 0),
            "{minutes}"
        );
    }
    assert_eq!(design_notices(fx, "design_requested").await.len(), 3);
    assert_eq!(design_notices(fx, "design_failed").await.len(), 1);
    assert_eq!(
        claim(&w, &w.designer, Design, at(300)).await["contact"],
        Value::Null
    );

    // (b) Claimed but never finished: the claim is released and the designer told again.
    let slow = "27821230572";
    design_lead(&w, slow, "Bolt Plumbing").await;
    request_design(&w, slow, &w.designer, "Blue")
        .await
        .expect("request");
    let first = claim(&w, &w.designer, Design, at(0)).await;
    assert_eq!(first["contact"]["id"], slow);
    let mentions_before = design_notices(fx, "design_requested").await.len();
    let report = reconcile(29).await;
    assert_eq!(report.mentioned, 0, "twenty nine minutes is not thirty");
    assert!(
        design_brief(fx, slow).await["startedAt"].as_i64().is_some(),
        "still claimed"
    );
    let report = reconcile(31).await;
    assert_eq!(report.mentioned, 1, "released and told again");
    assert_eq!(design_brief(fx, slow).await["startedAt"], Value::Null);
    assert_eq!(
        design_notices(fx, "design_requested").await.len(),
        mentions_before + 1
    );
    // The designer claims it again (attempt two); it goes stale again (the third mention).
    let second = claim(&w, &w.designer, Design, at(32)).await;
    assert_eq!(second["contact"]["designBrief"]["attempts"], 2);
    assert_eq!(reconcile(60).await.mentioned, 0);
    assert_eq!(reconcile(63).await.mentioned, 1);
    let third = claim(&w, &w.designer, Design, at(64)).await;
    assert_eq!(third["contact"]["designBrief"]["attempts"], 3);
    // Three claims and three mentions are the limit: the next stale claim fails the run.
    let report = reconcile(95).await;
    assert_eq!((report.mentioned, report.exhausted.designs), (0, 1));
    let brief = design_brief(fx, slow).await;
    assert_eq!(
        brief["failedReason"],
        "Designer did not finish after 3 tries"
    );
    assert_eq!(brief["startedAt"], Value::Null);
    assert_eq!(design_notices(fx, "design_failed").await.len(), 2);
    assert_eq!(
        claim(&w, &w.designer, Design, at(300)).await["contact"],
        Value::Null
    );

    // (c) The designer may not claim a fourth time even before the reconciler runs.
    let eager = "27821230573";
    design_lead(&w, eager, "Eager Foods").await;
    request_design(&w, eager, &w.designer, "Green")
        .await
        .expect("request");
    for (attempt, minutes) in [(1, 0), (2, 31), (3, 62)] {
        let taken = claim(&w, &w.designer, Design, at(minutes)).await;
        assert_eq!(taken["contact"]["designBrief"]["attempts"], attempt);
    }
    assert_eq!(
        claim(&w, &w.designer, Design, at(93)).await["contact"],
        Value::Null,
        "three claims are the limit, even for a stale claim"
    );

    // (d) Hosting has its own counters and limits.
    let host = "27821230574";
    design_lead(&w, host, "Host Motors").await;
    request_design(&w, host, &w.designer, "Red")
        .await
        .expect("request");
    claim(&w, &w.designer, Design, Utc::now()).await;
    // Nothing else of this designer waits, so that claim was the lead meant for hosting.
    design_step(
        &w,
        &w.designer,
        host,
        json!({"designReady": {"canvasUrl": "https://claude.ai/artifact/host-me"}}),
    )
    .await
    .expect("ready for hosting");
    assert_eq!(stage_of(fx, host).await, "design_ready");
    design_step(&w, &fx.owner, host, json!({"designApprove": true}))
        .await
        .expect("approve");
    let base = design_notices(fx, "design_host_requested").await.len();
    assert!(base >= 1);
    let t_approved = Utc::now();
    let at_host = |minutes: i64| t_approved + Duration::minutes(minutes);
    let reconcile_host = |minutes: i64| {
        let state = fx.state.clone();
        async move {
            super::design::reconcile_in(&state, at_host(minutes), community)
                .await
                .expect("reconcile hosting")
        }
    };
    assert_eq!(reconcile_host(9).await.mentioned, 0);
    assert_eq!(reconcile_host(11).await.mentioned, 1);
    assert_eq!(reconcile_host(22).await.mentioned, 1);
    assert_eq!(
        design_notices(fx, "design_host_requested").await.len(),
        base + 2
    );
    let report = reconcile_host(33).await;
    assert_eq!(report.exhausted.hostings, 1);
    let brief = design_brief(fx, host).await;
    assert_eq!(
        brief["hostFailedReason"],
        "Designer did not finish hosting after 3 tries"
    );
    assert_eq!(stage_of(fx, host).await, "design_ready");
    let failed = design_notices(fx, "design_host_failed").await;
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(
        failed[0].0,
        "Hosting failed for Host Motors: Designer did not finish hosting after 3 tries"
    );
    assert_eq!(
        claim(&w, &w.designer, Host, at_host(300)).await["contact"],
        Value::Null
    );
    let report = reconcile_host(60).await;
    assert_eq!((report.mentioned, report.exhausted.hostings), (0, 0));
}

#[tokio::test]
#[ignore = "requires disposable Postgres and Redis"]
async fn a_notice_that_could_not_be_posted_stays_queued_and_is_posted_later() {
    // GUARD: AGENTS.md rule 1, no catch-log-and-forget. With no Outreach channel to post in,
    // `design ready` still stores the result, the notice stays in `design_notice`, and the
    // reconciler posts it once the channel is back.
    use super::design::ClaimKind::Design;
    let w = design_world().await;
    let fx = &w.fx;
    let wa = "27821230581";
    design_lead(&w, wa, "Acme Furniture").await;
    request_design(&w, wa, &w.designer, "Warm")
        .await
        .expect("request");
    claim(&w, &w.designer, Design, Utc::now()).await;
    let channel = fx.outreach_channel().await;
    sqlx::query("UPDATE whatsapp_settings SET outreach_channel_id = NULL WHERE community_id = $1")
        .bind(fx.community().as_uuid())
        .execute(&fx.pool)
        .await
        .expect("take the channel away");

    let done = design_step(
        &w,
        &w.designer,
        wa,
        json!({"designReady": {"canvasUrl": "https://claude.ai/artifact/later"}}),
    )
    .await
    .expect("design ready without a channel");
    assert!(
        done.message.contains("will be tried again"),
        "{}",
        done.message
    );
    assert_eq!(
        stage_of(fx, wa).await,
        "design_ready",
        "the result is stored"
    );
    let pending: Option<String> = sqlx::query_scalar(
        "SELECT design_notice FROM whatsapp_contacts WHERE community_id = $1 AND wa_id = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(wa)
    .fetch_one(&fx.pool)
    .await
    .expect("pending notice");
    assert_eq!(pending.as_deref(), Some("design_ready"));

    // Still no channel a minute later: it is tried and stays queued, bounded by its tries.
    let t0 = Utc::now();
    let report =
        super::design::reconcile_in(&fx.state, t0 + Duration::seconds(61), Some(fx.community()))
            .await
            .expect("reconcile");
    assert_eq!(report.noticed, 1);
    let tries: i32 = sqlx::query_scalar(
        "SELECT design_notice_tries FROM whatsapp_contacts WHERE community_id = $1 AND wa_id = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(wa)
    .fetch_one(&fx.pool)
    .await
    .expect("tries");
    assert_eq!(tries, 2, "the immediate try and the reconciler's");
    // Not again within the minute.
    let report =
        super::design::reconcile_in(&fx.state, t0 + Duration::seconds(90), Some(fx.community()))
            .await
            .expect("reconcile");
    assert_eq!(report.noticed, 0);

    // The channel is back: the next pass posts it and clears it.
    sqlx::query("UPDATE whatsapp_settings SET outreach_channel_id = $2 WHERE community_id = $1")
        .bind(fx.community().as_uuid())
        .bind(channel)
        .execute(&fx.pool)
        .await
        .expect("give the channel back");
    let report =
        super::design::reconcile_in(&fx.state, t0 + Duration::seconds(130), Some(fx.community()))
            .await
            .expect("reconcile");
    assert_eq!(report.noticed, 1);
    let notices = design_notices(fx, "design_ready").await;
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert_eq!(
        notices[0].0,
        "Design ready for Acme Furniture: https://claude.ai/artifact/later"
    );
    assert!(mentions(&notices[0].1, &w.owner_hex()));
    let pending: Option<String> = sqlx::query_scalar(
        "SELECT design_notice FROM whatsapp_contacts WHERE community_id = $1 AND wa_id = $2",
    )
    .bind(fx.community().as_uuid())
    .bind(wa)
    .fetch_one(&fx.pool)
    .await
    .expect("pending notice");
    assert_eq!(pending, None, "posted once, then cleared");
    let report =
        super::design::reconcile_in(&fx.state, t0 + Duration::seconds(300), Some(fx.community()))
            .await
            .expect("reconcile");
    assert_eq!(report.noticed, 0);
    assert_eq!(design_notices(fx, "design_ready").await.len(), 1);
}
