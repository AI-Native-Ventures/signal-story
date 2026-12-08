//! Connect and disconnect a company's numbers, sync templates, track quality, and build the
//! status object the desktop shows. Adding, removing and listing further numbers is in
//! [`super::numbers`].

use std::collections::HashMap;
use std::sync::Arc;

use chrono::Utc;
use serde_json::{json, Value};
use uuid::Uuid;
use zeroize::Zeroizing;

use buzz_core::tenant::CommunityId;
use buzz_core::TenantContext;
pub use buzz_db::whatsapp::QUALITY_PAUSE_REASON;
use buzz_db::whatsapp::{
    NewWhatsappConnection, WhatsappConnection, WhatsappSettings, WhatsappTemplate,
    OWNER_PAUSE_REASON, PAYMENT_ERROR_CODES, PAYMENT_PAUSE_REASON, TOKEN_PAUSE_REASON,
};

use super::channel;
use super::graph::{GraphError, HealthEntity, PhoneInfo, WabaHealth};
use super::policy::{
    account_failure_for_code, account_retry_error_codes, default_template_title, hash_verify_token,
    render_template, sast_day_start, stored_template_params, template_slot_count,
};
use super::secrets::{self, SecretField};
use crate::state::AppState;

/// What the owner submits to connect a number. Never formatted.
pub struct ConnectInput {
    /// Permanent system-user access token.
    pub access_token: Zeroizing<String>,
    /// Meta phone number id.
    pub phone_number_id: String,
    /// WhatsApp business account id.
    pub waba_id: String,
    /// Meta app secret.
    pub app_secret: Zeroizing<String>,
}

impl std::fmt::Debug for ConnectInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectInput")
            .field("phone_number_id", &self.phone_number_id)
            .field("waba_id", &self.waba_id)
            .field("secrets", &"[REDACTED]")
            .finish()
    }
}

/// Why a connect or disconnect failed, with a stable code for the desktop.
#[derive(Debug, PartialEq, Eq)]
pub enum ConnectError {
    /// The relay has no key-encryption key configured.
    NotConfigured,
    /// The request was malformed.
    Invalid(String),
    /// The company already has a number connected.
    AlreadyConnected,
    /// Meta refused the token.
    TokenRejected,
    /// Meta could not be reached.
    GraphUnavailable,
    /// Meta refused to show the WhatsApp account: the system user has no access to it.
    WabaNotVisible,
    /// The company has no such number.
    NumberNotFound,
    /// Anything else; the text is for logs.
    Internal(String),
}

impl ConnectError {
    /// Machine readable code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotConfigured => "whatsapp_not_configured",
            Self::Invalid(_) => "whatsapp_invalid_input",
            Self::AlreadyConnected => "whatsapp_already_connected",
            Self::TokenRejected => "whatsapp_token_rejected",
            Self::GraphUnavailable => "whatsapp_graph_unavailable",
            Self::WabaNotVisible => "whatsapp_waba_not_visible",
            Self::NumberNotFound => "whatsapp_number_not_found",
            Self::Internal(_) => "whatsapp_internal",
        }
    }

    /// Plain message for the owner.
    pub fn message(&self) -> String {
        match self {
            Self::NotConfigured => "WhatsApp is not set up on this server yet. The server owner needs to add the account key.".into(),
            Self::Invalid(reason) => reason.clone(),
            Self::AlreadyConnected => "A WhatsApp number is already connected. Disconnect it first.".into(),
            Self::TokenRejected => "Meta rejected the access token or phone number id.".into(),
            Self::GraphUnavailable => "Meta did not answer. Try again in a minute.".into(),
            Self::WabaNotVisible => "Colony's Meta key cannot see that WhatsApp account. In Meta Business Settings, give the system user access to the account, then try again.".into(),
            Self::NumberNotFound => "That number is not connected.".into(),
            Self::Internal(_) => "Something went wrong on the server.".into(),
        }
    }
}

fn digits_only(value: &str, field: &str) -> Result<String, ConnectError> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 32 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ConnectError::Invalid(format!(
            "{field} must be digits only"
        )));
    }
    Ok(trimmed.to_string())
}

/// A trimmed access token, or the reason it is refused.
pub fn clean_access_token(value: &str) -> Result<Zeroizing<String>, ConnectError> {
    let token = value.trim();
    if token.is_empty() || token.len() > 1024 || token.chars().any(char::is_whitespace) {
        return Err(ConnectError::Invalid(
            "accessToken is missing or malformed".into(),
        ));
    }
    Ok(Zeroizing::new(token.to_string()))
}

/// A trimmed app secret, or the reason it is refused.
pub fn clean_app_secret(value: &str) -> Result<Zeroizing<String>, ConnectError> {
    let secret = value.trim();
    if secret.is_empty() || secret.len() > 256 || secret.chars().any(char::is_whitespace) {
        return Err(ConnectError::Invalid(
            "appSecret is missing or malformed".into(),
        ));
    }
    Ok(Zeroizing::new(secret.to_string()))
}

/// A WhatsApp account id or phone number id: digits only.
pub fn clean_meta_id(value: &str, field: &str) -> Result<String, ConnectError> {
    digits_only(value, field)
}

/// Validate and trim the submitted fields.
pub fn validate_input(
    access_token: &str,
    phone_number_id: &str,
    waba_id: &str,
    app_secret: &str,
) -> Result<ConnectInput, ConnectError> {
    Ok(ConnectInput {
        access_token: clean_access_token(access_token)?,
        phone_number_id: digits_only(phone_number_id, "phoneNumberId")?,
        waba_id: digits_only(waba_id, "wabaId")?,
        app_secret: clean_app_secret(app_secret)?,
    })
}

/// The webhook URL Meta is pointed at.
pub fn webhook_url(state: &AppState, tenant: &TenantContext, connection_id: Uuid) -> String {
    let scheme = if state.config.relay_url.trim_start().starts_with("wss://") {
        "https"
    } else {
        "http"
    };
    format!(
        "{scheme}://{}/hooks/whatsapp/{connection_id}",
        tenant.host()
    )
}

/// Open only the sealed access token of a connection.
pub fn open_access_token(
    kek: &[u8; 32],
    community: Uuid,
    connection: &WhatsappConnection,
) -> Result<Zeroizing<String>, String> {
    secrets::open(
        kek,
        &connection.kek_id,
        community,
        connection.id,
        SecretField::AccessToken,
        &connection.sealed_token,
        &connection.token_nonce,
    )
    .map_err(|error| error.to_string())
}

/// Open only the sealed app secret used to authenticate incoming webhooks.
pub fn open_app_secret(
    kek: &[u8; 32],
    community: Uuid,
    connection: &WhatsappConnection,
) -> Result<Zeroizing<String>, String> {
    secrets::open(
        kek,
        &connection.kek_id,
        community,
        connection.id,
        SecretField::AppSecret,
        &connection.sealed_app_secret,
        &connection.app_secret_nonce,
    )
    .map_err(|error| error.to_string())
}

/// Open both sealed secrets of a connection.
pub fn open_secrets(
    kek: &[u8; 32],
    community: Uuid,
    connection: &WhatsappConnection,
) -> Result<(Zeroizing<String>, Zeroizing<String>), String> {
    let token = open_access_token(kek, community, connection)?;
    let app_secret = open_app_secret(kek, community, connection)?;
    Ok((token, app_secret))
}

/// Why wiring one number to Meta failed.
pub(super) enum WireError {
    /// The company already has this phone number.
    AlreadyConnected,
    /// A Graph call failed.
    Graph(GraphError),
    /// Anything else; the text is for logs.
    Internal(String),
}

impl From<WireError> for ConnectError {
    fn from(error: WireError) -> Self {
        match error {
            WireError::AlreadyConnected => Self::AlreadyConnected,
            WireError::Graph(GraphError::Unavailable(_)) => Self::GraphUnavailable,
            WireError::Graph(GraphError::Rejected { .. }) => Self::TokenRejected,
            WireError::Internal(reason) => Self::Internal(reason),
        }
    }
}

/// What wiring one number needs.
pub(super) struct WireInput<'a> {
    /// Access token for the number's account.
    pub token: &'a str,
    /// Meta app secret that signs the number's webhooks.
    pub app_secret: &'a str,
    /// Meta phone number id.
    pub phone_number_id: &'a str,
    /// WhatsApp business account id of the number.
    pub waba_id: &'a str,
}

/// Seal the secrets, store one number, point Meta's webhook for it at its own URL and, when
/// asked, subscribe the app to its account. A failure removes only this number's row: the
/// company's other numbers are never touched.
pub(super) async fn wire_number(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    actor: &nostr::PublicKey,
    kek: &[u8; 32],
    input: &WireInput<'_>,
    info: &PhoneInfo,
    subscribe: bool,
) -> Result<Uuid, WireError> {
    let community = tenant.community();
    let connection_id = Uuid::new_v4();
    let verify_token = hex::encode(rand::random::<[u8; 32]>());
    let sealed_token = secrets::seal(
        kek,
        *community.as_uuid(),
        connection_id,
        SecretField::AccessToken,
        input.token,
    )
    .map_err(|error| WireError::Internal(error.to_string()))?;
    let sealed_secret = secrets::seal(
        kek,
        *community.as_uuid(),
        connection_id,
        SecretField::AppSecret,
        input.app_secret,
    )
    .map_err(|error| WireError::Internal(error.to_string()))?;
    let new_connection = NewWhatsappConnection {
        id: connection_id,
        phone_number_id: input.phone_number_id.to_string(),
        waba_id: input.waba_id.to_string(),
        display_phone_number: info.display_phone_number.clone(),
        verified_name: info.verified_name.clone(),
        quality_rating: info
            .quality_rating
            .clone()
            .unwrap_or_else(|| "UNKNOWN".to_string()),
        phone_status: info.status.clone(),
        kek_id: secrets::kek_id(kek),
        sealed_token: sealed_token.ciphertext,
        token_nonce: sealed_token.nonce.to_vec(),
        sealed_app_secret: sealed_secret.ciphertext,
        app_secret_nonce: sealed_secret.nonce.to_vec(),
        verify_token_hash: hash_verify_token(&verify_token).to_vec(),
        created_by: actor.to_bytes().to_vec(),
    };
    // The row exists before Meta is told about the URL: Meta verifies the callback with a
    // GET while the override is being set.
    let inserted = state
        .db
        .whatsapp_insert_connection(community, &new_connection)
        .await
        .map_err(|error| WireError::Internal(error.to_string()))?;
    if !inserted {
        return Err(WireError::AlreadyConnected);
    }

    let callback = webhook_url(state, tenant, connection_id);
    let wiring = async {
        state
            .whatsapp_graph
            .set_webhook_override(input.token, input.phone_number_id, &callback, &verify_token)
            .await?;
        if subscribe {
            state
                .whatsapp_graph
                .subscribe_app(input.token, input.waba_id)
                .await?;
        }
        Ok::<(), GraphError>(())
    }
    .await;
    if let Err(error) = wiring {
        // Roll back so a half-wired number is never left behind. Only this number's row goes.
        if let Err(db_error) = state
            .db
            .whatsapp_remove_connection(community, connection_id)
            .await
        {
            tracing::error!("whatsapp number rollback failed: {db_error}");
        }
        return Err(WireError::Graph(error));
    }
    Ok(connection_id)
}

/// Connect a company's first number.
pub async fn connect(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    actor: &nostr::PublicKey,
    input: ConnectInput,
) -> Result<Value, ConnectError> {
    let community = tenant.community();
    let Some(kek) = state.config.accounts.account_kek() else {
        return Err(ConnectError::NotConfigured);
    };
    let existing = state
        .db
        .whatsapp_get_connection(community)
        .await
        .map_err(|error| ConnectError::Internal(error.to_string()))?;
    if existing.is_some() {
        return Err(ConnectError::AlreadyConnected);
    }

    let info = match state
        .whatsapp_graph
        .get_phone_info(&input.access_token, &input.phone_number_id)
        .await
    {
        Ok(info) => info,
        Err(GraphError::Unavailable(_)) => return Err(ConnectError::GraphUnavailable),
        Err(GraphError::Rejected { .. }) => return Err(ConnectError::TokenRejected),
    };

    let connection_id = wire_number(
        state,
        tenant,
        actor,
        kek,
        &WireInput {
            token: &input.access_token,
            app_secret: &input.app_secret,
            phone_number_id: &input.phone_number_id,
            waba_id: &input.waba_id,
        },
        &info,
        true,
    )
    .await?;

    let actor_bytes = actor.to_bytes();
    if let Err(error) = channel::ensure_outreach_channel(state, tenant, &actor_bytes).await {
        tracing::error!("whatsapp outreach channel setup failed: {error}");
        return Err(ConnectError::Internal(error));
    }
    for code in ["token_expired", "number_disconnected"] {
        if let Err(error) = state.db.whatsapp_clear_issue(community, code).await {
            tracing::warn!("whatsapp issue clear failed: {error}");
        }
    }
    apply_phone_info(state, tenant, connection_id, &info).await;
    if let Ok(Some(stored)) = state
        .db
        .whatsapp_get_connection_by_id(community, connection_id)
        .await
    {
        check_waba_health(state, tenant, &stored, &input.access_token).await;
    }
    if let Err(error) =
        sync_waba_templates(state, tenant, &input.waba_id, &input.access_token).await
    {
        tracing::warn!("whatsapp template sync after connect failed: {error}");
        let _ = state
            .db
            .whatsapp_set_issue(community, "template_sync", &error, Utc::now())
            .await;
    }
    channel::post_notice(state, tenant, "connected", "WhatsApp number connected.").await;
    status_view(state, tenant)
        .await
        .map_err(ConnectError::Internal)
}

/// Disconnect: remove every number's webhook override and delete the sealed secrets.
pub async fn disconnect(
    state: &Arc<AppState>,
    tenant: &TenantContext,
) -> Result<Value, ConnectError> {
    let community = tenant.community();
    let connections = state
        .db
        .whatsapp_list_connections(community)
        .await
        .map_err(|error| ConnectError::Internal(error.to_string()))?;
    if !connections.is_empty() {
        for connection in &connections {
            clear_override_best_effort(state, community, connection).await;
        }
        state
            .db
            .whatsapp_delete_connection(community)
            .await
            .map_err(|error| ConnectError::Internal(error.to_string()))?;
        channel::post_notice(
            state,
            tenant,
            "disconnected",
            "WhatsApp number disconnected.",
        )
        .await;
    }
    status_view(state, tenant)
        .await
        .map_err(ConnectError::Internal)
}

/// Ask Meta to stop calling a number's webhook override. A failure is logged and never stops a
/// removal: the row and its secrets must go either way.
pub(super) async fn clear_override_best_effort(
    state: &Arc<AppState>,
    community: CommunityId,
    connection: &WhatsappConnection,
) {
    let Some(kek) = state.config.accounts.account_kek() else {
        return;
    };
    match open_secrets(kek, *community.as_uuid(), connection) {
        Ok((token, _)) => {
            if let Err(error) = state
                .whatsapp_graph
                .clear_webhook_override(&token, &connection.phone_number_id)
                .await
            {
                tracing::warn!("whatsapp webhook override removal failed: {error}");
            }
        }
        Err(error) => {
            tracing::warn!("whatsapp removal could not open the token: {error}")
        }
    }
}

/// Fetch every connected account's approved templates and store them. Returns how many
/// templates Meta listed in total. Each account is synced on its own, so one account's failure
/// never costs another account its templates; the first failure is returned after all ran.
pub async fn sync_templates(
    state: &Arc<AppState>,
    tenant: &TenantContext,
) -> Result<usize, String> {
    let community = tenant.community();
    let kek = state
        .config
        .accounts
        .account_kek()
        .ok_or_else(|| "the account key is not configured".to_string())?;
    let connections = state
        .db
        .whatsapp_list_connections(community)
        .await
        .map_err(|error| error.to_string())?;
    if connections.is_empty() {
        return Err("no WhatsApp number is connected".to_string());
    }
    let mut seen = std::collections::HashSet::new();
    let mut total = 0;
    let mut first_error = None;
    for connection in &connections {
        if !seen.insert(connection.waba_id.clone()) {
            continue;
        }
        let result = match open_access_token(kek, *community.as_uuid(), connection) {
            Ok(token) => sync_waba_templates(state, tenant, &connection.waba_id, &token).await,
            Err(error) => Err(error),
        };
        match result {
            Ok(count) => total += count,
            Err(error) => {
                first_error.get_or_insert(error);
            }
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(total),
    }
}

/// Fetch ONE WhatsApp account's approved templates and store them. Other accounts' templates
/// are left alone. Returns how many Meta listed.
pub(super) async fn sync_waba_templates(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    waba_id: &str,
    token: &str,
) -> Result<usize, String> {
    let community = tenant.community();
    let remote = state
        .whatsapp_graph
        .list_templates(token, waba_id)
        .await
        .map_err(|error| match error {
            GraphError::Rejected { .. } => "Meta rejected the template request".to_string(),
            GraphError::Unavailable(_) => "Meta did not answer the template request".to_string(),
        })?;
    let templates: Vec<WhatsappTemplate> = remote
        .into_iter()
        .map(|template| WhatsappTemplate {
            title: default_template_title(&template.name, &template.body),
            title_custom: false,
            proposed_title: None,
            slots: i32::try_from(template_slot_count(&template.body)).unwrap_or(0),
            name: template.name,
            language: template.language,
            category: template.category,
            status: template.status,
            body: template.body,
            buttons: template.buttons,
            waba_ids: Vec::new(),
        })
        .collect();
    let count = templates.len();
    state
        .db
        .whatsapp_replace_templates(community, waba_id, &templates, Utc::now())
        .await
        .map_err(|error| error.to_string())?;
    let all = state
        .db
        .whatsapp_list_templates(community)
        .await
        .map_err(|error| error.to_string())?;
    refresh_unsent_template_text(state, community, &all).await?;
    let _ = state
        .db
        .whatsapp_clear_issue(community, "template_sync")
        .await;
    Ok(count)
}

/// Unsent template messages read per page while their text is refreshed.
const UNSENT_TEXT_PAGE: i64 = 500;
/// Pages read in one sync. Past it the sync fails instead of leaving later messages stale.
const UNSENT_TEXT_MAX_PAGES: usize = 200;

/// Give every template message that has not reached Meta yet the wording its template has now.
///
/// A message stores the text it was prepared with, while Meta fills in whatever the template
/// says when it is sent. After a template is edited at Meta the two differ, and the queue and
/// the later chat record would show words the person never received. Every sync compares each
/// unsent message with its template, so a sync that failed part way is repaired by the next.
async fn refresh_unsent_template_text(
    state: &Arc<AppState>,
    community: CommunityId,
    templates: &[WhatsappTemplate],
) -> Result<u64, String> {
    let bodies: HashMap<(&str, &str), &str> = templates
        .iter()
        .map(|template| {
            (
                (template.name.as_str(), template.language.as_str()),
                template.body.as_str(),
            )
        })
        .collect();
    let mut changed = 0;
    let mut after = None;
    for _ in 0..UNSENT_TEXT_MAX_PAGES {
        let page = state
            .db
            .whatsapp_unsent_template_messages(community, after, UNSENT_TEXT_PAGE)
            .await
            .map_err(|error| error.to_string())?;
        let fresh: Vec<(Uuid, String)> = page
            .iter()
            .filter_map(|message| {
                let body = bodies.get(&(
                    message.template_name.as_str(),
                    message.template_language.as_str(),
                ))?;
                // A message whose parameters no longer fit the template keeps its text.
                let text = render_template(body, &stored_template_params(&message.params)).ok()?;
                (text != message.body).then_some((message.id, text))
            })
            .collect();
        changed += state
            .db
            .whatsapp_set_unsent_template_text(community, &fresh)
            .await
            .map_err(|error| error.to_string())?;
        if i64::try_from(page.len()).unwrap_or(i64::MAX) < UNSENT_TEXT_PAGE {
            return Ok(changed);
        }
        after = page.last().map(|message| message.id);
    }
    Err("too many unsent template messages to refresh in one sync".to_string())
}

/// Ask Meta about every number and apply quality and connection state. One number's failure
/// never stops the others being read; the first failure is returned after all ran.
pub async fn refresh_phone_info(
    state: &Arc<AppState>,
    tenant: &TenantContext,
) -> Result<(), String> {
    refresh_numbers(state, tenant, None).await
}

/// [`refresh_phone_info`] for the numbers of one WhatsApp account only (Meta's phone, quality,
/// name and account updates name the account, not the number).
pub async fn refresh_waba_phone_info(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    waba_id: &str,
) -> Result<(), String> {
    refresh_numbers(state, tenant, Some(waba_id)).await
}

async fn refresh_numbers(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    waba_id: Option<&str>,
) -> Result<(), String> {
    let community = tenant.community();
    let Some(kek) = state.config.accounts.account_kek() else {
        return Ok(());
    };
    let connections = state
        .db
        .whatsapp_list_connections(community)
        .await
        .map_err(|error| error.to_string())?;
    let mut first_error = None;
    for connection in connections
        .iter()
        .filter(|connection| waba_id.is_none_or(|waba| connection.waba_id == waba))
    {
        if let Err(error) = refresh_connection_info(state, tenant, kek, connection).await {
            first_error.get_or_insert(error);
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Ask Meta about ONE number and apply what it says to that number only.
async fn refresh_connection_info(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    kek: &[u8; 32],
    connection: &WhatsappConnection,
) -> Result<(), String> {
    let community = tenant.community();
    let (token, _) = open_secrets(kek, *community.as_uuid(), connection)?;
    match state
        .whatsapp_graph
        .get_phone_info(&token, &connection.phone_number_id)
        .await
    {
        Ok(info) => {
            // The token works again, so its stop and its issue are over. Another number's
            // stop is never read or written here.
            let _ = state
                .db
                .whatsapp_clear_number_issue(community, connection.id, "token_expired")
                .await;
            if connection.token_paused {
                let _ = state
                    .db
                    .whatsapp_set_number_token_paused(community, connection.id, false)
                    .await;
            }
            apply_phone_info(state, tenant, connection.id, &info).await;
            check_waba_health(state, tenant, connection, &token).await;
            Ok(())
        }
        Err(GraphError::Rejected {
            code: Some(190 | 102),
            ..
        }) => {
            note_token_expired(state, tenant, connection).await;
            Ok(())
        }
        Err(error) => Err(error.to_string()),
    }
}

/// One number's access token no longer works: show it and stop sending from that number.
pub async fn note_token_expired(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    connection: &WhatsappConnection,
) {
    let community = tenant.community();
    let before = state.db.whatsapp_ensure_settings(community).await.ok();
    let already = before
        .as_ref()
        .is_some_and(|settings| has_number_issue(&settings.issues, "token_expired", connection.id));
    let _ = state
        .db
        .whatsapp_set_number_issue(
            community,
            connection.id,
            "token_expired",
            TOKEN_PAUSE_REASON,
            Utc::now(),
        )
        .await;
    let _ = state
        .db
        .whatsapp_set_number_token_paused(community, connection.id, true)
        .await;
    if !already {
        channel::post_notice(state, tenant, "token_expired", TOKEN_PAUSE_REASON).await;
    }
}

/// `true` when the issues array has an entry with this code.
pub fn has_issue(issues: &Value, code: &str) -> bool {
    issues.as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item.get("code").and_then(Value::as_str) == Some(code))
    })
}

/// `true` when the issues array has an entry with this code for this number.
pub fn has_number_issue(issues: &Value, code: &str, connection_id: Uuid) -> bool {
    issues.as_array().is_some_and(|items| {
        items.iter().any(|item| {
            item.get("code").and_then(Value::as_str) == Some(code)
                && item_connection_id(item) == Some(connection_id)
        })
    })
}

/// The number an issue entry names, if it names one.
fn item_connection_id(item: &Value) -> Option<Uuid> {
    item.get("connectionId")
        .and_then(Value::as_str)
        .and_then(|id| Uuid::parse_str(id).ok())
}

/// The issue codes currently shown for ONE number.
pub fn number_issue_codes(issues: &Value, connection_id: Uuid) -> Vec<String> {
    issues
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter(|item| item_connection_id(item) == Some(connection_id))
                .filter_map(|item| item.get("code").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// What a quality reading means for one number.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct QualityActions {
    /// Issues to show: `(code, message)`.
    pub set_issues: Vec<(&'static str, String)>,
    /// Issues that are resolved.
    pub clear_issues: Vec<&'static str>,
    /// `Some(true)` stop sending, `Some(false)` resume, `None` leave as is.
    pub pause: Option<bool>,
    /// Notices to post (only for issues that are new).
    pub notify: Vec<(&'static str, String)>,
}

/// Pure decision from a quality reading. RED stops sending by itself; a later better
/// reading resumes only a pause that quality caused.
pub fn plan_quality(
    quality: &str,
    phone_status: Option<&str>,
    quality_paused: bool,
    current_issue_codes: &[&str],
) -> QualityActions {
    let mut actions = QualityActions::default();
    let new = |code: &str| !current_issue_codes.contains(&code);
    let paused_by_quality = quality_paused;
    match quality.to_ascii_uppercase().as_str() {
        "RED" => {
            let message = QUALITY_PAUSE_REASON.to_string();
            if new("quality_red") {
                actions.notify.push(("quality_red", message.clone()));
            }
            actions.set_issues.push(("quality_red", message));
            actions.clear_issues.push("quality_yellow");
            actions.pause = Some(true);
        }
        "YELLOW" => {
            let message =
                "Quality rating is YELLOW. Send fewer messages and watch replies.".to_string();
            if new("quality_yellow") {
                actions.notify.push(("quality_yellow", message.clone()));
            }
            actions.set_issues.push(("quality_yellow", message));
            actions.clear_issues.push("quality_red");
            if paused_by_quality {
                actions.pause = Some(false);
            }
        }
        _ => {
            actions.clear_issues.push("quality_red");
            actions.clear_issues.push("quality_yellow");
            if paused_by_quality {
                actions.pause = Some(false);
            }
        }
    }
    let disconnected = phone_status
        .map(str::trim)
        .is_some_and(|status| !status.is_empty() && !status.eq_ignore_ascii_case("CONNECTED"));
    if disconnected {
        let message = "Meta reports the number is not connected.".to_string();
        if new("number_disconnected") {
            actions
                .notify
                .push(("number_disconnected", message.clone()));
        }
        actions.set_issues.push(("number_disconnected", message));
    } else {
        actions.clear_issues.push("number_disconnected");
    }
    actions
}

/// Store Meta's reading of ONE number and apply the quality plan to that number only. Another
/// number's quality pause and issues are never read or written here, so a GREEN reading of one
/// number cannot lift another number's RED stop.
pub async fn apply_phone_info(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    connection_id: Uuid,
    info: &PhoneInfo,
) {
    let community = tenant.community();
    let quality = info
        .quality_rating
        .clone()
        .unwrap_or_else(|| "UNKNOWN".to_string());
    if let Err(error) = state
        .db
        .whatsapp_update_phone_info(
            community,
            connection_id,
            info.display_phone_number.as_deref(),
            info.verified_name.as_deref(),
            &quality,
            info.status.as_deref(),
        )
        .await
    {
        tracing::warn!("whatsapp phone info update failed: {error}");
        return;
    }
    let Ok(settings) = state.db.whatsapp_ensure_settings(community).await else {
        return;
    };
    let Ok(Some(connection)) = state
        .db
        .whatsapp_get_connection_by_id(community, connection_id)
        .await
    else {
        return;
    };
    let codes = number_issue_codes(&settings.issues, connection_id);
    let code_refs: Vec<&str> = codes.iter().map(String::as_str).collect();
    let plan = plan_quality(
        &quality,
        info.status.as_deref(),
        connection.quality_paused,
        &code_refs,
    );
    for (code, message) in &plan.set_issues {
        let _ = state
            .db
            .whatsapp_set_number_issue(community, connection_id, code, message, Utc::now())
            .await;
    }
    for code in &plan.clear_issues {
        let _ = state
            .db
            .whatsapp_clear_number_issue(community, connection_id, code)
            .await;
    }
    if let Some(paused) = plan.pause {
        let _ = state
            .db
            .whatsapp_set_number_quality_paused(community, connection_id, paused)
            .await;
    }
    for (code, message) in &plan.notify {
        channel::post_notice(state, tenant, code, message).await;
    }
}

/// What Meta's account health means for one number.
#[derive(Debug, PartialEq, Eq)]
pub enum HealthPlan {
    /// Nothing blocks the number (available, or only limited).
    Clear,
    /// Sending is blocked by a payment problem (141006 or 131042). The text is Meta's.
    Payment(String),
    /// Sending is blocked for another reason. The text is Meta's.
    Blocked(String),
}

/// Read one number's health from its account's report. Only the account entity and this
/// number's own phone entity count: another number's block never stops this one. A limited
/// account still sends, so it is `Clear`.
pub fn plan_health(health: &WabaHealth, phone_number_id: &str) -> HealthPlan {
    let relevant: Vec<&HealthEntity> = health
        .entities
        .iter()
        .filter(|entity| {
            entity.can_send_message == "BLOCKED"
                && (entity.entity_type != "PHONE_NUMBER" || entity.id == phone_number_id)
        })
        .collect();
    if relevant.is_empty() {
        // A blocked account with no detail at all is still a block.
        if health.can_send_message == "BLOCKED" && health.entities.is_empty() {
            return HealthPlan::Blocked("Meta blocked sending from this WhatsApp account.".into());
        }
        return HealthPlan::Clear;
    }
    let errors: Vec<_> = relevant
        .iter()
        .flat_map(|entity| entity.errors.iter())
        .collect();
    if let Some(error) = errors
        .iter()
        .find(|error| PAYMENT_ERROR_CODES.contains(&error.code.to_string().as_str()))
    {
        let text = error.description.trim();
        return HealthPlan::Payment(if text.is_empty() {
            PAYMENT_PAUSE_REASON.to_string()
        } else {
            text.to_string()
        });
    }
    let text = errors
        .iter()
        .map(|error| error.description.trim())
        .find(|text| !text.is_empty())
        .unwrap_or("Meta blocked sending from this WhatsApp account.");
    HealthPlan::Blocked(text.to_string())
}

/// Read the account health of one number and apply it to that number only. A health read that
/// fails changes nothing: the state stays as it was until the next read.
pub(super) async fn check_waba_health(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    connection: &WhatsappConnection,
    token: &str,
) {
    let community = tenant.community();
    let health = match state
        .whatsapp_graph
        .get_waba_health(token, &connection.waba_id)
        .await
    {
        Ok(health) => health,
        Err(error) => {
            tracing::warn!(connection = %connection.id, "whatsapp health read failed: {error}");
            return;
        }
    };
    let (payment, other, detail) = match plan_health(&health, &connection.phone_number_id) {
        HealthPlan::Clear => (false, false, None),
        HealthPlan::Payment(text) => (true, false, Some(text)),
        HealthPlan::Blocked(text) => (false, true, Some(text)),
    };
    if payment == connection.health_payment
        && other == connection.health_meta
        && detail == connection.health_detail
    {
        return;
    }
    if let Err(error) = state
        .db
        .whatsapp_set_number_health(community, connection.id, payment, other, detail.as_deref())
        .await
    {
        tracing::warn!("whatsapp health write failed: {error}");
        return;
    }
    if payment && !connection.health_payment {
        let label = connection
            .display_phone_number
            .as_deref()
            .unwrap_or("A WhatsApp number");
        channel::post_notice(
            state,
            tenant,
            "payment_blocked",
            &format!(
                "{label} cannot send yet: add a payment method in Meta. Sending resumes by itself."
            ),
        )
        .await;
    }
}

/// One template as the contract shows it.
pub fn template_json(template: &WhatsappTemplate) -> Value {
    json!({
        "title": template.title,
        "name": template.name,
        "proposedTitle": template.proposed_title,
        "titleCustom": template.title_custom,
        "language": template.language,
        "category": template.category,
        "status": template.status,
        "body": template.body,
        "slots": template.slots,
        "buttons": template.buttons,
        "wabaIds": template.waba_ids,
    })
}

/// Meta's quality reading as the contract shows it: `GREEN`, `YELLOW` or `RED`. Anything else
/// (Meta's `UNKNOWN`, a number not rated yet) is `None`, because the desktop refuses every other
/// word.
pub fn normalize_quality(raw: Option<&str>) -> Option<&'static str> {
    match raw?.trim().to_ascii_uppercase().as_str() {
        "GREEN" => Some("GREEN"),
        "YELLOW" => Some("YELLOW"),
        "RED" => Some("RED"),
        _ => None,
    }
}

/// Why the whole company is stopped, or `None` while any number can send. The owner's "pause
/// all" stops everything; otherwise the company only counts as stopped when every number is
/// stopped by its own pause, and the reason is the oldest number's.
pub fn company_pause_reason(
    settings: &WhatsappSettings,
    connections: &[WhatsappConnection],
) -> Option<String> {
    if settings.send_paused {
        return Some(
            settings
                .pause_reason
                .clone()
                .unwrap_or_else(|| OWNER_PAUSE_REASON.to_string()),
        );
    }
    if connections.is_empty() || connections.iter().any(WhatsappConnection::can_send) {
        return None;
    }
    connections
        .first()
        .and_then(WhatsappConnection::pause_detail)
}

/// Where Meta shows a number's quality rating.
const QUALITY_FIX_URL: &str = "https://business.facebook.com/latest/whatsapp_manager/phone_numbers";

/// What the notice at the top of Outreach says about sending right now.
///
/// A stored account refusal is the reason only until the owner asks to resume. After that the
/// automatic stop is off and the record merely waits for Meta to accept a send. That cannot
/// happen while another stop holds the queue, so the record must not be shown as the cause. A
/// RED quality stop is named as itself: it lifts without any owner action. The first number
/// with a refusal is the one shown; the numbers that still send are not part of the notice.
fn send_health_view(
    settings: &WhatsappSettings,
    connections: &[WhatsappConnection],
    waiting: i64,
) -> Option<Value> {
    for connection in connections {
        let refusal_is_current =
            connection.meta_paused || connection.account_health_resume_requested_at.is_none();
        let refusal = connection
            .account_health_code
            .as_deref()
            .filter(|_| refusal_is_current)
            .and_then(|code| account_failure_for_code(Some(code)).map(|failure| (code, failure)));
        if let Some((code, failure)) = refusal {
            return Some(json!({
                "code": code,
                "connectionId": connection.id.to_string(),
                "message": failure.summary(),
                "banner": failure.health_banner(waiting),
                "fixSteps": failure.fix_steps(),
                "fixUrl": failure.fix_url(),
                "at": connection.account_health_at.map(|at| at.to_rfc3339()),
                "paused": settings.send_paused || connection.is_paused(),
                "resumeRequestedAt": connection.account_health_resume_requested_at.map(|at| at.to_rfc3339()),
                "waitingCount": waiting,
            }));
        }
    }
    connections
        .iter()
        .find(|connection| connection.quality_paused)
        .map(|connection| quality_stop_view(settings, connection, waiting))
}

/// The notice for a stop caused only by Meta's RED quality rating.
fn quality_stop_view(
    settings: &WhatsappSettings,
    connection: &WhatsappConnection,
    waiting: i64,
) -> Value {
    let next = if settings.owner_paused || connection.owner_paused {
        "They stay queued until the rating improves and you resume sending."
    } else {
        "Sending starts again by itself when the rating improves."
    };
    json!({
        "code": "quality_red",
        "connectionId": connection.id.to_string(),
        "message": "Meta's rating follows how people reacted to your messages over the last 7 days. Blocks and reports lower it.",
        "banner": format!(
            "WhatsApp is not sending. Meta rates this number's quality as low (RED). Nothing was lost: {waiting} messages are waiting. {next}"
        ),
        "fixSteps": [
            "Open WhatsApp Manager, then Phone numbers, to see the rating.",
            "The rating is checked regularly, and this stop lifts by itself when it leaves RED.",
        ],
        "fixUrl": QUALITY_FIX_URL,
        "at": Value::Null,
        "paused": settings.send_paused || connection.is_paused(),
        "resumeRequestedAt": Value::Null,
        // No account refusal waits for a resume, so the desktop offers no resume action.
        "waitingCount": 0,
    })
}

/// One entry of the status `numbers` array.
fn number_view(
    settings: &WhatsappSettings,
    connection: &WhatsappConnection,
    new_chats_today: i64,
    templates_approved: usize,
) -> Value {
    // The owner's "pause all" reads as an owner pause on every number that has no stop of its own.
    let (kind, detail) = match connection.pause_kind() {
        Some(kind) => (Some(kind), connection.pause_detail()),
        None if settings.send_paused => (
            Some("owner"),
            Some(
                settings
                    .pause_reason
                    .clone()
                    .unwrap_or_else(|| OWNER_PAUSE_REASON.to_string()),
            ),
        ),
        None => (None, None),
    };
    json!({
        "connectionId": connection.id.to_string(),
        "displayPhoneNumber": connection.display_phone_number,
        "verifiedName": connection.verified_name,
        "wabaId": connection.waba_id,
        "quality": normalize_quality(Some(&connection.quality_rating)),
        "phoneStatus": connection.phone_status,
        "sending": kind.is_none(),
        "pauseReason": kind,
        "pauseDetail": detail,
        "newChatsSentToday": new_chats_today,
        "templatesApproved": templates_approved,
        "dailyNewChatCap": connection.daily_new_chat_cap,
        "newChatsLeftToday": (i64::from(connection.daily_new_chat_cap) - new_chats_today).max(0),
    })
}

/// The cap older desktops show: the sum of the caps of the numbers that can send. When no
/// number can send it is the sum over every number, so the figure never drops to a misleading
/// 0, and a company with no number shows its own setting.
pub fn total_daily_cap(settings: &WhatsappSettings, connections: &[WhatsappConnection]) -> i64 {
    if connections.is_empty() {
        return i64::from(settings.daily_new_chat_cap);
    }
    let any_sending = connections.iter().any(WhatsappConnection::can_send);
    connections
        .iter()
        .filter(|connection| !any_sending || connection.can_send())
        .map(|connection| i64::from(connection.daily_new_chat_cap))
        .sum()
}

/// The merged template list with, for each template, the numbers whose account has it and what
/// Meta says there: `numbers: [{connectionId, status}]`. A number that is not listed does not
/// have the template. Older desktops ignore the field.
pub fn merged_templates_json(
    templates: &[WhatsappTemplate],
    rows: &[(String, String, String, String)],
    connections: &[WhatsappConnection],
) -> Vec<Value> {
    templates
        .iter()
        .map(|template| {
            let mut view = template_json(template);
            let numbers: Vec<Value> = connections
                .iter()
                .filter_map(|connection| {
                    rows.iter()
                        .find(|(waba, name, language, _)| {
                            *waba == connection.waba_id
                                && *name == template.name
                                && *language == template.language
                        })
                        .map(|(_, _, _, status)| {
                            json!({
                                "connectionId": connection.id.to_string(),
                                "status": status,
                            })
                        })
                })
                .collect();
            if let Some(object) = view.as_object_mut() {
                object.insert("numbers".to_string(), Value::Array(numbers));
            }
            view
        })
        .collect()
}

/// The status object of the contract.
///
/// Every field a desktop that knows only one number reads keeps its old meaning: the singletons
/// describe the first number that can send (else the oldest), `sendingPaused` is true only when
/// no number can send, and `newChatsSentToday` is the company total. `numbers` is additive.
pub async fn status_view(state: &Arc<AppState>, tenant: &TenantContext) -> Result<Value, String> {
    let community = tenant.community();
    let settings = state
        .db
        .whatsapp_ensure_settings(community)
        .await
        .map_err(|error| error.to_string())?;
    let connections = state
        .db
        .whatsapp_list_connections(community)
        .await
        .map_err(|error| error.to_string())?;
    let templates = state
        .db
        .whatsapp_list_templates(community)
        .await
        .map_err(|error| error.to_string())?;
    let day_start = sast_day_start(Utc::now());
    let sent_today = state
        .db
        .whatsapp_count_new_chats_since(community, day_start)
        .await
        .map_err(|error| error.to_string())?;
    let by_number = state
        .db
        .whatsapp_count_new_chats_by_number_since(community, day_start)
        .await
        .map_err(|error| error.to_string())?;
    let account_retry_codes = account_retry_error_codes();
    let account_retry_count = state
        .db
        .whatsapp_count_retryable_account_failures(community, &account_retry_codes)
        .await
        .map_err(|error| error.to_string())?;
    let account_waiting_count = state
        .db
        .whatsapp_count_account_health_waiting(community, &account_retry_codes)
        .await
        .map_err(|error| error.to_string())?;
    let not_delivered_by_meta = state
        .db
        .whatsapp_count_failed_messages_by_code(community, "131049")
        .await
        .map_err(|error| error.to_string())?;
    let send_health = send_health_view(&settings, &connections, account_waiting_count);
    let primary = connections
        .iter()
        .find(|connection| connection.can_send())
        .or_else(|| connections.first());
    let pause_reason = company_pause_reason(&settings, &connections);
    let template_rows = state
        .db
        .whatsapp_list_template_statuses(community)
        .await
        .map_err(|error| error.to_string())?;
    let mut approved_by_waba: HashMap<String, usize> = HashMap::new();
    for (waba, _, _, status) in &template_rows {
        if status.eq_ignore_ascii_case("APPROVED") {
            *approved_by_waba.entry(waba.clone()).or_insert(0) += 1;
        }
    }
    let numbers: Vec<Value> = connections
        .iter()
        .map(|connection| {
            number_view(
                &settings,
                connection,
                by_number.get(&connection.id).copied().unwrap_or(0),
                approved_by_waba
                    .get(&connection.waba_id)
                    .copied()
                    .unwrap_or(0),
            )
        })
        .collect();
    Ok(json!({
        "connected": !connections.is_empty(),
        "connectionId": primary.map(|c| c.id.to_string()),
        "displayPhoneNumber": primary.and_then(|c| c.display_phone_number.clone()),
        "verifiedName": primary.and_then(|c| c.verified_name.clone()),
        "quality": primary.and_then(|c| normalize_quality(Some(&c.quality_rating))),
        "phoneStatus": primary.and_then(|c| c.phone_status.clone()),
        "dailyNewChatCap": total_daily_cap(&settings, &connections),
        "newChatsSentToday": sent_today,
        "accountRetryCount": account_retry_count,
        // Additive health data. Desktops before this slice ignore the fields, and a relay before
        // this slice simply omits them for the new desktop parser's safe defaults.
        "sendHealth": send_health,
        "healthSummary": { "notDeliveredByMeta": not_delivered_by_meta },
        "sendingPaused": pause_reason.is_some(),
        "pauseReason": pause_reason,
        // Additive owner-pause data. Older desktop parsers ignore these fields, while newer
        // ones distinguish the manual control from an automatic quality or system stop.
        "ownerPaused": settings.owner_paused,
        "ownerPausedBy": settings.owner_paused_by.map(hex::encode),
        "ownerPausedAt": settings.owner_paused_at.map(|at| at.to_rfc3339()),
        "issues": settings.issues,
        "outreachChannelId": settings.outreach_channel_id.map(|id| id.to_string()),
        "templatesSyncedAt": settings.templates_synced_at.map(|at| at.to_rfc3339()),
        "templates": merged_templates_json(&templates, &template_rows, &connections),
        "webhookUrl": primary.map(|c| webhook_url(state, tenant, c.id)),
        // Additive: every number, oldest first. A desktop before several numbers ignores it.
        "numbers": numbers,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_is_validated_and_never_printed() {
        let input = validate_input(" EAAB-token ", " 123456 ", "789", " shh ").expect("valid");
        assert_eq!(input.phone_number_id, "123456");
        assert_eq!(&*input.access_token, "EAAB-token");
        let shown = format!("{input:?}");
        assert!(!shown.contains("EAAB-token") && !shown.contains("shh"));
        assert!(validate_input("", "1", "2", "s").is_err());
        assert!(validate_input("t", "12a", "2", "s").is_err());
        assert!(validate_input("t", "1", "", "s").is_err());
        assert!(validate_input("t", "1", "2", "").is_err());
        assert!(validate_input("a b", "1", "2", "s").is_err());
    }

    #[test]
    fn red_quality_stops_sending_and_tells_the_owner_once() {
        let first = plan_quality("RED", Some("CONNECTED"), false, &[]);
        assert_eq!(first.pause, Some(true));
        assert!(first
            .set_issues
            .iter()
            .any(|(code, _)| *code == "quality_red"));
        assert_eq!(first.notify.len(), 1);
        let repeat = plan_quality("RED", Some("CONNECTED"), true, &["quality_red"]);
        assert_eq!(repeat.pause, Some(true));
        assert!(repeat.notify.is_empty());
    }

    #[test]
    fn better_quality_resumes_only_a_pause_quality_caused() {
        let resumed = plan_quality("GREEN", Some("CONNECTED"), true, &["quality_red"]);
        assert_eq!(resumed.pause, Some(false));
        assert!(resumed.clear_issues.contains(&"quality_red"));
        let manual = plan_quality("GREEN", Some("CONNECTED"), false, &[]);
        assert_eq!(manual.pause, None);
        let yellow = plan_quality("YELLOW", None, false, &[]);
        assert_eq!(yellow.pause, None);
        assert!(yellow
            .set_issues
            .iter()
            .any(|(code, _)| *code == "quality_yellow"));
    }

    #[test]
    fn a_disconnected_number_is_an_issue() {
        let plan = plan_quality("GREEN", Some("DISCONNECTED"), false, &[]);
        assert!(plan
            .set_issues
            .iter()
            .any(|(code, _)| *code == "number_disconnected"));
        assert_eq!(plan.notify.len(), 1);
        let ok = plan_quality("GREEN", Some("connected"), false, &["number_disconnected"]);
        assert!(ok.clear_issues.contains(&"number_disconnected"));
    }

    #[test]
    fn issue_lookup_reads_codes() {
        let issues = json!([{"code": "quality_red", "message": "x", "at": "t"}]);
        assert!(has_issue(&issues, "quality_red"));
        assert!(!has_issue(&issues, "token_expired"));
        assert!(!has_issue(&json!(null), "quality_red"));
    }

    #[test]
    fn connect_errors_have_stable_codes() {
        assert_eq!(
            ConnectError::NotConfigured.code(),
            "whatsapp_not_configured"
        );
        assert_eq!(
            ConnectError::TokenRejected.code(),
            "whatsapp_token_rejected"
        );
        assert_eq!(
            ConnectError::AlreadyConnected.code(),
            "whatsapp_already_connected"
        );
    }

    fn settings(send_paused: bool, reason: Option<&str>) -> WhatsappSettings {
        WhatsappSettings {
            daily_new_chat_cap: 30,
            outreach_channel_id: None,
            send_paused,
            pause_reason: reason.map(str::to_owned),
            owner_paused: send_paused,
            owner_paused_by: None,
            owner_paused_at: None,
            issues: json!([]),
            templates_synced_at: None,
        }
    }

    fn number(seconds: i64) -> WhatsappConnection {
        WhatsappConnection {
            id: Uuid::new_v4(),
            phone_number_id: Uuid::new_v4().simple().to_string(),
            waba_id: "1".into(),
            display_phone_number: None,
            verified_name: None,
            quality_rating: "GREEN".into(),
            phone_status: Some("CONNECTED".into()),
            kek_id: "kek".into(),
            sealed_token: vec![],
            token_nonce: vec![0; 12],
            sealed_app_secret: vec![],
            app_secret_nonce: vec![0; 12],
            verify_token_hash: vec![0; 32],
            created_by: vec![0; 32],
            created_at: Utc::now() + chrono::Duration::seconds(seconds),
            owner_paused: false,
            owner_paused_by: None,
            owner_paused_at: None,
            quality_paused: false,
            meta_paused: false,
            meta_pause_reason: None,
            meta_paused_at: None,
            token_paused: false,
            account_health_code: None,
            account_health_text: None,
            account_health_at: None,
            account_health_resume_requested_at: None,
            health_payment: false,
            health_meta: false,
            health_detail: None,
            daily_new_chat_cap: 30,
        }
    }

    fn health(overall: &str, entities: Vec<HealthEntity>) -> WabaHealth {
        WabaHealth {
            can_send_message: overall.into(),
            entities,
        }
    }

    fn entity(kind: &str, id: &str, state: &str, errors: &[(i64, &str)]) -> HealthEntity {
        HealthEntity {
            entity_type: kind.into(),
            id: id.into(),
            can_send_message: state.into(),
            errors: errors
                .iter()
                .map(|(code, text)| super::super::graph::HealthError {
                    code: *code,
                    description: (*text).into(),
                })
                .collect(),
        }
    }

    #[test]
    fn a_payment_block_pauses_for_payment_and_other_blocks_for_meta() {
        let payment = health(
            "BLOCKED",
            vec![entity(
                "WABA",
                "1",
                "BLOCKED",
                &[(141006, "payment method")],
            )],
        );
        assert_eq!(
            plan_health(&payment, "9"),
            HealthPlan::Payment("payment method".into())
        );
        let refused = health(
            "BLOCKED",
            vec![entity("WABA", "1", "BLOCKED", &[(131042, "")])],
        );
        assert_eq!(
            plan_health(&refused, "9"),
            HealthPlan::Payment(PAYMENT_PAUSE_REASON.into()),
            "131042 is a payment problem too"
        );
        let other = health(
            "BLOCKED",
            vec![entity(
                "WABA",
                "1",
                "BLOCKED",
                &[(141010, "Account restricted")],
            )],
        );
        assert_eq!(
            plan_health(&other, "9"),
            HealthPlan::Blocked("Account restricted".into())
        );
        assert!(matches!(
            plan_health(&health("BLOCKED", vec![]), "9"),
            HealthPlan::Blocked(_)
        ));
    }

    #[test]
    fn available_or_limited_health_never_pauses_and_other_numbers_do_not_count() {
        assert_eq!(
            plan_health(&health("AVAILABLE", vec![]), "9"),
            HealthPlan::Clear
        );
        let limited = health(
            "LIMITED",
            vec![entity("WABA", "1", "LIMITED", &[(141000, "limited")])],
        );
        assert_eq!(plan_health(&limited, "9"), HealthPlan::Clear);
        // Another number's phone entity is blocked; this number is not.
        let other_phone = health(
            "BLOCKED",
            vec![
                entity("WABA", "1", "AVAILABLE", &[]),
                entity("PHONE_NUMBER", "8", "BLOCKED", &[(141006, "payment")]),
            ],
        );
        assert_eq!(plan_health(&other_phone, "9"), HealthPlan::Clear);
        assert!(matches!(
            plan_health(&other_phone, "8"),
            HealthPlan::Payment(_)
        ));
    }

    #[test]
    fn the_payment_reason_shows_for_health_blocks_and_refused_sends() {
        let mut one = number(0);
        one.health_payment = true;
        assert_eq!(one.pause_kind(), Some("payment"));
        assert!(!one.can_send());
        one.health_payment = false;
        one.meta_paused = true;
        one.account_health_code = Some("131042".into());
        assert_eq!(one.pause_kind(), Some("payment"));
        one.account_health_code = Some("131031".into());
        assert_eq!(one.pause_kind(), Some("meta"));
        one.meta_paused = false;
        one.health_meta = true;
        one.health_detail = Some("Restricted".into());
        assert_eq!(one.pause_kind(), Some("meta"));
        assert_eq!(one.pause_detail().as_deref(), Some("Restricted"));
        one.token_paused = true;
        assert_eq!(one.pause_kind(), Some("token"));
    }

    #[test]
    fn quality_is_only_ever_green_yellow_red_or_nothing() {
        assert_eq!(normalize_quality(Some("GREEN")), Some("GREEN"));
        assert_eq!(normalize_quality(Some(" yellow ")), Some("YELLOW"));
        assert_eq!(normalize_quality(Some("red")), Some("RED"));
        // The desktop refuses every other word, so Meta's UNKNOWN must never reach it.
        assert_eq!(normalize_quality(Some("UNKNOWN")), None);
        assert_eq!(normalize_quality(Some("")), None);
        assert_eq!(normalize_quality(None), None);
    }

    #[test]
    fn the_company_is_paused_only_by_the_owner_or_when_no_number_can_send() {
        let running = settings(false, None);
        let mut numbers = vec![number(0), number(1)];
        assert_eq!(company_pause_reason(&running, &numbers), None);
        numbers[0].quality_paused = true;
        assert_eq!(
            company_pause_reason(&running, &numbers),
            None,
            "one stopped number does not stop the company"
        );
        numbers[1].token_paused = true;
        assert_eq!(
            company_pause_reason(&running, &numbers).as_deref(),
            Some(QUALITY_PAUSE_REASON),
            "every number stopped: the oldest number's reason"
        );
        let owner = settings(true, Some("owner paused"));
        numbers[0].quality_paused = false;
        assert_eq!(
            company_pause_reason(&owner, &numbers).as_deref(),
            Some("owner paused"),
            "the owner's pause all stops everything"
        );
        assert_eq!(company_pause_reason(&running, &[]), None);
    }

    #[test]
    fn a_number_shows_one_pause_source_in_a_fixed_order() {
        let mut one = number(0);
        assert_eq!(one.pause_kind(), None);
        assert!(one.can_send() && one.pause_detail().is_none());
        one.quality_paused = true;
        assert_eq!(one.pause_kind(), Some("quality"));
        one.meta_paused = true;
        one.meta_pause_reason = Some("Payment problem".into());
        assert_eq!(one.pause_kind(), Some("meta"));
        assert_eq!(one.pause_detail().as_deref(), Some("Payment problem"));
        one.token_paused = true;
        assert_eq!(one.pause_kind(), Some("token"));
        one.owner_paused = true;
        assert_eq!(one.pause_kind(), Some("owner"));
        assert_eq!(one.pause_detail().as_deref(), Some(OWNER_PAUSE_REASON));
        assert!(!one.can_send());
    }

    #[test]
    fn issues_are_read_per_number() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let issues = json!([
            {"code": "quality_red", "message": "x", "at": "t", "connectionId": a.to_string()},
            {"code": "quality_yellow", "message": "y", "at": "t", "connectionId": b.to_string()},
            {"code": "template_sync", "message": "z", "at": "t"},
        ]);
        assert!(has_number_issue(&issues, "quality_red", a));
        assert!(!has_number_issue(&issues, "quality_red", b));
        assert_eq!(number_issue_codes(&issues, b), vec!["quality_yellow"]);
        assert!(number_issue_codes(&issues, Uuid::new_v4()).is_empty());
        assert!(has_issue(&issues, "template_sync"));
    }

    #[test]
    fn number_errors_have_stable_codes() {
        assert_eq!(
            ConnectError::WabaNotVisible.code(),
            "whatsapp_waba_not_visible"
        );
        assert_eq!(
            ConnectError::NumberNotFound.code(),
            "whatsapp_number_not_found"
        );
        assert!(ConnectError::WabaNotVisible
            .message()
            .contains("Meta Business Settings"));
    }
}
