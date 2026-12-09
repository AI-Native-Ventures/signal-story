//! The only code that talks to Meta's Graph API. Everything else in the relay goes through
//! the [`GraphApi`] trait, so tests run against a fake and CI never reaches Meta.
//!
//! The access token is passed in per call, sent as a bearer header, and never stored here,
//! logged, or copied into an error.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

/// Graph API version used for every call. Change it here only.
pub const GRAPH_API_VERSION: &str = "v23.0";
const DEFAULT_GRAPH_BASE: &str = "https://graph.facebook.com";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
/// Downloading a media file can take longer than a JSON call.
const MEDIA_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_TEMPLATE_PAGES: usize = 10;
const MAX_PHONE_NUMBER_PAGES: usize = 5;
const ERROR_MESSAGE_CHARS: usize = 300;

/// What Meta reports about the sending number.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PhoneInfo {
    /// Number as shown to people.
    pub display_phone_number: Option<String>,
    /// Verified business name.
    pub verified_name: Option<String>,
    /// `GREEN`, `YELLOW`, `RED` or `UNKNOWN`.
    pub quality_rating: Option<String>,
    /// For example `CONNECTED`.
    pub status: Option<String>,
}

/// One number of a WhatsApp account as Meta lists it (`GET /{waba}/phone_numbers`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemotePhoneNumber {
    /// Meta phone number id.
    pub id: String,
    /// Number as shown to people.
    pub display_phone_number: Option<String>,
    /// Verified business name.
    pub verified_name: Option<String>,
    /// `GREEN`, `YELLOW`, `RED` or `UNKNOWN`.
    pub quality_rating: Option<String>,
    /// For example `CONNECTED`.
    pub status: Option<String>,
    /// `CLOUD_API` or `NOT_APPLICABLE` (a number still on the phone app).
    pub platform_type: Option<String>,
}

/// One error Meta reports on an account health entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HealthError {
    /// Meta error code, for example 141006.
    pub code: i64,
    /// Meta's description of the error.
    pub description: String,
}

/// One entity (the account or a phone number) of an account health report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HealthEntity {
    /// `WABA`, `PHONE_NUMBER`, `BUSINESS`, `APP` and so on.
    pub entity_type: String,
    /// Entity id.
    pub id: String,
    /// `AVAILABLE`, `LIMITED` or `BLOCKED`.
    pub can_send_message: String,
    /// Errors Meta lists for the entity.
    pub errors: Vec<HealthError>,
}

/// What `GET /{waba}?fields=health_status` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WabaHealth {
    /// Overall `AVAILABLE`, `LIMITED` or `BLOCKED`.
    pub can_send_message: String,
    /// Entities with their own state and errors.
    pub entities: Vec<HealthEntity>,
}

/// What copying templates between accounts did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TemplateMigration {
    /// Templates Meta copied.
    pub migrated: usize,
    /// Templates Meta refused to copy.
    pub failed: usize,
}

/// A template as Meta lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteTemplate {
    /// Template name.
    pub name: String,
    /// Language code.
    pub language: String,
    /// Meta category.
    pub category: String,
    /// Meta status.
    pub status: String,
    /// Body text with `{{n}}` slots.
    pub body: String,
    /// Buttons: `[{type, text}]`.
    pub buttons: Value,
}

/// One message to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendRequest {
    /// Free text, only valid inside the 24 hour window.
    Text {
        /// Recipient `wa_id`.
        to: String,
        /// Message text.
        body: String,
    },
    /// Approved template with body parameters.
    Template {
        /// Recipient `wa_id`.
        to: String,
        /// Template name.
        name: String,
        /// Language code.
        language: String,
        /// Body parameters in slot order.
        params: Vec<String>,
    },
}

/// What Meta says about one media file (`GET /{media-id}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaInfo {
    /// Short-lived download URL. Meta hosts it; the bearer token is needed to fetch it.
    pub url: String,
    /// MIME type Meta recorded.
    pub mime_type: Option<String>,
    /// SHA-256 Meta recorded (hex).
    pub sha256: Option<String>,
    /// Size in bytes.
    pub file_size: Option<u64>,
}

/// Why a media download did not produce bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadError {
    /// The file is bigger than the cap. Trying again will not help.
    TooLarge,
    /// The Graph call or the download failed.
    Graph(GraphError),
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge => write!(f, "media file too large"),
            Self::Graph(error) => write!(f, "{error}"),
        }
    }
}

impl From<GraphError> for DownloadError {
    fn from(error: GraphError) -> Self {
        Self::Graph(error)
    }
}

/// Why a Graph call did not succeed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphError {
    /// Meta answered with an error. For a send this means nothing was sent.
    Rejected {
        /// HTTP status.
        http_status: u16,
        /// Meta error code, when present.
        code: Option<i64>,
        /// Meta's message, clipped.
        message: String,
    },
    /// No usable answer (network error, timeout, 5xx, unreadable body). For a send the
    /// outcome is unknown and the message must never be sent again automatically.
    Unavailable(String),
}

impl std::fmt::Display for GraphError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rejected {
                http_status,
                code,
                message,
            } => write!(
                f,
                "graph rejected ({http_status}, code {code:?}): {message}"
            ),
            Self::Unavailable(reason) => write!(f, "graph unavailable: {reason}"),
        }
    }
}

impl std::error::Error for GraphError {}

/// Meta calls the relay makes.
#[async_trait]
pub trait GraphApi: Send + Sync {
    /// `GET /{phone-number-id}`: also proves the token works.
    async fn get_phone_info(
        &self,
        token: &str,
        phone_number_id: &str,
    ) -> Result<PhoneInfo, GraphError>;
    /// Point the number's webhook at `callback_uri` with a verify token.
    async fn set_webhook_override(
        &self,
        token: &str,
        phone_number_id: &str,
        callback_uri: &str,
        verify_token: &str,
    ) -> Result<(), GraphError>;
    /// Remove the number's webhook override.
    async fn clear_webhook_override(
        &self,
        token: &str,
        phone_number_id: &str,
    ) -> Result<(), GraphError>;
    /// `POST /{waba-id}/subscribed_apps`.
    async fn subscribe_app(&self, token: &str, waba_id: &str) -> Result<(), GraphError>;
    /// Approved templates of the account.
    async fn list_templates(
        &self,
        token: &str,
        waba_id: &str,
    ) -> Result<Vec<RemoteTemplate>, GraphError>;
    /// `GET /{waba-id}?fields=health_status`: whether Meta lets the account send.
    async fn get_waba_health(&self, token: &str, waba_id: &str) -> Result<WabaHealth, GraphError>;
    /// `POST /{dest-waba-id}/migrate_message_templates`: copy approved templates of another
    /// account into this one.
    async fn migrate_message_templates(
        &self,
        token: &str,
        dest_waba_id: &str,
        source_waba_id: &str,
        count: usize,
    ) -> Result<TemplateMigration, GraphError>;
    /// `GET /{waba-id}/phone_numbers`: every number of the account.
    async fn list_phone_numbers(
        &self,
        token: &str,
        waba_id: &str,
    ) -> Result<Vec<RemotePhoneNumber>, GraphError>;
    /// Send one message; returns the WhatsApp message id.
    async fn send(
        &self,
        token: &str,
        phone_number_id: &str,
        request: &SendRequest,
    ) -> Result<String, GraphError>;
    /// `GET /{media-id}`: the download URL and facts of an inbound media file.
    async fn media_info(&self, token: &str, media_id: &str) -> Result<MediaInfo, GraphError>;
    /// Download the bytes behind a [`MediaInfo::url`]. Stops with [`DownloadError::TooLarge`]
    /// as soon as more than `max_bytes` arrive, and refuses a URL that is not Meta's.
    async fn download_media(
        &self,
        token: &str,
        url: &str,
        max_bytes: u64,
    ) -> Result<Vec<u8>, DownloadError>;
}

/// A Meta media id is a plain token. Anything else would change the path of the Graph call.
pub fn media_id_is_safe(media_id: &str) -> bool {
    !media_id.is_empty()
        && media_id.len() <= 128
        && media_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Read the answer of `GET /{media-id}`. `None` when it has no URL.
pub fn parse_media_info(body: &Value) -> Option<MediaInfo> {
    let url = body.get("url")?.as_str()?;
    if url.is_empty() {
        return None;
    }
    let file_size = body.get("file_size").and_then(|v| {
        v.as_u64()
            .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
    });
    Some(MediaInfo {
        url: url.to_owned(),
        mime_type: body
            .get("mime_type")
            .and_then(Value::as_str)
            .map(str::to_owned),
        sha256: body
            .get("sha256")
            .and_then(Value::as_str)
            .map(str::to_owned),
        file_size,
    })
}

/// Hosts Meta serves media from. The bearer token is only ever sent to one of these (or to
/// the configured Graph base in tests), so a hostile URL cannot collect it.
fn meta_media_host(host: &str) -> bool {
    ["fbsbx.com", "facebook.com", "fbcdn.net", "whatsapp.net"]
        .iter()
        .any(|suffix| host == *suffix || host.ends_with(&format!(".{suffix}")))
}

/// Whether `url` may receive the bearer token: https on a Meta media host, or the same origin
/// as the configured Graph base.
pub fn media_url_allowed(url: &url::Url, base: &str) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    if url.scheme() == "https" && meta_media_host(host) {
        return true;
    }
    url::Url::parse(base)
        .map(|base| {
            base.scheme() == url.scheme()
                && base.host_str() == Some(host)
                && base.port_or_known_default() == url.port_or_known_default()
        })
        .unwrap_or(false)
}

/// Request body for a send.
pub fn send_payload(request: &SendRequest) -> Value {
    match request {
        SendRequest::Text { to, body } => json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            "to": to,
            "type": "text",
            "text": { "preview_url": false, "body": body },
        }),
        SendRequest::Template {
            to,
            name,
            language,
            params,
        } => {
            let mut template = json!({
                "name": name,
                "language": { "code": language },
            });
            if !params.is_empty() {
                let parameters: Vec<Value> = params
                    .iter()
                    .map(|text| json!({ "type": "text", "text": text }))
                    .collect();
                template["components"] = json!([{ "type": "body", "parameters": parameters }]);
            }
            json!({
                "messaging_product": "whatsapp",
                "recipient_type": "individual",
                "to": to,
                "type": "template",
                "template": template,
            })
        }
    }
}

/// Read a Graph error body. `None` when the body is not a Graph error.
pub fn parse_error(http_status: u16, body: &Value) -> Option<GraphError> {
    let error = body.get("error")?;
    let message: String = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .chars()
        .take(ERROR_MESSAGE_CHARS)
        .collect();
    Some(GraphError::Rejected {
        http_status,
        code: error.get("code").and_then(Value::as_i64),
        message,
    })
}

/// WhatsApp message id from a send response.
pub fn parse_send_response(body: &Value) -> Option<String> {
    body.get("messages")?
        .as_array()?
        .first()?
        .get("id")?
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 256)
        .map(str::to_owned)
}

/// Phone fields from `GET /{phone-number-id}`.
pub fn parse_phone_info(body: &Value) -> PhoneInfo {
    let text = |key: &str| {
        body.get(key)
            .and_then(Value::as_str)
            .map(|value| value.chars().take(200).collect::<String>())
    };
    PhoneInfo {
        display_phone_number: text("display_phone_number"),
        verified_name: text("verified_name"),
        quality_rating: text("quality_rating"),
        status: text("status"),
    }
}

/// Read the answer of `GET /{waba}?fields=health_status`. A missing `health_status` is
/// `AVAILABLE` with no entities: Meta only reports what it knows.
pub fn parse_waba_health(body: &Value) -> WabaHealth {
    let status = body.get("health_status");
    let can_send = |value: Option<&Value>| {
        value
            .and_then(|value| value.get("can_send_message"))
            .and_then(Value::as_str)
            .map(|text| text.trim().to_ascii_uppercase())
            .unwrap_or_else(|| "AVAILABLE".to_string())
    };
    let entities = status
        .and_then(|status| status.get("entities"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| HealthEntity {
                    entity_type: item
                        .get("entity_type")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_uppercase(),
                    id: item
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    can_send_message: can_send(Some(item)),
                    errors: item
                        .get("errors")
                        .and_then(Value::as_array)
                        .map(|errors| {
                            errors
                                .iter()
                                .filter_map(|error| {
                                    Some(HealthError {
                                        code: error.get("error_code").and_then(Value::as_i64)?,
                                        description: error
                                            .get("error_description")
                                            .and_then(Value::as_str)
                                            .unwrap_or("")
                                            .chars()
                                            .take(300)
                                            .collect(),
                                    })
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default();
    WabaHealth {
        can_send_message: can_send(status),
        entities,
    }
}

/// Read the answer of `migrate_message_templates`.
pub fn parse_template_migration(body: &Value) -> TemplateMigration {
    let count = |key: &str| match body.get(key) {
        Some(Value::Array(items)) => items.len(),
        Some(Value::Object(items)) => items.len(),
        _ => 0,
    };
    TemplateMigration {
        migrated: count("migrated_templates"),
        failed: count("failed_templates"),
    }
}

/// Numbers from one `phone_numbers` page. An entry without an id is dropped.
pub fn parse_phone_numbers(body: &Value) -> Vec<RemotePhoneNumber> {
    let Some(items) = body.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?.to_owned();
            if id.is_empty() || id.len() > 64 {
                return None;
            }
            let text = |key: &str| {
                item.get(key)
                    .and_then(Value::as_str)
                    .map(|value| value.chars().take(200).collect::<String>())
            };
            Some(RemotePhoneNumber {
                id,
                display_phone_number: text("display_phone_number"),
                verified_name: text("verified_name"),
                quality_rating: text("quality_rating"),
                status: text("status"),
                platform_type: text("platform_type"),
            })
        })
        .collect()
}

/// Approved templates from one `message_templates` page.
pub fn parse_templates(body: &Value) -> Vec<RemoteTemplate> {
    let Some(items) = body.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let name = item.get("name")?.as_str()?.to_owned();
            let language = item.get("language")?.as_str()?.to_owned();
            let status = item.get("status").and_then(Value::as_str).unwrap_or("");
            if !status.eq_ignore_ascii_case("APPROVED") {
                return None;
            }
            let category = item
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let components = item.get("components").and_then(Value::as_array);
            let mut template_body = String::new();
            let mut buttons = Vec::new();
            for component in components.into_iter().flatten() {
                match component.get("type").and_then(Value::as_str) {
                    Some(kind) if kind.eq_ignore_ascii_case("BODY") => {
                        template_body = component
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                    }
                    Some(kind) if kind.eq_ignore_ascii_case("BUTTONS") => {
                        for button in component
                            .get("buttons")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                        {
                            buttons.push(json!({
                                "type": button.get("type").and_then(Value::as_str).unwrap_or(""),
                                "text": button.get("text").and_then(Value::as_str).unwrap_or(""),
                            }));
                        }
                    }
                    _ => {}
                }
            }
            Some(RemoteTemplate {
                name,
                language,
                category,
                status: status.to_owned(),
                body: template_body,
                buttons: Value::Array(buttons),
            })
        })
        .collect()
}

/// Production client over reqwest. Redirects are off so the bearer token can never be
/// replayed to another host.
pub struct ReqwestGraph {
    client: reqwest::Client,
    base: String,
}

impl ReqwestGraph {
    /// Client for `https://graph.facebook.com`.
    pub fn new() -> Self {
        Self::with_base(DEFAULT_GRAPH_BASE)
    }

    /// Client for another base URL (tests that stand up their own server).
    pub fn with_base(base: &str) -> Self {
        let client = reqwest::Client::builder()
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        Self {
            client,
            base: base.trim_end_matches('/').to_owned(),
        }
    }

    fn url(&self, path: &str) -> String {
        format!(
            "{}/{}/{}",
            self.base,
            GRAPH_API_VERSION,
            path.trim_start_matches('/')
        )
    }

    /// URL with query pairs. reqwest's own `query` helper is not enabled in this build.
    fn url_with_query(&self, path: &str, pairs: &[(&str, &str)]) -> Result<url::Url, GraphError> {
        let mut url = url::Url::parse(&self.url(path))
            .map_err(|_| GraphError::Unavailable("invalid graph url".to_owned()))?;
        url.query_pairs_mut().extend_pairs(pairs.iter().copied());
        Ok(url)
    }

    async fn call(
        &self,
        token: &str,
        request: reqwest::RequestBuilder,
    ) -> Result<Value, GraphError> {
        let response = request
            .bearer_auth(token)
            .send()
            .await
            .map_err(|error| GraphError::Unavailable(describe_transport_error(&error)))?;
        let status = response.status();
        let bytes = read_bounded(response).await?;
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(body);
        }
        if status.is_client_error() {
            if let Some(error) = parse_error(status.as_u16(), &body) {
                return Err(error);
            }
        }
        Err(GraphError::Unavailable(format!("http {}", status.as_u16())))
    }
}

impl Default for ReqwestGraph {
    fn default() -> Self {
        Self::new()
    }
}

/// Transport errors can carry the request URL; keep only the kind.
fn describe_transport_error(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "timeout".to_owned()
    } else if error.is_connect() {
        "connect error".to_owned()
    } else {
        "transport error".to_owned()
    }
}

async fn read_bounded(response: reqwest::Response) -> Result<Vec<u8>, GraphError> {
    use futures_util::StreamExt;
    let mut stream = response.bytes_stream();
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk =
            chunk.map_err(|error| GraphError::Unavailable(describe_transport_error(&error)))?;
        if out.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(GraphError::Unavailable("response too large".to_owned()));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

#[async_trait]
impl GraphApi for ReqwestGraph {
    async fn get_phone_info(
        &self,
        token: &str,
        phone_number_id: &str,
    ) -> Result<PhoneInfo, GraphError> {
        let url = self.url_with_query(
            phone_number_id,
            &[(
                "fields",
                "display_phone_number,verified_name,quality_rating,status",
            )],
        )?;
        let request = self.client.get(url);
        Ok(parse_phone_info(&self.call(token, request).await?))
    }

    async fn set_webhook_override(
        &self,
        token: &str,
        phone_number_id: &str,
        callback_uri: &str,
        verify_token: &str,
    ) -> Result<(), GraphError> {
        let request = self.client.post(self.url(phone_number_id)).json(&json!({
            "webhook_configuration": {
                "override_callback_uri": callback_uri,
                "verify_token": verify_token,
            }
        }));
        self.call(token, request).await.map(|_| ())
    }

    async fn clear_webhook_override(
        &self,
        token: &str,
        phone_number_id: &str,
    ) -> Result<(), GraphError> {
        let request = self.client.post(self.url(phone_number_id)).json(&json!({
            "webhook_configuration": { "override_callback_uri": "" }
        }));
        self.call(token, request).await.map(|_| ())
    }

    async fn subscribe_app(&self, token: &str, waba_id: &str) -> Result<(), GraphError> {
        let request = self
            .client
            .post(self.url(&format!("{waba_id}/subscribed_apps")));
        self.call(token, request).await.map(|_| ())
    }

    async fn list_templates(
        &self,
        token: &str,
        waba_id: &str,
    ) -> Result<Vec<RemoteTemplate>, GraphError> {
        let mut templates = Vec::new();
        let mut after: Option<String> = None;
        for _ in 0..MAX_TEMPLATE_PAGES {
            let mut pairs = vec![
                ("fields", "name,language,category,status,components"),
                ("status", "APPROVED"),
                ("limit", "100"),
            ];
            if let Some(cursor) = after.as_deref() {
                pairs.push(("after", cursor));
            }
            let url = self.url_with_query(&format!("{waba_id}/message_templates"), &pairs)?;
            let body = self.call(token, self.client.get(url)).await?;
            templates.extend(parse_templates(&body));
            // Only the cursor is followed, never a URL Meta hands back, so the bearer
            // token cannot be sent to another host.
            after = body
                .pointer("/paging/cursors/after")
                .and_then(Value::as_str)
                .filter(|_| body.pointer("/paging/next").is_some())
                .map(str::to_owned);
            if after.is_none() {
                break;
            }
        }
        Ok(templates)
    }

    async fn get_waba_health(&self, token: &str, waba_id: &str) -> Result<WabaHealth, GraphError> {
        let url = self.url_with_query(waba_id, &[("fields", "health_status")])?;
        let body = self.call(token, self.client.get(url)).await?;
        Ok(parse_waba_health(&body))
    }

    async fn migrate_message_templates(
        &self,
        token: &str,
        dest_waba_id: &str,
        source_waba_id: &str,
        count: usize,
    ) -> Result<TemplateMigration, GraphError> {
        let request = self
            .client
            .post(self.url(&format!("{dest_waba_id}/migrate_message_templates")))
            .json(&json!({
                "source_waba_id": source_waba_id,
                "page_number": 1,
                "count": count.clamp(1, 500),
            }));
        let body = self.call(token, request).await?;
        Ok(parse_template_migration(&body))
    }

    async fn list_phone_numbers(
        &self,
        token: &str,
        waba_id: &str,
    ) -> Result<Vec<RemotePhoneNumber>, GraphError> {
        let mut numbers = Vec::new();
        let mut after: Option<String> = None;
        for _ in 0..MAX_PHONE_NUMBER_PAGES {
            let mut pairs = vec![
                (
                    "fields",
                    "id,display_phone_number,verified_name,quality_rating,status,\
                     code_verification_status,name_status,platform_type",
                ),
                ("limit", "100"),
            ];
            if let Some(cursor) = after.as_deref() {
                pairs.push(("after", cursor));
            }
            let url = self.url_with_query(&format!("{waba_id}/phone_numbers"), &pairs)?;
            let body = self.call(token, self.client.get(url)).await?;
            numbers.extend(parse_phone_numbers(&body));
            // Only the cursor is followed, never a URL Meta hands back (see `list_templates`).
            after = body
                .pointer("/paging/cursors/after")
                .and_then(Value::as_str)
                .filter(|_| body.pointer("/paging/next").is_some())
                .map(str::to_owned);
            if after.is_none() {
                break;
            }
        }
        Ok(numbers)
    }

    async fn send(
        &self,
        token: &str,
        phone_number_id: &str,
        request: &SendRequest,
    ) -> Result<String, GraphError> {
        let call = self
            .client
            .post(self.url(&format!("{phone_number_id}/messages")))
            .json(&send_payload(request));
        let body = self.call(token, call).await?;
        parse_send_response(&body)
            .ok_or_else(|| GraphError::Unavailable("send response had no message id".to_owned()))
    }

    async fn media_info(&self, token: &str, media_id: &str) -> Result<MediaInfo, GraphError> {
        if !media_id_is_safe(media_id) {
            return Err(GraphError::Rejected {
                http_status: 404,
                code: None,
                message: "invalid media id".to_owned(),
            });
        }
        let body = self
            .call(token, self.client.get(self.url(media_id)))
            .await?;
        parse_media_info(&body)
            .ok_or_else(|| GraphError::Unavailable("media answer had no url".to_owned()))
    }

    async fn download_media(
        &self,
        token: &str,
        url: &str,
        max_bytes: u64,
    ) -> Result<Vec<u8>, DownloadError> {
        use futures_util::StreamExt;
        let parsed = url::Url::parse(url)
            .map_err(|_| GraphError::Unavailable("invalid media url".to_owned()))?;
        if !media_url_allowed(&parsed, &self.base) {
            return Err(GraphError::Unavailable("media url is not Meta's".to_owned()).into());
        }
        let response = self
            .client
            .get(parsed)
            .bearer_auth(token)
            .timeout(MEDIA_TIMEOUT)
            .send()
            .await
            .map_err(|error| GraphError::Unavailable(describe_transport_error(&error)))?;
        let status = response.status();
        if !status.is_success() {
            let error = if status.is_client_error() {
                GraphError::Rejected {
                    http_status: status.as_u16(),
                    code: None,
                    message: String::new(),
                }
            } else {
                GraphError::Unavailable(format!("http {}", status.as_u16()))
            };
            return Err(error.into());
        }
        if response.content_length().is_some_and(|len| len > max_bytes) {
            return Err(DownloadError::TooLarge);
        }
        let mut stream = response.bytes_stream();
        let mut out: Vec<u8> = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk =
                chunk.map_err(|error| GraphError::Unavailable(describe_transport_error(&error)))?;
            if out.len() as u64 + chunk.len() as u64 > max_bytes {
                return Err(DownloadError::TooLarge);
            }
            out.extend_from_slice(&chunk);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_status_is_read_with_its_entities_and_errors() {
        let body = json!({"health_status": {"can_send_message": "BLOCKED", "entities": [
            {"entity_type": "WABA", "id": "1", "can_send_message": "BLOCKED", "errors": [
                {"error_code": 141006, "error_description": "payment method", "possible_solution": "x"}]},
            {"entity_type": "PHONE_NUMBER", "id": "2", "can_send_message": "AVAILABLE"}]},
            "id": "1"});
        let health = parse_waba_health(&body);
        assert_eq!(health.can_send_message, "BLOCKED");
        assert_eq!(health.entities.len(), 2);
        assert_eq!(health.entities[0].errors[0].code, 141006);
        assert_eq!(health.entities[1].entity_type, "PHONE_NUMBER");
        assert!(health.entities[1].errors.is_empty());
        assert_eq!(
            parse_waba_health(&json!({"id": "1"})).can_send_message,
            "AVAILABLE"
        );
    }

    #[test]
    fn a_template_migration_counts_copied_and_refused_templates() {
        let body = json!({"migrated_templates": ["a", "b"], "failed_templates": {"c": "no"}});
        assert_eq!(
            parse_template_migration(&body),
            TemplateMigration {
                migrated: 2,
                failed: 1
            }
        );
        assert_eq!(
            parse_template_migration(&json!({})),
            TemplateMigration::default()
        );
    }

    #[test]
    fn phone_numbers_page_is_read_field_by_field() {
        let body = json!({"data": [
            {"id": "100000000000002", "display_phone_number": "+27 21 555 0101",
             "verified_name": "Horizon Systems", "quality_rating": "RED",
             "status": "CONNECTED", "platform_type": "CLOUD_API"},
            {"id": "123", "display_phone_number": "+27 21 555 0102", "status": "PENDING"},
            {"display_phone_number": "no id, dropped"},
        ]});
        let numbers = parse_phone_numbers(&body);
        assert_eq!(numbers.len(), 2);
        assert_eq!(numbers[0].id, "100000000000002");
        assert_eq!(numbers[0].quality_rating.as_deref(), Some("RED"));
        assert_eq!(numbers[0].platform_type.as_deref(), Some("CLOUD_API"));
        assert_eq!(numbers[1].verified_name, None);
        assert!(parse_phone_numbers(&json!({})).is_empty());
    }

    #[test]
    fn text_payload_has_the_cloud_api_shape() {
        let payload = send_payload(&SendRequest::Text {
            to: "27821234567".into(),
            body: "Hello".into(),
        });
        assert_eq!(payload["messaging_product"], "whatsapp");
        assert_eq!(payload["to"], "27821234567");
        assert_eq!(payload["type"], "text");
        assert_eq!(payload["text"]["body"], "Hello");
        assert_eq!(payload["text"]["preview_url"], false);
    }

    #[test]
    fn template_payload_carries_body_parameters_in_order() {
        let payload = send_payload(&SendRequest::Template {
            to: "27821234567".into(),
            name: "intro_offer".into(),
            language: "en".into(),
            params: vec!["Thabo".into(), "Sam".into()],
        });
        assert_eq!(payload["type"], "template");
        assert_eq!(payload["template"]["name"], "intro_offer");
        assert_eq!(payload["template"]["language"]["code"], "en");
        let parameters = &payload["template"]["components"][0]["parameters"];
        assert_eq!(parameters[0]["text"], "Thabo");
        assert_eq!(parameters[1]["text"], "Sam");

        let bare = send_payload(&SendRequest::Template {
            to: "27821234567".into(),
            name: "hello".into(),
            language: "en".into(),
            params: vec![],
        });
        assert!(bare["template"].get("components").is_none());
    }

    #[test]
    fn graph_errors_are_read_and_clipped() {
        let body =
            json!({"error": {"message": "x".repeat(1000), "code": 190, "type": "OAuthException"}});
        match parse_error(401, &body) {
            Some(GraphError::Rejected {
                http_status,
                code,
                message,
            }) => {
                assert_eq!(http_status, 401);
                assert_eq!(code, Some(190));
                assert_eq!(message.chars().count(), ERROR_MESSAGE_CHARS);
            }
            other => panic!("expected a rejection, got {other:?}"),
        }
        assert_eq!(parse_error(500, &json!({"ok": true})), None);
    }

    #[test]
    fn send_response_gives_the_message_id() {
        assert_eq!(
            parse_send_response(&json!({"messages": [{"id": "wamid.ABC"}]})).as_deref(),
            Some("wamid.ABC")
        );
        assert_eq!(parse_send_response(&json!({"messages": []})), None);
        assert_eq!(parse_send_response(&json!({})), None);
    }

    #[test]
    fn only_approved_templates_are_listed_with_body_and_buttons() {
        let page = json!({"data": [
            {"name": "intro", "language": "en", "category": "MARKETING", "status": "APPROVED",
             "components": [
                {"type": "BODY", "text": "Hi {{1}}"},
                {"type": "BUTTONS", "buttons": [{"type": "QUICK_REPLY", "text": "Stop"}]}
             ]},
            {"name": "paused_one", "language": "en", "category": "MARKETING", "status": "PAUSED",
             "components": [{"type": "BODY", "text": "no"}]},
        ]});
        let templates = parse_templates(&page);
        assert_eq!(templates.len(), 1);
        assert_eq!(templates[0].name, "intro");
        assert_eq!(templates[0].body, "Hi {{1}}");
        assert_eq!(templates[0].buttons[0]["text"], "Stop");
    }

    #[test]
    fn phone_info_is_read_from_the_fields() {
        let info = parse_phone_info(&json!({
            "display_phone_number": "+27 82 123 4567",
            "verified_name": "Horizon Labs",
            "quality_rating": "GREEN",
            "status": "CONNECTED"
        }));
        assert_eq!(info.quality_rating.as_deref(), Some("GREEN"));
        assert_eq!(info.verified_name.as_deref(), Some("Horizon Labs"));
    }

    #[test]
    fn urls_carry_the_one_version_constant() {
        let graph = ReqwestGraph::with_base("https://graph.example.test/");
        assert_eq!(
            graph.url("123/messages"),
            format!("https://graph.example.test/{GRAPH_API_VERSION}/123/messages")
        );
    }

    #[test]
    fn media_answer_gives_url_size_and_type() {
        let info = parse_media_info(&json!({
            "url": "https://lookaside.fbsbx.com/whatsapp_business/attachments/?mid=1",
            "mime_type": "image/webp", "sha256": "ab", "file_size": "4096", "id": "1"
        }))
        .expect("info");
        assert_eq!(info.mime_type.as_deref(), Some("image/webp"));
        assert_eq!(info.file_size, Some(4096));
        assert!(parse_media_info(&json!({"id": "1"})).is_none());
        assert!(parse_media_info(&json!({"url": ""})).is_none());
    }

    #[test]
    fn a_media_id_cannot_change_the_graph_path() {
        assert!(media_id_is_safe("1234567890"));
        assert!(media_id_is_safe("wamid_a-b"));
        for bad in ["", "../me", "1/2", "1?x=y", "a b", "1#"] {
            assert!(!media_id_is_safe(bad), "{bad}");
        }
        assert!(!media_id_is_safe(&"1".repeat(129)));
    }

    #[test]
    fn the_token_only_goes_to_meta_media_hosts() {
        let base = "http://127.0.0.1:9";
        let allowed = |url: &str| media_url_allowed(&url::Url::parse(url).expect("url"), base);
        assert!(allowed(
            "https://lookaside.fbsbx.com/whatsapp_business/attachments/?mid=1"
        ));
        assert!(allowed("https://scontent.xx.fbcdn.net/v/a.jpg"));
        assert!(allowed("http://127.0.0.1:9/file"));
        // Look-alike hosts, plain http to the internet, other ports and other schemes.
        assert!(!allowed("https://evilfbsbx.com/x"));
        assert!(!allowed("https://fbsbx.com.evil.example/x"));
        assert!(!allowed("http://lookaside.fbsbx.com/x"));
        assert!(!allowed("http://127.0.0.1:10/file"));
        assert!(!allowed("file:///etc/passwd"));
        assert!(!allowed("https://169.254.169.254/latest/meta-data"));
    }

    #[test]
    fn graph_errors_never_show_a_token() {
        let shown = GraphError::Unavailable("timeout".into()).to_string();
        assert!(!shown.contains("Bearer"));
    }
}
