//! Relay configuration from environment variables.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use buzz_core::ss::clock::TestClockAllowed;
use sha2::{Digest, Sha256};
use thiserror::Error;
use tracing::warn;
use zeroize::{Zeroize, Zeroizing};

/// Default maximum inbound WebSocket frame size in bytes.
///
/// Must comfortably exceed accepted event content sizes after Nostr JSON and
/// NIP-44 encryption overhead.
pub const DEFAULT_MAX_FRAME_BYTES: usize = 512 * 1024;

/// Errors that can occur while loading relay configuration.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// The `BUZZ_BIND_ADDR` environment variable could not be parsed as a socket address.
    #[error("invalid BUZZ_BIND_ADDR: {0}")]
    InvalidBindAddr(String),
    /// A configuration value failed validation.
    #[error("invalid config: {0}")]
    InvalidValue(String),
}

/// The startup guard for the Signal Story test clock (`SS_TEST_CLOCK`).
///
/// The test clock moves every calendar rule forward so canary can prove billing
/// cycles and payouts in hours, so it must never run on production. The rule lives in
/// [`TestClockAllowed::check`]: any spelling of "on" counts as requested (only empty,
/// `0`, `false`, `off` and `no` do not), and a request is refused unless `SS_ENV` is
/// exactly `dev` or `canary`. `Ok(None)` means the test clock is off. `lookup` is
/// injected like the other `*_from_lookup` helpers, so tests never touch process env.
///
/// The returned witness is the only way to build an offset clock; keep it.
pub fn ss_test_clock_from_lookup(
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Option<TestClockAllowed>, ConfigError> {
    TestClockAllowed::check(
        lookup("SS_ENV").as_deref(),
        lookup("SS_TEST_CLOCK").as_deref(),
    )
    .map_err(|refused| ConfigError::InvalidValue(refused.to_string()))
}

/// Authentication mode for the deployment-admin API.
///
/// Configured by `BUZZ_ADMIN_AUTH`: unset/empty/`nip98` → `Nip98` (fail-secure
/// default), `disabled` → `Disabled`, anything else is a startup error.
///
/// # Role resolution (nip98 mode only)
///
/// In `nip98` mode the authenticated pubkey is resolved to an
/// `AdminPrincipal` at request time via [`crate::api::admin::auth::resolve_admin_principal`]:
/// - `Operator/Config` if pubkey ∈ `RELAY_OPERATOR_PUBKEYS`
/// - `Operator/OwnerFallback` if pubkey == `RELAY_OWNER_PUBKEY` **and**
///   `RELAY_OPERATOR_PUBKEYS` is empty (evaluated from config, never runtime rows)
/// - `Moderator/Db` from the `relay_operators` table otherwise
/// - `None` → 403 (no fall-through role, ever)
///
/// Disabled mode is always read-only. NIP-98 mode is read-write per resolved
/// principal.
#[derive(Debug, Clone)]
pub enum AdminAuth {
    /// Authentication disabled. The operator has explicitly asserted
    /// that the admin API is protected at the network layer (reverse proxy,
    /// VPN, firewall). `Host`/`Origin` checks remain active as defense-in-depth.
    /// Selected by `BUZZ_ADMIN_AUTH=disabled`.
    /// Always read-only: `authorize()` resolves no principal for this mode, so
    /// mutation and staffing routes always 403.
    Disabled,
    /// NIP-98 HTTP Auth. Every request must carry an `Authorization: Nostr`
    /// header containing a signed kind-27235 event. The authenticated pubkey
    /// is resolved to an [`crate::api::admin::auth::AdminPrincipal`] at request
    /// time from config + DB. Selected by `BUZZ_ADMIN_AUTH=nip98` or by leaving
    /// `BUZZ_ADMIN_AUTH` unset (fail-secure default). Read-write per resolved
    /// principal; attributes mutations to a distinct human operator.
    Nip98,
}

/// Deny-by-default deployment-admin configuration. Mutation and staffing routes
/// require a resolved principal (NIP-98 only); disabled mode is always
/// read-only.
#[derive(Debug, Clone)]
pub struct AdminConfig {
    /// Exact admin HTTP authority.
    pub host: String,
    /// Authentication mode selected at startup.
    pub auth: AdminAuth,
    /// Optional admin SPA bundle directory.
    pub web_dir: Option<std::path::PathBuf>,
}

/// Relay-hosted policy content presented on join surfaces.
#[derive(Debug, Clone)]
pub struct JoinPolicyConfig {
    /// Operator-provided Terms of Service document in Markdown.
    pub terms_markdown: Option<String>,
    /// Operator-provided Privacy Policy document in Markdown.
    pub privacy_markdown: Option<String>,
    /// Whether join surfaces must collect an 18+ attestation.
    pub age_attestation_required: bool,
    /// Content-derived identifier binding receipts to the exact policy revision.
    pub version: String,
}

/// Optional KLIPY GIF-search integration owned by the relay operator.
///
/// The API key deliberately stays private and its [`Debug`] implementation is
/// redacted so dumping [`Config`] cannot disclose it.
#[derive(Clone)]
pub struct KlipyConfig {
    api_key: String,
}

impl KlipyConfig {
    /// Return the key only to the outbound KLIPY client.
    pub(crate) fn api_key(&self) -> &str {
        &self.api_key
    }
}

impl std::fmt::Debug for KlipyConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KlipyConfig")
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

/// Default Outscraper API host for Google Maps place searches.
const DEFAULT_OUTSCRAPER_API_BASE: &str = "https://api.app.outscraper.com";
/// Default Outscraper host that serves results for requests that run asynchronously.
const DEFAULT_OUTSCRAPER_POLL_BASE: &str = "https://api.outscraper.cloud";
/// Results one company may fetch through Discovery per calendar month when
/// `BUZZ_DISCOVERY_COMPANY_MONTHLY_RESULTS` is not set.
const DEFAULT_DISCOVERY_COMPANY_MONTHLY_RESULTS: i32 = 2000;

/// Wait between result polls for an asynchronous Outscraper request.
const OUTSCRAPER_POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Optional Outscraper prospect-search integration owned by the relay operator.
///
/// The API key deliberately stays private and its [`Debug`] implementation is
/// redacted so dumping [`Config`] cannot disclose it.
#[derive(Clone)]
pub struct DiscoveryConfig {
    api_key: String,
    api_base: String,
    poll_base: String,
    poll_interval: Duration,
    company_monthly_results: i32,
}

impl DiscoveryConfig {
    /// Build a configuration from an already-validated key and base URLs.
    pub(crate) fn new(api_key: String, api_base: String, poll_base: String) -> Self {
        Self {
            api_key,
            api_base,
            poll_base,
            poll_interval: OUTSCRAPER_POLL_INTERVAL,
            company_monthly_results: DEFAULT_DISCOVERY_COMPANY_MONTHLY_RESULTS,
        }
    }

    /// Results one company may fetch per calendar month (UTC).
    pub(crate) fn company_monthly_results(&self) -> i32 {
        self.company_monthly_results
    }

    /// Replace the per-company monthly result cap.
    pub(crate) fn with_company_monthly_results(mut self, cap: i32) -> Self {
        self.company_monthly_results = cap;
        self
    }

    /// Return the key only to the outbound Outscraper client.
    pub(crate) fn api_key(&self) -> &str {
        &self.api_key
    }

    /// Base URL of the search API.
    pub(crate) fn api_base(&self) -> &str {
        &self.api_base
    }

    /// Base URL that serves results of asynchronous requests.
    pub(crate) fn poll_base(&self) -> &str {
        &self.poll_base
    }

    /// Wait between result polls.
    pub(crate) fn poll_interval(&self) -> Duration {
        self.poll_interval
    }

    /// Shorten the poll wait so tests do not sleep for seconds.
    #[cfg(test)]
    pub(crate) fn with_poll_interval(mut self, poll_interval: Duration) -> Self {
        self.poll_interval = poll_interval;
        self
    }
}

impl std::fmt::Debug for DiscoveryConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiscoveryConfig")
            .field("api_key", &"[REDACTED]")
            .field("api_base", &self.api_base)
            .field("poll_base", &self.poll_base)
            .finish()
    }
}

/// Read the optional Outscraper integration from `OUTSCRAPER_API_KEY`,
/// `OUTSCRAPER_API_BASE`, `OUTSCRAPER_POLL_BASE` and
/// `BUZZ_DISCOVERY_COMPANY_MONTHLY_RESULTS` (a positive whole number, default
/// 2000). An unset or blank key means prospect search is not configured.
fn discovery_config_from_lookup(
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Option<DiscoveryConfig>, ConfigError> {
    let value = |name: &str| {
        lookup(name)
            .map(|raw| raw.trim().to_string())
            .filter(|raw| !raw.is_empty())
    };
    let Some(api_key) = value("OUTSCRAPER_API_KEY") else {
        return Ok(None);
    };
    let api_base =
        value("OUTSCRAPER_API_BASE").unwrap_or_else(|| DEFAULT_OUTSCRAPER_API_BASE.to_string());
    let poll_base =
        value("OUTSCRAPER_POLL_BASE").unwrap_or_else(|| DEFAULT_OUTSCRAPER_POLL_BASE.to_string());
    for (name, base) in [
        ("OUTSCRAPER_API_BASE", &api_base),
        ("OUTSCRAPER_POLL_BASE", &poll_base),
    ] {
        let parsed = url::Url::parse(base)
            .map_err(|_| ConfigError::InvalidValue(format!("{name} must be an http(s) URL")))?;
        if !matches!(parsed.scheme(), "http" | "https")
            || parsed.host_str().is_none()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err(ConfigError::InvalidValue(format!(
                "{name} must be an http(s) URL without a query or fragment"
            )));
        }
    }
    let company_monthly_results = match value("BUZZ_DISCOVERY_COMPANY_MONTHLY_RESULTS") {
        None => DEFAULT_DISCOVERY_COMPANY_MONTHLY_RESULTS,
        Some(raw) => raw
            .parse::<i32>()
            .ok()
            .filter(|cap| *cap > 0)
            .ok_or_else(|| {
                ConfigError::InvalidValue(
                    "BUZZ_DISCOVERY_COMPANY_MONTHLY_RESULTS must be a positive whole number"
                        .to_string(),
                )
            })?,
    };
    Ok(Some(
        DiscoveryConfig::new(api_key, api_base, poll_base)
            .with_company_monthly_results(company_monthly_results),
    ))
}

/// Email, key-custody, and Google configuration for account routes.
#[derive(Clone)]
pub struct AccountConfig {
    account_kek: Option<Arc<Zeroizing<[u8; 32]>>>,
    resend_api_key: Option<Arc<Zeroizing<String>>>,
    mail_from: Option<String>,
    mail_mode: Option<AccountMailMode>,
    google_client_ids: Vec<String>,
    google_jwks_url: Option<String>,
}

/// Checkout settings and public policy links for deployment-global account credits.
#[derive(Clone)]
pub struct PaymentsConfig {
    stripe_secret: Option<Arc<Zeroizing<String>>>,
    stripe_webhook_secret: Option<Arc<Zeroizing<String>>>,
    credit_terms_url: String,
    credit_acceptable_use_url: String,
    enabled: bool,
    merchant_id: Option<String>,
    merchant_key: Option<Arc<Zeroizing<String>>>,
    passphrase: Option<Arc<Zeroizing<String>>>,
    sandbox: bool,
    notify_url: Option<String>,
    hosting_monthly_zar_cents: Option<i64>,
}

impl PaymentsConfig {
    /// The PayFast merchant id, when one is configured (Signal Story's connection check).
    pub(crate) fn payfast_merchant_id(&self) -> Option<&str> {
        self.merchant_id.as_deref()
    }

    /// The PayFast passphrase, when one is configured.
    pub(crate) fn payfast_passphrase(&self) -> Option<&str> {
        self.passphrase.as_deref().map(|p| p.as_str())
    }

    /// Whether PayFast runs against the sandbox (`COLONY_PAYMENTS_SANDBOX`, true unless turned off).
    pub(crate) fn payfast_sandbox(&self) -> bool {
        self.sandbox
    }

    /// Public terms URL shared by hosted checkout and the desktop purchase flow.
    pub fn credit_terms_url(&self) -> &str {
        &self.credit_terms_url
    }

    /// Public acceptable use URL shared by hosted checkout and the desktop purchase flow.
    pub fn credit_acceptable_use_url(&self) -> &str {
        &self.credit_acceptable_use_url
    }

    #[cfg(test)]
    pub(crate) fn stripe_test_config() -> Self {
        payments_config_from_lookup(|key| match key {
            "STRIPE_SECRET_KEY" => Some("fake-api".into()),
            "STRIPE_WEBHOOK_SECRET" => Some("fake-webhook".into()),
            "COLONY_CREDITS_TERMS_URL" => Some("https://policies.example/custom-terms".into()),
            "COLONY_CREDITS_ACCEPTABLE_USE_URL" => {
                Some("https://policies.example/custom-use".into())
            }
            _ => None,
        })
        .expect("fake Stripe config")
    }

    /// Stripe takes precedence for credit checkout when both secrets are present.
    pub fn stripe_enabled(&self) -> bool {
        self.stripe_secret.is_some() && self.stripe_webhook_secret.is_some()
    }

    /// Whether Stripe uses a test-mode API credential.
    pub fn stripe_sandbox(&self) -> bool {
        self.stripe_secret()
            .is_some_and(|key| key.starts_with("sk_test_") || key.starts_with("rk_test_"))
    }

    pub(crate) fn stripe_secret(&self) -> Option<&str> {
        self.stripe_secret.as_deref().map(|value| value.as_str())
    }

    pub(crate) fn stripe_webhook_secret(&self) -> Option<&str> {
        self.stripe_webhook_secret
            .as_deref()
            .map(|value| value.as_str())
    }

    /// Whether credit checkout and subscription checkout are enabled.
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Configured PayFast merchant identifier.
    pub(crate) fn merchant_id(&self) -> Option<&str> {
        self.merchant_id.as_deref()
    }

    /// Configured PayFast merchant key.
    pub(crate) fn merchant_key(&self) -> Option<&str> {
        self.merchant_key.as_deref().map(|value| value.as_str())
    }

    /// Configured PayFast passphrase, if one is enabled.
    pub(crate) fn passphrase(&self) -> Option<&str> {
        self.passphrase.as_deref().map(|value| value.as_str())
    }

    /// Whether requests use PayFast's sandbox endpoints.
    pub fn sandbox(&self) -> bool {
        self.sandbox
    }

    /// Absolute public ITN callback URL configured for this deployment.
    pub(crate) fn notify_url(&self) -> Option<&str> {
        self.notify_url.as_deref()
    }

    /// Fixed ZAR charge for one monthly hosting subscription.
    pub fn hosting_monthly_zar_cents(&self) -> Option<i64> {
        self.hosting_monthly_zar_cents
    }
}

impl std::fmt::Debug for PaymentsConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaymentsConfig")
            .field("stripe_enabled", &self.stripe_enabled())
            .field("enabled", &self.enabled)
            .field(
                "merchant_id",
                &self.merchant_id.as_ref().map(|_| "[CONFIGURED]"),
            )
            .field(
                "merchant_key",
                &self.merchant_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field(
                "passphrase",
                &self.passphrase.as_ref().map(|_| "[REDACTED]"),
            )
            .field("sandbox", &self.sandbox)
            .field("notify_url", &self.notify_url)
            .field("hosting_monthly_zar_cents", &self.hosting_monthly_zar_cents)
            .finish()
    }
}

fn payments_config_from_lookup(
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<PaymentsConfig, ConfigError> {
    let parse_flag = |name: &str, default: bool| -> Result<bool, ConfigError> {
        match lookup(name).as_deref().map(str::trim) {
            None | Some("") => Ok(default),
            Some("true" | "1") => Ok(true),
            Some("false" | "0") => Ok(false),
            Some(_) => Err(ConfigError::InvalidValue(format!(
                "{name} must be true or false"
            ))),
        }
    };
    let secret = |name: &str| {
        lookup(name)
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .map(|s| Arc::new(Zeroizing::new(s)))
    };
    let stripe_secret = secret("STRIPE_SECRET_KEY");
    let stripe_webhook_secret = secret("STRIPE_WEBHOOK_SECRET");
    let policy_url = |name: &str, default: &str| -> Result<String, ConfigError> {
        let raw = lookup(name).unwrap_or_else(|| default.to_owned());
        let raw = raw.trim();
        let invalid = || {
            ConfigError::InvalidValue(format!(
                "{name} must be a public HTTPS URL without credentials, query, or fragment"
            ))
        };
        if raw.len() > 400 || raw.chars().any(char::is_whitespace) {
            return Err(invalid());
        }
        let parsed = url::Url::parse(raw).map_err(|_| invalid())?;
        if parsed.scheme() != "https"
            || parsed.host_str().is_none()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err(invalid());
        }
        // These URLs also appear as Markdown link destinations in Stripe consent text.
        let encoded = parsed
            .as_str()
            .replace('(', "%28")
            .replace(')', "%29")
            .replace('[', "%5B")
            .replace(']', "%5D");
        if encoded.len() > 400 {
            return Err(invalid());
        }
        Ok(encoded)
    };
    let credit_terms_url = policy_url(
        "COLONY_CREDITS_TERMS_URL",
        "https://colony.global/terms.html",
    )?;
    let credit_acceptable_use_url = policy_url(
        "COLONY_CREDITS_ACCEPTABLE_USE_URL",
        "https://colony.global/acceptable-use.html",
    )?;
    if stripe_secret.is_some() != stripe_webhook_secret.is_some() {
        return Err(ConfigError::InvalidValue(
            "Stripe requires both STRIPE_SECRET_KEY and STRIPE_WEBHOOK_SECRET".into(),
        ));
    }
    let enabled = parse_flag("COLONY_PAYMENTS_ENABLED", false)?;
    let sandbox = parse_flag("COLONY_PAYMENTS_SANDBOX", true)?;
    let merchant_id = lookup("PAYFAST_MERCHANT_ID")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let merchant_key = lookup("PAYFAST_MERCHANT_KEY")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .map(|value| Arc::new(Zeroizing::new(value)));
    let passphrase = lookup("PAYFAST_PASSPHRASE")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .map(|value| Arc::new(Zeroizing::new(value)));
    let notify_url = lookup("COLONY_PAYMENTS_NOTIFY_URL")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let hosting_monthly_zar_cents = match lookup("COLONY_HOSTING_MONTHLY_ZAR_CENTS") {
        Some(raw) => Some(
            raw.trim()
                .parse::<i64>()
                .ok()
                .filter(|value| *value >= 500)
                .ok_or_else(|| {
                    ConfigError::InvalidValue(
                        "COLONY_HOSTING_MONTHLY_ZAR_CENTS must be at least 500".to_owned(),
                    )
                })?,
        ),
        None => None,
    };
    if let Some(url) = notify_url.as_deref() {
        let parsed = url::Url::parse(url).map_err(|_| {
            ConfigError::InvalidValue("COLONY_PAYMENTS_NOTIFY_URL must be an absolute URL".into())
        })?;
        if !matches!(parsed.scheme(), "http" | "https")
            || parsed.host_str().is_none()
            || parsed.username() != ""
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
            || (enabled && !sandbox && parsed.scheme() != "https")
        {
            return Err(ConfigError::InvalidValue(
                "COLONY_PAYMENTS_NOTIFY_URL must be a secure HTTP(S) URL without credentials, query, or fragment".into(),
            ));
        }
    }
    if enabled
        && (merchant_id.is_none()
            || merchant_key.is_none()
            || passphrase.is_none()
            || notify_url.is_none())
    {
        return Err(ConfigError::InvalidValue(
            "enabled PayFast payments require merchant id, merchant key, passphrase, and notify URL".into(),
        ));
    }
    if enabled
        && !merchant_id.as_deref().is_some_and(|value| {
            value.len() == 8 && value.bytes().all(|byte| byte.is_ascii_digit())
        })
    {
        return Err(ConfigError::InvalidValue(
            "PAYFAST_MERCHANT_ID must be an eight digit merchant id".into(),
        ));
    }
    Ok(PaymentsConfig {
        stripe_secret,
        stripe_webhook_secret,
        credit_terms_url,
        credit_acceptable_use_url,
        enabled,
        merchant_id,
        merchant_key,
        passphrase,
        sandbox,
        notify_url,
        hosting_monthly_zar_cents,
    })
}

/// Configured way to deliver account verification and reset codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AccountMailMode {
    /// Send through the Resend HTTP API.
    Resend,
    /// Write delivery to the development and CI database sink.
    Log,
}

/// One email address permitted to begin an operator email-code sign-in.
///
/// Plain entries bind to the verified Colony account with the same address.
/// Alias entries bind the delivery address to an explicit operator public key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RelayOperatorEmail {
    /// Use the verified Colony account with this email address.
    Account(String),
    /// Deliver to `email` and issue a session for `pubkey` after verification.
    Alias {
        /// The normalized email address that receives the code.
        email: String,
        /// The normalized 64-character hexadecimal session subject.
        pubkey: String,
    },
}

impl RelayOperatorEmail {
    /// The normalized address that receives the code.
    pub(crate) fn email(&self) -> &str {
        match self {
            Self::Account(email) | Self::Alias { email, .. } => email,
        }
    }
}

/// Readiness of the operator email-code sign-in flow at relay startup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OperatorEmailLoginStatus {
    /// All required delivery and custody configuration is present.
    Enabled,
    /// No operator delivery addresses were configured.
    NoEmailsConfigured,
    /// Operator email login only sends through Resend, not a development sink.
    MailModeNotResend,
    /// The account key-encryption key required for hashes and cookies is absent.
    NoKek,
}

fn operator_email_login_status(
    emails: &[RelayOperatorEmail],
    accounts: &AccountConfig,
) -> OperatorEmailLoginStatus {
    if emails.is_empty() {
        OperatorEmailLoginStatus::NoEmailsConfigured
    } else if !matches!(accounts.mail_mode(), Some(AccountMailMode::Resend)) {
        OperatorEmailLoginStatus::MailModeNotResend
    } else if accounts.account_kek().is_none() {
        OperatorEmailLoginStatus::NoKek
    } else {
        OperatorEmailLoginStatus::Enabled
    }
}

impl AccountConfig {
    /// Return the current account key-encryption key without formatting it.
    pub(crate) fn account_kek(&self) -> Option<&[u8; 32]> {
        self.account_kek.as_deref().map(|key| &**key)
    }

    /// Return the Resend API token without formatting it.
    pub(crate) fn resend_api_key(&self) -> Option<&str> {
        self.resend_api_key.as_deref().map(|key| key.as_str())
    }

    /// Return the configured sender address.
    pub(crate) fn mail_from(&self) -> Option<&str> {
        self.mail_from.as_deref()
    }

    /// Return the configured mail delivery mode.
    pub(crate) fn mail_mode(&self) -> Option<AccountMailMode> {
        self.mail_mode
    }

    /// Whether signup and reset email delivery is configured for the relay.
    pub fn has_mail_delivery(&self) -> bool {
        self.mail_mode.is_some()
    }

    /// Return configured Google OAuth client audiences.
    pub(crate) fn google_client_ids(&self) -> &[String] {
        &self.google_client_ids
    }

    /// Return a test-only Google JWKS URL override, when configured.
    pub(crate) fn google_jwks_url(&self) -> Option<&str> {
        self.google_jwks_url.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn test_config(
        account_kek: Option<[u8; 32]>,
        mail_mode: Option<AccountMailMode>,
        google_client_ids: Vec<String>,
        google_jwks_url: Option<String>,
    ) -> Self {
        Self {
            account_kek: account_kek.map(|key| Arc::new(Zeroizing::new(key))),
            resend_api_key: None,
            mail_from: None,
            mail_mode,
            google_client_ids,
            google_jwks_url,
        }
    }
}

impl std::fmt::Debug for AccountConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountConfig")
            .field(
                "account_kek",
                &self.account_kek.as_ref().map(|_| "[REDACTED]"),
            )
            .field(
                "resend_api_key",
                &self.resend_api_key.as_ref().map(|_| "[REDACTED]"),
            )
            .field("mail_from", &self.mail_from)
            .field(
                "mail_mode",
                &self.mail_mode.map(|mode| match mode {
                    AccountMailMode::Resend => "resend",
                    AccountMailMode::Log => "log",
                }),
            )
            .field("google_client_ids", &self.google_client_ids)
            .field(
                "google_jwks_url",
                &self.google_jwks_url.as_ref().map(|_| "[CONFIGURED]"),
            )
            .finish()
    }
}

fn account_config_from_lookup(
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<AccountConfig, ConfigError> {
    let account_kek = match lookup("COLONY_ACCOUNT_KEK") {
        Some(mut encoded) => {
            let decoded = BASE64.decode(encoded.trim());
            encoded.zeroize();
            let mut bytes = decoded.map_err(|_| {
                ConfigError::InvalidValue(
                    "COLONY_ACCOUNT_KEK must be base64 for exactly 32 random bytes".to_owned(),
                )
            })?;
            if bytes.len() != 32 {
                bytes.zeroize();
                return Err(ConfigError::InvalidValue(
                    "COLONY_ACCOUNT_KEK must be base64 for exactly 32 random bytes".to_owned(),
                ));
            }
            let mut key = [0_u8; 32];
            key.copy_from_slice(&bytes);
            bytes.zeroize();
            Some(Arc::new(Zeroizing::new(key)))
        }
        None => None,
    };

    let resend_api_key = lookup("RESEND_API_KEY")
        .filter(|value| !value.trim().is_empty())
        .map(|value| Arc::new(Zeroizing::new(value)));
    let raw_sink = lookup("COLONY_MAIL_SINK")
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());
    let mail_mode = match (resend_api_key.is_some(), raw_sink.as_deref()) {
        (true, Some("log")) => {
            return Err(ConfigError::InvalidValue(
                "COLONY_MAIL_SINK=log cannot be used when RESEND_API_KEY is set".to_owned(),
            ));
        }
        (_, Some("log")) => Some(AccountMailMode::Log),
        (true, None) => Some(AccountMailMode::Resend),
        (false, None) => None,
        (_, Some(value)) => {
            return Err(ConfigError::InvalidValue(format!(
                "COLONY_MAIL_SINK must be log when set; got {value:?}"
            )));
        }
    };

    let mail_from = lookup("COLONY_MAIL_FROM")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    if mail_mode == Some(AccountMailMode::Resend) && mail_from.is_none() {
        return Err(ConfigError::InvalidValue(
            "COLONY_MAIL_FROM is required when RESEND_API_KEY is set".to_owned(),
        ));
    }

    let google_client_ids: Vec<String> = lookup("COLONY_GOOGLE_CLIENT_IDS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .collect();

    let google_jwks_url = lookup("COLONY_GOOGLE_JWKS_URL")
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    if let Some(jwks_url) = google_jwks_url.as_deref() {
        if mail_mode != Some(AccountMailMode::Log) {
            return Err(ConfigError::InvalidValue(
                "COLONY_GOOGLE_JWKS_URL is only allowed with COLONY_MAIL_SINK=log".to_owned(),
            ));
        }
        let parsed_url = reqwest::Url::parse(jwks_url).map_err(|_| {
            ConfigError::InvalidValue(
                "COLONY_GOOGLE_JWKS_URL must be an absolute HTTP or HTTPS URL".to_owned(),
            )
        })?;
        if !matches!(parsed_url.scheme(), "http" | "https")
            || parsed_url.host_str().is_none()
            || !parsed_url.username().is_empty()
            || parsed_url.password().is_some()
        {
            return Err(ConfigError::InvalidValue(
                "COLONY_GOOGLE_JWKS_URL must be an absolute HTTP or HTTPS URL without credentials"
                    .to_owned(),
            ));
        }
    }

    if account_kek.is_none() && (mail_mode.is_some() || !google_client_ids.is_empty()) {
        return Err(ConfigError::InvalidValue(
            "COLONY_ACCOUNT_KEK is required when account login is configured".to_owned(),
        ));
    }

    Ok(AccountConfig {
        account_kek,
        resend_api_key,
        mail_from,
        mail_mode,
        google_client_ids,
        google_jwks_url,
    })
}

/// Maximum configured jitter, leaving ten seconds of the hard-drain budget for
/// WebSocket close-frame delivery after the final delayed cancellation.
pub const MAX_DRAIN_JITTER_MS: u64 = 20_000;

/// Relay runtime configuration, loaded from environment variables.
#[derive(Debug, Clone)]
pub struct Config {
    /// Address the relay HTTP/WebSocket server binds to.
    pub bind_addr: SocketAddr,
    /// Postgres database connection URL.
    pub database_url: String,
    /// Optional read-replica connection URL (e.g. an Aurora `cluster-ro-`
    /// endpoint). Unset means all reads stay on the writer.
    pub read_database_url: Option<String>,
    /// Replica read budget `B` in milliseconds (`BUZZ_REPLICA_READ_MAX_AGE_MS`).
    /// `0` (the default) disables bounded-staleness replica routing; see
    /// [`buzz_db::DbConfig::replica_read_max_age_ms`].
    pub replica_read_max_age_ms: u64,

    /// Upper bound, in milliseconds, of the per-connection random delay applied
    /// when sending the `1012 Service Restart` close frame during graceful
    /// shutdown (`BUZZ_DRAIN_JITTER_MS`). Each live connection is closed after
    /// an independent delay drawn uniformly from `[1, drain_jitter_ms]` when
    /// jitter is enabled, which
    /// spreads client reconnects across the window instead of releasing the
    /// whole pod's sockets in one instant (the reconnect thundering herd that
    /// drives DB pool-timeout bursts on rolling deploys).
    ///
    /// Default `0` reproduces the previous all-at-once close. Values above
    /// [`MAX_DRAIN_JITTER_MS`] are capped, leaving headroom under the relay's
    /// 30-second hard-drain timeout for close-frame delivery.
    pub drain_jitter_ms: u64,
    /// Redis connection URL used by the pub/sub manager.
    pub redis_url: String,
    /// Maximum connections in the shared Redis pool. Defaults to 16.
    ///
    /// deadpool's own default is `CPU_COUNT * 2`, which on a 2-vCPU relay
    /// pod is only 4 — small enough that rate-limit checks, presence, and
    /// pub/sub publishes queue behind each other under load.
    pub redis_pool_size: usize,
    /// Maximum connections in the Postgres writer/reader pools. Defaults to 50.
    ///
    /// The `buzz-db` default of 20 was sized for a handful of pods against
    /// `max_connections=100`. Against Aurora (~5,000 connections) that cap
    /// is the binding constraint: a burst of concurrent handlers exhausts
    /// the per-pod pool and requests fail on acquire timeout while the
    /// database sits idle.
    pub db_pool_size: u32,
    /// Maximum connections in the Postgres read-replica pool
    /// (`BUZZ_DB_READ_POOL_SIZE`). Defaults to `db_pool_size`. Sized
    /// independently so reader capacity can be tuned against the replica's
    /// headroom without touching the writer pool.
    pub db_read_pool_size: Option<u32>,
    /// Public WebSocket URL of this relay, advertised in NIP-11.
    pub relay_url: String,
    /// Public WebSocket URL of the dedicated device-pairing relay, when configured.
    pub pairing_relay_url: Option<String>,
    /// Maximum number of concurrent WebSocket connections.
    pub max_connections: usize,
    /// Maximum number of concurrently executing message handlers.
    pub max_concurrent_handlers: usize,
    /// Per-connection outbound message buffer size (number of messages).
    pub send_buffer_size: usize,
    /// Maximum inbound WebSocket frame size in bytes.
    pub max_frame_bytes: usize,
    /// Number of consecutive buffer-full events tolerated before cancelling a slow client.
    pub slow_client_grace_limit: u8,
    /// Authentication provider configuration.
    pub auth: buzz_auth::AuthConfig,
    /// Email, password, Google, and server-held account key configuration.
    pub accounts: AccountConfig,
    /// Optional PayFast credit and hosting payments configuration.
    pub payments: PaymentsConfig,
    /// Cloud agents (agents that work on their own machine). Off unless configured.
    pub cloud_agents: crate::cloud_agents::config::CloudAgentsConfig,
    /// Whether REST API requests must present a valid token. Independent of
    /// WebSocket protocol auth, which is *always* required by REQ/EVENT/COUNT.
    pub require_auth_token: bool,
    /// Comma-separated list of allowed CORS origins.
    /// If empty, permissive CORS is used (dev mode).
    /// Example: "tauri://localhost,http://localhost:3000"
    pub cors_origins: Vec<String>,
    /// Optional hex-encoded private key for the relay's signing keypair.
    /// If absent, a fresh keypair is generated at startup.
    pub relay_private_key: Option<String>,
    /// Optional Unix Domain Socket path. When set, the relay also listens on this
    /// UDS for traffic (e.g. service mesh sidecar). Health probes still use TCP.
    pub uds_path: Option<String>,
    /// TCP port for the health-only router (`/_liveness`, `/_readiness`, `/_status`).
    /// Separate from the app router so K8s probes bypass Istio and auth middleware.
    pub health_port: u16,
    /// TCP port for the Prometheus metrics exporter (`GET /metrics`).
    pub metrics_port: u16,

    /// When true, NIP-42 pubkey-only authentication (no API token) is
    /// restricted to pubkeys in the `pubkey_allowlist` table. Users with valid
    /// API tokens bypass the allowlist entirely.
    /// Applies to all NIP-42 pubkey-only connections, regardless of `require_auth_token`.
    pub pubkey_allowlist_enabled: bool,

    /// When true, every authenticated request must also pass a relay-level
    /// membership check against the `relay_members` table.
    /// When false (default), the check is a no-op and all authenticated callers
    /// are permitted regardless of auth method (API token, NIP-42).
    pub require_relay_membership: bool,

    /// Optional hex-encoded pubkey of the relay owner.
    /// When set, this pubkey is automatically bootstrapped into `relay_members`
    /// with the `owner` role on first startup.
    pub relay_owner_pubkey: Option<String>,

    /// Canonical HTTP origin of the deployment-global operator API.
    ///
    /// Every operator NIP-98 `u` tag is verified against this origin, independent
    /// of the inbound HTTP `Host` header and tenant registry. Required only to
    /// *use* the community-provisioning endpoints: when it is unset, those
    /// endpoints fail closed at request time (see
    /// `api::operator::authorize_operator_request`). It is NOT required at boot
    /// even when `RELAY_OPERATOR_PUBKEYS` is set, because that allowlist is
    /// shared with the NIP-98 admin console, which needs no origin. Set via
    /// `RELAY_OPERATOR_API_ORIGIN` as an `http://` or `https://` origin with no
    /// path, query, or fragment.
    pub relay_operator_api_origin: Option<String>,

    /// Deployment-level relay operator pubkeys allowed to use the
    /// `/operator/communities` management endpoints.
    ///
    /// Unlike `relay_owner_pubkey` (a role *within* the deployment community),
    /// operators span tenants: they may create new communities and bootstrap
    /// initial owners, but hold no implicit tenant membership row.
    /// Empty (the default) disables community provisioning entirely — fail closed.
    ///
    /// Set via `RELAY_OPERATOR_PUBKEYS` as a comma-separated list of 64-char
    /// hex pubkeys. Invalid entries are rejected at startup (config error), not
    /// skipped — a typo must not silently disable an operator.
    pub relay_operator_pubkeys: Vec<String>,

    /// Deployment-level email addresses allowed to begin an emailed operator
    /// session. Plain entries require a matching verified Colony account;
    /// aliases name the delivery address and target public key explicitly.
    /// Every resulting key must still appear in [`Self::relay_operator_pubkeys`]
    /// before a cookie is minted.
    ///
    /// Set via `RELAY_OPERATOR_EMAILS` as a comma-separated list of either
    /// `email` or `email=64-char-hex-pubkey`. Entries are trimmed and
    /// normalized at startup; invalid entries fail startup rather than silently
    /// weakening or disabling the allowlist.
    pub relay_operator_emails: Vec<RelayOperatorEmail>,

    /// Allow NIP-OA owner attestation for relay membership.
    ///
    /// When `true` and `require_relay_membership` is also `true`, agents
    /// bearing a valid NIP-OA `auth` tag can authenticate by proving their
    /// owner is a relay member. The agent gets session-scoped access.
    ///
    /// On open relays (`require_relay_membership = false`), NIP-OA owner
    /// extraction for agent→owner backfill happens unconditionally (the
    /// signature is cryptographically self-proving). This flag only controls
    /// whether NIP-OA can grant membership access on closed relays.
    ///
    /// Default: `false`. Set via `BUZZ_ALLOW_NIP_OA_AUTH=true`.
    pub allow_nip_oa_auth: bool,

    /// Domain suffix for member self-serve community creation.
    ///
    /// When set, an authenticated signer can create `<slug>.<domain>` and
    /// becomes its owner. `None` disables the self-serve endpoints.
    pub self_provision_domain: Option<String>,

    /// Allow signers without an existing community membership to create their
    /// first community. Requires `self_provision_domain` and enables the
    /// shared Redis-backed IP and deployment creation limits below.
    pub self_provision_public: bool,

    /// Public-mode community creation attempts allowed per source IP per hour.
    pub self_provision_public_ip_limit: u32,

    /// Public-mode community creation attempts allowed across the relay deployment per hour.
    pub self_provision_public_global_limit: u32,

    /// Relay-owned KLIPY integration. Unset means GIF search is not advertised
    /// and its proxy routes return 404.
    pub klipy: Option<KlipyConfig>,

    /// Relay-owned Outscraper prospect search. Unset means `POST
    /// /discovery/search` answers 503 with a plain "not set up" message.
    pub discovery: Option<DiscoveryConfig>,

    /// Media storage configuration (S3/MinIO).
    pub media: buzz_media::MediaConfig,
    /// Maximum concurrent media uploads handled by one relay process.
    pub media_max_concurrent_uploads: usize,
    /// Maximum concurrent media uploads accepted from one pubkey.
    pub media_max_concurrent_uploads_per_pubkey: u32,
    /// Maximum media upload starts accepted from one pubkey per minute.
    pub media_uploads_per_minute: u32,

    /// Whether tamper-evident event/media audit logging is enabled. Defaults to true.
    /// This does not control the separate `moderation_actions` audit trail.
    /// Set `BUZZ_AUDIT_ENABLED=false` for deployments that do not require it.
    pub audit_enabled: bool,

    /// Optional override for ephemeral channel TTL (in seconds).
    /// When set, any channel created with a TTL tag will use this value instead
    /// of the client-provided one. Useful for testing ephemeral expiry quickly.
    /// Example: `BUZZ_EPHEMERAL_TTL_OVERRIDE=60` → all ephemeral channels expire
    /// 60 seconds after the last message.
    pub ephemeral_ttl_override: Option<i32>,

    /// Root directory for the relay's local git scratch. No authoritative
    /// repository state lives here — runtime reads/writes hydrate ephemeral
    /// repos from object storage per request. Temporary workspaces, buffered
    /// subprocess output, and the disposable immutable pack cache live below
    /// this path.
    /// Repo-name uniqueness lives in Postgres (`git_repo_names`), not on disk,
    /// so this directory need not be persistent or shared across replicas.
    pub git_repo_path: std::path::PathBuf,
    /// Parent directory for process-isolated immutable pack cache sessions.
    pub git_pack_cache_path: std::path::PathBuf,
    /// Maximum pack file size for git push (bytes). Default: 500 MB.
    pub git_max_pack_bytes: u64,
    /// Maximum total bytes materialized for one git repo request. Default: 1 GB.
    ///
    /// This bounds clone/fetch hydration work across a repo's historical pack
    /// set rather than only bounding one incoming push body.
    pub git_max_repo_bytes: u64,
    /// Maximum bytes retained in the process-local immutable pack/index cache.
    /// Zero disables retention while preserving request-local hydration.
    pub git_pack_cache_max_bytes: u64,
    /// Maximum pack digests populated concurrently in one relay process.
    pub git_pack_cache_max_concurrent_populations: usize,
    /// Maximum number of repos per pubkey. Default: 100.
    pub git_max_repos_per_pubkey: u32,
    /// Maximum concurrent git subprocess operations. Default: 20.
    pub git_max_concurrent_ops: usize,
    /// HMAC secret for git pre-receive hook callbacks.
    /// Used to authenticate internal policy endpoint requests.
    pub git_hook_hmac_secret: String,

    /// Exact HTTPS hosts accepted for Factory pull request links.
    /// Empty means no external provider host is configured.
    pub factory_pr_allowed_hosts: Vec<String>,

    /// Whether NIP-PL push discovery, lease acceptance, matching, and delivery
    /// are enabled for this deployment. Defaults to false.
    pub push_enabled: bool,
    /// Descriptor key identifier accepted in kind:30350 `exec` tags.
    pub push_executor_key_id: String,
    /// Exact HTTPS gateway endpoint used to submit client-authorized APNs delivery capabilities.
    /// Required while push is enabled. An explicitly empty setting is allowed
    /// only while push is disabled.
    pub push_gateway_delivery_url: Option<url::Url>,
    /// Hard timeout for one gateway delivery request.
    pub push_gateway_timeout: Duration,

    /// Optional relay-hosted policy shown on join surfaces. Disabled when no
    /// documents or age attestation are configured.
    pub join_policy: Option<JoinPolicyConfig>,

    /// Deployment-admin API and SPA configuration. Absent means the surface is disabled.
    pub admin: Option<AdminConfig>,

    /// Optional path to the web UI `dist/` directory.
    /// When set, the relay serves the invite landing page and its static assets.
    /// When unset, no static file serving happens (relay behaves as before).
    pub web_dir: Option<std::path::PathBuf>,
    /// Whether the configured web bundle serves Git browser routes in addition
    /// to the public invite landing page. Defaults to false.
    pub serve_git_web_gui: bool,

    /// Proof that the Signal Story test clock is allowed (`SS_ENV` is dev or canary and
    /// `SS_TEST_CLOCK` asked for it). `None` means the test clock is off. Offset clocks
    /// can only be built from this value, so offsets cannot be wired in without it.
    pub ss_test_clock: Option<TestClockAllowed>,
    /// Signal Story settings (`SS_*`).
    pub ss: SsConfig,
}

/// Which deployment this relay is: decides what is allowed to run.
///
/// `SS_ENV` is matched EXACTLY: `dev`, `canary` or `prod`, lower case, no spaces. Unset or empty
/// is [`SsEnv::Unset`], which is never treated as dev. Any other text (`Dev`, `production`,
/// `staging`, ` dev`) is a startup error: a typo must never unlock something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SsEnv {
    /// `SS_ENV` is unset or empty. Nothing that is gated on dev or canary is allowed.
    Unset,
    /// A developer machine or a CI run. Only when `SS_ENV` is exactly `dev`.
    Dev,
    /// The canary deployment (develop, deployed on every merge).
    Canary,
    /// Production.
    Prod,
}

impl SsEnv {
    fn parse(raw: Option<&str>) -> Result<Self, ConfigError> {
        match raw {
            None | Some("") => Ok(Self::Unset),
            Some("dev") => Ok(Self::Dev),
            Some("canary") => Ok(Self::Canary),
            Some("prod") => Ok(Self::Prod),
            Some(other) => Err(ConfigError::InvalidValue(format!(
                "SS_ENV must be exactly dev, canary or prod (lower case), not {other:?}"
            ))),
        }
    }

    /// True only for an explicit `dev` or `canary`. Use this for any NEW gate on those two
    /// environments. Unset is false.
    ///
    /// The test clock guard does not call this: it is decided in buzz-core by
    /// `TestClockAllowed::check`, the only place that can issue the witness, and it works on the
    /// raw `SS_ENV` text. The test `clock_guard_and_ss_env_agree_on_dev_or_canary` fails if the
    /// two ever disagree on any spelling, so there is no second rule to keep in step by hand.
    /// No production caller yet.
    pub fn is_dev_or_canary(self) -> bool {
        matches!(self, Self::Dev | Self::Canary)
    }

    fn describe(self) -> &'static str {
        match self {
            Self::Unset => "unset",
            Self::Dev => "dev",
            Self::Canary => "canary",
            Self::Prod => "prod",
        }
    }
}

/// Signal Story settings, read from `SS_*` variables.
#[derive(Clone)]
pub struct SsConfig {
    /// `SS_ENV`: exactly dev, canary or prod; unset is [`SsEnv::Unset`], never dev.
    pub env: SsEnv,
    /// `SS_TEST_ENDPOINTS=1`: the test-only endpoints exist. Refused unless `SS_ENV` is exactly dev.
    pub test_endpoints: bool,
    /// `SS_MIGRATION_DATABASE_URL`: the table owner's URL. When set, migrations and partition
    /// maintenance run as that role and `DATABASE_URL` is the restricted `ss_app` role.
    /// When unset, one role does both (local development).
    pub migration_database_url: Option<String>,
    /// `SS_PUBLIC_ORIGIN`: where the apps and e-mailed links reach this relay, for example
    /// `https://api.canary.signalstory.co.za`. Sign-in links are built from it and every signed
    /// request must be signed for a URL under it. Unset means Signal Story sign-in is off: no
    /// link is sent and no request is accepted as an admin.
    pub public_origin: Option<String>,
    /// `SS_BOOTSTRAP_RESEND_KEY`: the Resend key used to send sign-in mail only until the
    /// email_sending connection is connected. Never shown.
    pub bootstrap_resend_key: Option<String>,
    /// `SS_MAIL_FROM`: the sender of sign-in mail, as `Name <address>` or a bare address. There is
    /// no default in code. It is required whenever sign-in mail is switched on (`SS_PUBLIC_ORIGIN`
    /// or `SS_BOOTSTRAP_RESEND_KEY` set), and startup fails if it is missing or malformed.
    pub mail_from: Option<String>,
    /// `SS_SECRETS_KEK`: base64 for exactly 32 bytes. Seals the keys admins type into the
    /// Connections screen. Unset means keys cannot be saved or checked (fail closed). A value that
    /// is not 32 bytes of base64 stops startup. Never shown.
    pub secrets_kek: Option<Arc<Zeroizing<[u8; 32]>>>,
    /// `SS_PORTAL_HOST`: the host the owner portal is served on, for example
    /// `my.canary.signalstory.co.za` (a port is allowed for local runs). On that host the relay
    /// answers only the portal API, notice links and the portal app; everything else is 404.
    /// Unset means the portal host is off.
    pub portal_host: Option<String>,
    /// `SS_PREVIEW_HOST`: the separate host built previews are served on. Required when
    /// `SS_PORTAL_HOST` is set (the portal's content security policy names it) and never the same
    /// host as the portal.
    pub preview_host: Option<String>,
    /// `SS_PORTAL_DIR`: the folder holding the built portal app (`index.html` and `assets/`).
    /// Required when `SS_PORTAL_HOST` is set; the release image sets it.
    pub portal_dir: Option<std::path::PathBuf>,
}

impl std::fmt::Debug for SsConfig {
    /// The migration URL and the mail key are secrets: show only whether they are set.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SsConfig")
            .field("env", &self.env)
            .field("test_endpoints", &self.test_endpoints)
            .field(
                "migration_database_url",
                &self.migration_database_url.as_ref().map(|_| "<set>"),
            )
            .field("public_origin", &self.public_origin)
            .field(
                "bootstrap_resend_key",
                &self.bootstrap_resend_key.as_ref().map(|_| "<set>"),
            )
            .field("mail_from", &self.mail_from)
            .field("kek", &self.secrets_kek.as_ref().map(|_| "<set>"))
            .field("portal_host", &self.portal_host)
            .field("preview_host", &self.preview_host)
            .field("portal_dir", &self.portal_dir)
            .finish()
    }
}

impl SsConfig {
    /// Read and validate the `SS_*` settings through `lookup`.
    pub fn from_lookup<F>(lookup: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let env = SsEnv::parse(lookup("SS_ENV").as_deref())?;
        let test_endpoints = match lookup("SS_TEST_ENDPOINTS")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "" | "0" | "false" => false,
            "1" | "true" => true,
            other => {
                return Err(ConfigError::InvalidValue(format!(
                    "SS_TEST_ENDPOINTS must be 1 or 0, not {other:?}"
                )))
            }
        };
        // Fail closed: test endpoints need an explicit `SS_ENV=dev`. Unset, canary and prod all
        // refuse. (Canary is refused on purpose: the brief and the phase constraints say the
        // relay must not start with test endpoints on canary or prod.)
        if test_endpoints && env != SsEnv::Dev {
            return Err(ConfigError::InvalidValue(format!(
                "SS_TEST_ENDPOINTS is not allowed unless SS_ENV is exactly dev (SS_ENV is {})",
                env.describe()
            )));
        }
        let migration_database_url = lookup("SS_MIGRATION_DATABASE_URL")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        // Only a deployed host (canary or prod) or a developer with a split-role database sets the
        // owner URL, and every one of them also names its environment. An owner URL with no
        // `SS_ENV` means a deploy forgot the variable, so refuse rather than start as `Unset`.
        if migration_database_url.is_some() && env == SsEnv::Unset {
            return Err(ConfigError::InvalidValue(
                "SS_MIGRATION_DATABASE_URL is set but SS_ENV is not: set SS_ENV to dev, canary or prod"
                    .to_string(),
            ));
        }
        let public_origin = match lookup("SS_PUBLIC_ORIGIN")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        {
            None => None,
            Some(raw) => Some(parse_public_origin(&raw)?),
        };
        let bootstrap_resend_key = lookup("SS_BOOTSTRAP_RESEND_KEY")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        // Fail closed: no sender is ever invented. A malformed value is refused even when mail is
        // off; a missing one is refused when mail is on.
        let mail_from = match lookup("SS_MAIL_FROM")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
        {
            Some(raw) => Some(parse_mail_from(&raw)?),
            None => None,
        };
        if mail_from.is_none() && (public_origin.is_some() || bootstrap_resend_key.is_some()) {
            return Err(ConfigError::InvalidValue(
                "SS_MAIL_FROM is required when SS_PUBLIC_ORIGIN or SS_BOOTSTRAP_RESEND_KEY is set: \
                 use the form \"Signal Story <no-reply@example.invalid>\" with your own address"
                    .to_string(),
            ));
        }
        let secrets_kek = parse_secrets_kek(lookup("SS_SECRETS_KEK"))?;
        let portal_host = lookup("SS_PORTAL_HOST")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(|raw| parse_host("SS_PORTAL_HOST", &raw))
            .transpose()?;
        let preview_host = lookup("SS_PREVIEW_HOST")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(|raw| parse_host("SS_PREVIEW_HOST", &raw))
            .transpose()?;
        let portal_dir = lookup("SS_PORTAL_DIR")
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(std::path::PathBuf::from);
        if portal_host.is_some() {
            if preview_host.is_none() {
                return Err(ConfigError::InvalidValue(
                    "SS_PORTAL_HOST is set but SS_PREVIEW_HOST is not: the portal's content \
                     security policy names the preview host"
                        .to_string(),
                ));
            }
            if portal_dir.is_none() {
                return Err(ConfigError::InvalidValue(
                    "SS_PORTAL_HOST is set but SS_PORTAL_DIR is not: point it at the built portal app"
                        .to_string(),
                ));
            }
        }
        // Three different origins: the owner portal, the AI-built previews and the admin API. If
        // two shared a host, a preview's code would run beside the owner's session, or the admin
        // API would sit behind the portal's host rules.
        if portal_host.is_some() && portal_host == preview_host {
            return Err(ConfigError::InvalidValue(
                "SS_PORTAL_HOST and SS_PREVIEW_HOST must be different hosts".to_string(),
            ));
        }
        if let Some(origin) = &public_origin {
            let api_host = url::Url::parse(origin).ok().and_then(|u| {
                u.host_str().map(|h| {
                    normalize_host(&match u.port() {
                        Some(port) => format!("{h}:{port}"),
                        None => h.to_string(),
                    })
                })
            });
            if api_host.is_some() && api_host == portal_host {
                return Err(ConfigError::InvalidValue(
                    "SS_PORTAL_HOST must not be the same host as SS_PUBLIC_ORIGIN (the admin API)"
                        .to_string(),
                ));
            }
            if api_host.is_some() && api_host == preview_host {
                return Err(ConfigError::InvalidValue(
                    "SS_PREVIEW_HOST must not be the same host as SS_PUBLIC_ORIGIN (the admin API)"
                        .to_string(),
                ));
            }
        }
        Ok(Self {
            env,
            test_endpoints,
            migration_database_url,
            public_origin,
            bootstrap_resend_key,
            mail_from,
            secrets_kek,
            portal_host,
            preview_host,
            portal_dir,
        })
    }

    /// With the portal host on, the built app must be where `SS_PORTAL_DIR` says: refuse to start
    /// rather than answer every owner with a 500.
    pub fn check_portal_dir(&self) -> Result<(), ConfigError> {
        if self.portal_host.is_none() {
            return Ok(());
        }
        let Some(dir) = &self.portal_dir else {
            return Ok(());
        };
        if !dir.join("index.html").is_file() {
            return Err(ConfigError::InvalidValue(format!(
                "SS_PORTAL_DIR={} does not contain index.html (build portals/client first)",
                dir.display()
            )));
        }
        Ok(())
    }
}

/// The one spelling of a host for comparing: lower case, no surrounding space, no default port
/// (`:443` or `:80`, which a proxy may add and a browser leaves out) and no trailing dot. Any
/// other port is part of the name. Both the configured hosts and the `Host` header of a request
/// go through this, so they are compared the same way.
pub(crate) fn normalize_host(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    let name = lower
        .strip_suffix(":443")
        .or_else(|| lower.strip_suffix(":80"))
        .unwrap_or(&lower);
    name.strip_suffix('.').unwrap_or(name).to_owned()
}

/// A host name as the `Host` header carries it: letters, digits, dots and hyphens, with an
/// optional `:port`. No scheme, path, user or wildcard. Returned in the [`normalize_host`]
/// spelling: lower case, a default port and a trailing dot dropped.
fn parse_host(var: &str, raw: &str) -> Result<String, ConfigError> {
    let bad = || {
        ConfigError::InvalidValue(format!(
            "{var} must be a host name such as my.example.com (no scheme or path), not {raw:?}"
        ))
    };
    let lower = normalize_host(raw);
    let (name, port) = match lower.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (lower.as_str(), None),
    };
    if let Some(port) = port {
        if port.is_empty() || port.len() > 5 || !port.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
    }
    let labels_ok = !name.is_empty()
        && name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
    if !labels_ok {
        return Err(bad());
    }
    Ok(lower)
}

/// `SS_SECRETS_KEK`: base64 for exactly 32 random bytes, or unset. The text is zeroized once decoded.
fn parse_secrets_kek(raw: Option<String>) -> Result<Option<Arc<Zeroizing<[u8; 32]>>>, ConfigError> {
    let Some(mut encoded) = raw else {
        return Ok(None);
    };
    let decoded = BASE64.decode(encoded.trim());
    let blank = encoded.trim().is_empty();
    encoded.zeroize();
    if blank {
        return Ok(None);
    }
    let invalid = || {
        ConfigError::InvalidValue(
            "SS_SECRETS_KEK must be base64 for exactly 32 random bytes".to_owned(),
        )
    };
    let mut bytes = decoded.map_err(|_| invalid())?;
    if bytes.len() != 32 {
        bytes.zeroize();
        return Err(invalid());
    }
    let mut key = [0_u8; 32];
    key.copy_from_slice(&bytes);
    bytes.zeroize();
    Ok(Some(Arc::new(Zeroizing::new(key))))
}

/// Signal Story sign-in (`SS_PUBLIC_ORIGIN`) needs `COLONY_ACCOUNT_KEK`: every email, IP and token
/// is stored only as a keyed hash. Fail closed at startup rather than run with sign-in silently off.
fn ss_sign_in_needs_account_key(
    ss: &SsConfig,
    accounts: &AccountConfig,
) -> Result<(), ConfigError> {
    if ss.public_origin.is_some() && accounts.account_kek().is_none() {
        return Err(ConfigError::InvalidValue(
            "SS_PUBLIC_ORIGIN is set but COLONY_ACCOUNT_KEK is not: Signal Story sign-in needs it \
             to hash emails, addresses and tokens"
                .to_owned(),
        ));
    }
    Ok(())
}

/// The payments settings for a relay running as `ss`: parsed from `lookup`, then refused when this
/// is the canary and the merchant is live. Startup reads its settings through this one function,
/// so the refusal cannot be dropped without the test below failing.
fn payments_config_for_ss(
    ss: &SsConfig,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<PaymentsConfig, ConfigError> {
    let payments = payments_config_from_lookup(lookup)?;
    ss_canary_refuses_live_merchant(ss, &payments)?;
    Ok(payments)
}

/// `SS_ENV=canary` with PayFast out of sandbox mode (`COLONY_PAYMENTS_SANDBOX` off) is a live
/// merchant on the test server. The setting defaults to sandbox, so this only fires when someone
/// turned it off. Refused at startup; the PayFast connection check also refuses it
/// (`live_merchant_on_canary`), so a missed deploy file cannot reach a live account either way.
fn ss_canary_refuses_live_merchant(
    ss: &SsConfig,
    payments: &PaymentsConfig,
) -> Result<(), ConfigError> {
    if ss.env == SsEnv::Canary && !payments.payfast_sandbox() {
        return Err(ConfigError::InvalidValue(
            "SS_ENV is canary but COLONY_PAYMENTS_SANDBOX is off: the canary must never use a live \
             PayFast merchant; refusing to start"
                .to_owned(),
        ));
    }
    Ok(())
}

/// `SS_MAIL_FROM`: `Name <address>` or a bare `address`, on one line. The address needs one `@`,
/// a local part and a dotted domain with no spaces; the name may not hold `<`, `>` or quotes.
fn parse_mail_from(raw: &str) -> Result<String, ConfigError> {
    let bad = || {
        ConfigError::InvalidValue(format!(
            "SS_MAIL_FROM must look like Signal Story <no-reply@example.invalid> (one line, one \
             address), not {raw:?}"
        ))
    };
    let (name, address) = match raw.split_once('<') {
        Some((name, rest)) => {
            let address = rest.strip_suffix('>').ok_or_else(bad)?;
            (name.trim(), address.trim())
        }
        None => ("", raw.trim()),
    };
    let (local, domain) = address.split_once('@').ok_or_else(bad)?;
    let ok = !local.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !address
            .chars()
            .any(|c| c.is_whitespace() || "<>\"".contains(c))
        && !name.chars().any(|c| "<>\"@".contains(c))
        && !raw.chars().any(char::is_control);
    if ok {
        Ok(raw.trim().to_string())
    } else {
        Err(bad())
    }
}

/// `SS_PUBLIC_ORIGIN`: an https origin with no path, query or trailing slash (plain http is
/// accepted for localhost only). The sign-in link carries a secret, so it must not travel over
/// plain http to a real host.
fn parse_public_origin(raw: &str) -> Result<String, ConfigError> {
    let bad = || {
        ConfigError::InvalidValue(format!(
            "SS_PUBLIC_ORIGIN must look like https://api.example.com (scheme and host only), not {raw:?}"
        ))
    };
    let url = url::Url::parse(raw).map_err(|_| bad())?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let scheme_ok = url.scheme() == "https" || (url.scheme() == "http" && local);
    if !scheme_ok
        || url.host_str().is_none()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || raw.ends_with('/')
    {
        return Err(bad());
    }
    Ok(raw.to_string())
}

fn parse_bind_addr(raw: &str) -> Result<SocketAddr, ConfigError> {
    raw.parse::<SocketAddr>()
        .map_err(|e| ConfigError::InvalidBindAddr(e.to_string()))
}

fn normalize_operator_email(raw: &str) -> Option<String> {
    let email = raw.trim().to_lowercase();
    let (local, domain) = email.split_once('@')?;
    if email.len() > 254
        || local.is_empty()
        || domain.is_empty()
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.starts_with('-')
        || domain.ends_with('-')
        || domain.contains('@')
        || email.chars().any(char::is_whitespace)
    {
        return None;
    }
    Some(email)
}

fn normalize_operator_pubkey(raw: &str) -> Option<String> {
    let pubkey = raw.trim().to_ascii_lowercase();
    (pubkey.len() == 64
        && pubkey
            .chars()
            .all(|character| character.is_ascii_hexdigit()))
    .then_some(pubkey)
}

fn operator_email_entry_error(index: usize) -> ConfigError {
    ConfigError::InvalidValue(format!("RELAY_OPERATOR_EMAILS entry {index} is invalid"))
}

fn parse_operator_email_allowlist() -> Result<Vec<RelayOperatorEmail>, ConfigError> {
    let raw = match std::env::var("RELAY_OPERATOR_EMAILS") {
        Ok(raw) => raw,
        Err(std::env::VarError::NotPresent) => return Ok(Vec::new()),
        Err(std::env::VarError::NotUnicode(_)) => {
            return Err(ConfigError::InvalidValue(
                "RELAY_OPERATOR_EMAILS must be valid Unicode".to_owned(),
            ));
        }
    };
    let mut emails = Vec::new();
    for (offset, entry) in raw.split(',').enumerate() {
        if entry.trim().is_empty() {
            continue;
        }
        let index = offset + 1;
        let parsed = if let Some((raw_email, raw_pubkey)) = entry.split_once('=') {
            let email = normalize_operator_email(raw_email)
                .ok_or_else(|| operator_email_entry_error(index))?;
            let pubkey = normalize_operator_pubkey(raw_pubkey)
                .ok_or_else(|| operator_email_entry_error(index))?;
            RelayOperatorEmail::Alias { email, pubkey }
        } else {
            let email =
                normalize_operator_email(entry).ok_or_else(|| operator_email_entry_error(index))?;
            RelayOperatorEmail::Account(email)
        };
        if let Some(existing) = emails
            .iter()
            .find(|configured: &&RelayOperatorEmail| configured.email() == parsed.email())
        {
            if existing != &parsed {
                return Err(operator_email_entry_error(index));
            }
        } else {
            emails.push(parsed);
        }
    }
    Ok(emails)
}

fn positive_u64_from_env(name: &str, default: u64) -> Result<u64, ConfigError> {
    match std::env::var(name) {
        Ok(raw) => raw
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .ok_or_else(|| ConfigError::InvalidValue(format!("{name} must be a positive integer"))),
        Err(std::env::VarError::NotPresent) => Ok(default),
        Err(std::env::VarError::NotUnicode(_)) => Err(ConfigError::InvalidValue(format!(
            "{name} must be valid Unicode"
        ))),
    }
}

fn parse_positive_u32(name: &str, default: u32) -> Result<u32, ConfigError> {
    match std::env::var(name) {
        Ok(raw) => raw
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|value| *value > 0)
            .ok_or_else(|| ConfigError::InvalidValue(format!("{name} must be a positive integer"))),
        Err(std::env::VarError::NotPresent) => Ok(default),
        Err(std::env::VarError::NotUnicode(_)) => Err(ConfigError::InvalidValue(format!(
            "{name} must be valid Unicode"
        ))),
    }
}

fn parse_self_provision_domain(raw: &str) -> Result<Option<String>, ConfigError> {
    let domain = raw.trim().trim_end_matches('.').to_ascii_lowercase();
    if domain.is_empty() {
        return Ok(None);
    }

    // DNS limits each slug label to 63 octets, and the full host is stored in
    // communities.host VARCHAR(255). Reserve room for the dot plus the longest
    // accepted slug so every name accepted by availability can be persisted.
    let valid = domain.len() <= 191
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        });
    if valid {
        Ok(Some(domain))
    } else {
        Err(ConfigError::InvalidValue(
            "BUZZ_SELF_PROVISION_DOMAIN must be a bare domain that fits communities.host"
                .to_string(),
        ))
    }
}

fn parse_factory_pr_allowed_hosts(raw: Option<&str>) -> Result<Vec<String>, ConfigError> {
    let Some(raw) = raw else {
        return Ok(Vec::new());
    };
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }

    let mut hosts = Vec::new();
    for value in raw.split(',') {
        let host = value.trim().to_ascii_lowercase();
        let valid = !host.is_empty()
            && host.len() <= 253
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && label
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                    && !label.starts_with('-')
                    && !label.ends_with('-')
            });
        if !valid {
            return Err(ConfigError::InvalidValue(
                "BUZZ_FACTORY_PR_HOSTS must be a comma-separated list of bare DNS hostnames"
                    .to_string(),
            ));
        }
        if !hosts.contains(&host) {
            hosts.push(host);
        }
    }
    Ok(hosts)
}

fn rate_limit_config_from_env() -> Result<buzz_auth::RateLimitConfig, ConfigError> {
    let defaults = buzz_auth::RateLimitConfig::default();
    Ok(buzz_auth::RateLimitConfig {
        human_messages_per_min: positive_u64_from_env(
            "BUZZ_RATE_LIMIT_HUMAN_MESSAGES_PER_MIN",
            defaults.human_messages_per_min,
        )?,
        human_record_writes_per_min: positive_u64_from_env(
            "BUZZ_RATE_LIMIT_HUMAN_RECORD_WRITES_PER_MIN",
            defaults.human_record_writes_per_min,
        )?,
        gif_searches_per_min: positive_u64_from_env(
            "BUZZ_RATE_LIMIT_GIF_SEARCHES_PER_MIN",
            defaults.gif_searches_per_min,
        )?,
        discovery_searches_per_min: positive_u64_from_env(
            "BUZZ_RATE_LIMIT_DISCOVERY_SEARCHES_PER_MIN",
            defaults.discovery_searches_per_min,
        )?,
        human_api_calls_per_min: positive_u64_from_env(
            "BUZZ_RATE_LIMIT_HUMAN_API_CALLS_PER_MIN",
            defaults.human_api_calls_per_min,
        )?,
        human_ws_events_per_sec: positive_u64_from_env(
            "BUZZ_RATE_LIMIT_HUMAN_WS_EVENTS_PER_SEC",
            defaults.human_ws_events_per_sec,
        )?,
        agent_standard_messages_per_min: positive_u64_from_env(
            "BUZZ_RATE_LIMIT_AGENT_STANDARD_MESSAGES_PER_MIN",
            defaults.agent_standard_messages_per_min,
        )?,
        agent_standard_api_calls_per_min: positive_u64_from_env(
            "BUZZ_RATE_LIMIT_AGENT_STANDARD_API_CALLS_PER_MIN",
            defaults.agent_standard_api_calls_per_min,
        )?,
        agent_elevated_messages_per_min: positive_u64_from_env(
            "BUZZ_RATE_LIMIT_AGENT_ELEVATED_MESSAGES_PER_MIN",
            defaults.agent_elevated_messages_per_min,
        )?,
        agent_platform_messages_per_min: positive_u64_from_env(
            "BUZZ_RATE_LIMIT_AGENT_PLATFORM_MESSAGES_PER_MIN",
            defaults.agent_platform_messages_per_min,
        )?,
    })
}

fn parse_operator_api_origin(raw: &str) -> Result<String, ConfigError> {
    let raw = raw.trim();
    let url = url::Url::parse(raw).map_err(|e| {
        ConfigError::InvalidValue(format!("RELAY_OPERATOR_API_ORIGIN is not a valid URL: {e}"))
    })?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(ConfigError::InvalidValue(
            "RELAY_OPERATOR_API_ORIGIN must be an http(s) origin with no credentials, path, query, or fragment"
                .to_string(),
        ));
    }
    Ok(raw.trim_end_matches('/').to_string())
}

fn parse_push_gateway_delivery_url(raw: &str) -> Result<url::Url, ConfigError> {
    let url = url::Url::parse(raw.trim()).map_err(|e| {
        ConfigError::InvalidValue(format!(
            "BUZZ_PUSH_GATEWAY_DELIVERY_URL is not a valid URL: {e}"
        ))
    })?;
    if url.scheme() != "https"
        || url.host().is_none()
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/v1/deliveries/apns"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(ConfigError::InvalidValue(
            "BUZZ_PUSH_GATEWAY_DELIVERY_URL must be an exact HTTPS /v1/deliveries/apns URL without an explicit port, credentials, query, or fragment"
                .to_string(),
        ));
    }
    Ok(url)
}

fn parse_bool(name: &str, default: bool) -> Result<bool, ConfigError> {
    match std::env::var(name) {
        Err(std::env::VarError::NotPresent) => Ok(default),
        Err(error) => Err(ConfigError::InvalidValue(format!(
            "{name} must be valid UTF-8: {error}"
        ))),
        Ok(value) => match value.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "on" => Ok(true),
            "false" | "0" | "off" | "" => Ok(false),
            _ => Err(ConfigError::InvalidValue(format!(
                "{name} must be true or false"
            ))),
        },
    }
}

fn parse_optional_bool(name: &str) -> Result<bool, ConfigError> {
    parse_bool(name, false)
}

fn ensure_git_repo_path(
    raw: impl Into<std::path::PathBuf>,
) -> Result<std::path::PathBuf, ConfigError> {
    ensure_git_path("BUZZ_GIT_REPO_PATH", raw)
}

fn ensure_git_path(
    setting: &str,
    raw: impl Into<std::path::PathBuf>,
) -> Result<std::path::PathBuf, ConfigError> {
    let git_repo_path = raw.into();
    if let Err(e) = std::fs::create_dir_all(&git_repo_path) {
        return Err(ConfigError::InvalidValue(format!(
            "{setting}={} could not be created: {e}",
            git_repo_path.display()
        )));
    }
    Ok(git_repo_path)
}

/// Env vars that once gated authenticated media reads.
///
/// `BUZZ_REQUIRE_MEDIA_GET_AUTH` was the real flag; `BUZZ_REQUIRE_MEDIA_READ_AUTH`
/// was documented in `.env.example` as an accepted alias but was never read by
/// the relay. Media reads are now unconditionally authenticated, so both are
/// inert and an operator still setting either — especially to `false` — holds a
/// belief about their deployment that is no longer true.
const INERT_MEDIA_READ_AUTH_VARS: [&str; 2] = [
    "BUZZ_REQUIRE_MEDIA_GET_AUTH",
    "BUZZ_REQUIRE_MEDIA_READ_AUTH",
];

/// Which of `names` are present, so startup can warn that they do nothing.
///
/// `lookup` is injected rather than calling `std::env::var` directly: process
/// env is global mutable state, so a test that set real vars would race every
/// other test in the binary.
fn inert_env_vars<'a>(names: &[&'a str], lookup: impl Fn(&str) -> Option<String>) -> Vec<&'a str> {
    names
        .iter()
        .copied()
        .filter(|name| lookup(name).is_some())
        .collect()
}

impl Config {
    /// Explain whether the operator email-code flow can issue sessions.
    pub fn operator_email_login_status(&self) -> OperatorEmailLoginStatus {
        operator_email_login_status(&self.relay_operator_emails, &self.accounts)
    }

    /// Loads configuration from environment variables, falling back to development defaults.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Loads configuration, reading the Signal Story settings (`SS_*`) through `lookup`.
    ///
    /// The Signal Story settings are validated first, so a deployment that asks for something
    /// forbidden (test endpoints on canary or prod, a test clock outside dev and canary) fails
    /// before anything else is read.
    ///
    /// The inherited Colony settings still read the process environment directly; moving them
    /// behind `lookup` is a mechanical follow-up that this task does not need.
    pub fn from_lookup<F>(lookup: F) -> Result<Self, ConfigError>
    where
        F: Fn(&str) -> Option<String>,
    {
        // Refuse to start with the test clock on anywhere but dev and canary, and keep the
        // proof: it is the only way to build an offset clock. (Was the P2-T17 hook.)
        let ss_test_clock = ss_test_clock_from_lookup(&lookup)?;
        let ss = SsConfig::from_lookup(&lookup)?;
        ss.check_portal_dir()?;
        Self::from_process_env(ss, ss_test_clock)
    }

    fn from_process_env(
        ss: SsConfig,
        ss_test_clock: Option<TestClockAllowed>,
    ) -> Result<Self, ConfigError> {
        let bind_addr_raw =
            std::env::var("BUZZ_BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:3000".to_string());
        let bind_addr = parse_bind_addr(&bind_addr_raw)?;

        let database_url = std::env::var("DATABASE_URL")
            .unwrap_or_else(|_| "postgres://buzz:buzz_dev@localhost:5432/buzz".to_string()); // sadscan:disable np.postgres.1

        let read_database_url = std::env::var("READ_DATABASE_URL")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());

        // The old seconds-denominated name is a hard startup error, not an
        // alias: silently honouring it would mean 1000x the intended budget.
        if std::env::var("BUZZ_REPLICA_HEAD_MAX_AGE_SECS").is_ok() {
            return Err(ConfigError::InvalidValue(
                "BUZZ_REPLICA_HEAD_MAX_AGE_SECS was renamed to BUZZ_REPLICA_READ_MAX_AGE_MS \
                 (note: milliseconds, not seconds); refusing to start"
                    .to_string(),
            ));
        }

        // Replica read budget: 0 = off (the rollout default), so this is a
        // non-negative parse, unlike `positive_u64_from_env`.
        let replica_read_max_age_ms = match std::env::var("BUZZ_REPLICA_READ_MAX_AGE_MS") {
            Ok(raw) => raw.trim().parse::<u64>().map_err(|_| {
                ConfigError::InvalidValue(
                    "BUZZ_REPLICA_READ_MAX_AGE_MS must be a non-negative integer".to_string(),
                )
            })?,
            Err(_) => 0,
        };

        // Drain jitter: 0 = off (default). Clamp oversized values so every
        // delayed close is initiated with ten seconds left in the relay's
        // hard-drain budget. An empty/whitespace-only value is treated as unset
        // (jitter off), matching the sibling vars in this file — so setting the
        // var to "" is a valid kill switch, not a crashloop.
        let drain_jitter_ms = match std::env::var("BUZZ_DRAIN_JITTER_MS") {
            Ok(raw) if raw.trim().is_empty() => 0,
            Ok(raw) => raw
                .trim()
                .parse::<u64>()
                .map_err(|_| {
                    ConfigError::InvalidValue(
                        "BUZZ_DRAIN_JITTER_MS must be a non-negative integer".to_string(),
                    )
                })?
                .min(MAX_DRAIN_JITTER_MS),
            Err(_) => 0,
        };

        let redis_url =
            std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://localhost:6379".to_string());

        let redis_pool_size = std::env::var("BUZZ_REDIS_POOL_SIZE")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(16);

        let db_pool_size = std::env::var("BUZZ_DB_POOL_SIZE")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(50);

        let db_read_pool_size = std::env::var("BUZZ_DB_READ_POOL_SIZE")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|&v| v > 0);

        let relay_url =
            std::env::var("RELAY_URL").unwrap_or_else(|_| "ws://localhost:3000".to_string());

        let pairing_relay_url = std::env::var("BUZZ_PAIRING_RELAY_URL")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(|value| {
                let parsed = url::Url::parse(&value).map_err(|e| {
                    ConfigError::InvalidValue(format!(
                        "BUZZ_PAIRING_RELAY_URL must be a valid ws:// or wss:// URL: {e}"
                    ))
                })?;
                if !matches!(parsed.scheme(), "ws" | "wss") || parsed.host_str().is_none() {
                    return Err(ConfigError::InvalidValue(
                        "BUZZ_PAIRING_RELAY_URL must be a valid ws:// or wss:// URL".to_string(),
                    ));
                }
                Ok(value)
            })
            .transpose()?;

        let max_connections = std::env::var("BUZZ_MAX_CONNECTIONS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(10_000);

        let max_concurrent_handlers = std::env::var("BUZZ_MAX_CONCURRENT_HANDLERS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1024);

        let send_buffer_size = std::env::var("BUZZ_SEND_BUFFER")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1_000);

        let max_frame_bytes = std::env::var("BUZZ_MAX_FRAME_BYTES")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(DEFAULT_MAX_FRAME_BYTES);

        let slow_client_grace_limit = std::env::var("BUZZ_SLOW_CLIENT_GRACE_LIMIT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(15);

        let require_auth_token = std::env::var("BUZZ_REQUIRE_AUTH_TOKEN")
            .map(|v| v == "true" || v == "1")
            .unwrap_or(false);

        let pubkey_allowlist_enabled = std::env::var("BUZZ_PUBKEY_ALLOWLIST")
            .map(|v| v == "true" || v == "1")
            .unwrap_or(false);

        let require_relay_membership = std::env::var("BUZZ_REQUIRE_RELAY_MEMBERSHIP")
            .map(|v| v == "true" || v == "1")
            .unwrap_or(false);

        let allow_nip_oa_auth = std::env::var("BUZZ_ALLOW_NIP_OA_AUTH")
            .map(|v| v == "true" || v == "1")
            .unwrap_or(false);

        let self_provision_domain = match std::env::var("BUZZ_SELF_PROVISION_DOMAIN") {
            Ok(value) => parse_self_provision_domain(&value)?,
            Err(std::env::VarError::NotPresent) => None,
            Err(std::env::VarError::NotUnicode(_)) => {
                return Err(ConfigError::InvalidValue(
                    "BUZZ_SELF_PROVISION_DOMAIN must be valid Unicode".to_string(),
                ));
            }
        };

        let self_provision_public = std::env::var("BUZZ_SELF_PROVISION_PUBLIC")
            .map(|value| value == "true" || value == "1")
            .unwrap_or(false);
        if self_provision_public && self_provision_domain.is_none() {
            return Err(ConfigError::InvalidValue(
                "BUZZ_SELF_PROVISION_PUBLIC requires BUZZ_SELF_PROVISION_DOMAIN".to_string(),
            ));
        }
        let self_provision_public_ip_limit =
            parse_positive_u32("BUZZ_SELF_PROVISION_PUBLIC_IP_LIMIT", 3)?;
        let self_provision_public_global_limit =
            parse_positive_u32("BUZZ_SELF_PROVISION_PUBLIC_GLOBAL_LIMIT", 50)?;

        let klipy = std::env::var("BUZZ_KLIPY_API_KEY")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .map(|api_key| KlipyConfig { api_key });

        let discovery = discovery_config_from_lookup(|name| std::env::var(name).ok())?;

        // Note: intentionally not prefixed with BUZZ_ — this is a relay-identity
        // config that may be shared across multiple services (e.g., ACP agent).
        let relay_owner_pubkey = std::env::var("RELAY_OWNER_PUBKEY")
            .ok()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .map(|s| {
                // Must be exactly 64 lowercase hex characters (32-byte pubkey).
                // Fail closed — once RELAY_OWNER_PUBKEY can be the break-glass
                // operator root (owner-fallback B), silently discarding a malformed
                // value would be a lockout, not a graceful degradation.
                let valid = s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit());
                if valid {
                    Ok(s)
                } else {
                    Err(ConfigError::InvalidValue(format!(
                        "RELAY_OWNER_PUBKEY is not a valid 64-char hex pubkey — \
                         got: {s:?}. Fix or unset it; a malformed value is a startup error \
                         because this key can serve as the break-glass operator root when \
                         RELAY_OPERATOR_PUBKEYS is empty."
                    )))
                }
            })
            .transpose()?;

        // Note: intentionally not prefixed with BUZZ_ — same relay-identity
        // config family as RELAY_OWNER_PUBKEY. Comma-separated 64-char hex
        // pubkeys. Unlike RELAY_OWNER_PUBKEY (warn-and-ignore), an invalid
        // entry here is a hard config error: silently dropping an operator
        // pubkey would silently disable provisioning for that operator.
        let relay_operator_api_origin = std::env::var("RELAY_OPERATOR_API_ORIGIN")
            .ok()
            .filter(|raw| !raw.trim().is_empty())
            .map(|raw| parse_operator_api_origin(&raw))
            .transpose()?;

        let relay_operator_pubkeys = match std::env::var("RELAY_OPERATOR_PUBKEYS") {
            Ok(raw) => {
                let mut pubkeys = Vec::new();
                for entry in raw.split(',') {
                    let entry = entry.trim().to_ascii_lowercase();
                    if entry.is_empty() {
                        continue;
                    }
                    let Some(entry) = normalize_operator_pubkey(&entry) else {
                        return Err(ConfigError::InvalidValue(format!(
                            "RELAY_OPERATOR_PUBKEYS entry is not a valid 64-char hex pubkey: {entry:?}"
                        )));
                    };
                    if !pubkeys.contains(&entry) {
                        pubkeys.push(entry);
                    }
                }
                pubkeys
            }
            Err(_) => Vec::new(),
        };
        if !relay_operator_pubkeys.is_empty() && relay_operator_api_origin.is_none() {
            // Do NOT fail closed at boot: RELAY_OPERATOR_PUBKEYS is the shared
            // allowlist for BOTH the community-provisioning endpoints and the
            // NIP-98 admin console. Only provisioning needs the canonical
            // origin, so requiring it at boot would force admin-console
            // operators to configure a provisioning surface they never use.
            // The provisioning endpoints stay fail-closed at request time
            // (see `api::operator::authorize_operator_request`, which rejects
            // when the origin is unconfigured); this warning names that so an
            // operator who *did* want provisioning knows why it 500s.
            warn!(
                "RELAY_OPERATOR_PUBKEYS is set but RELAY_OPERATOR_API_ORIGIN is not — \
                 the community-provisioning endpoints (POST /operator/communities) will \
                 reject every request until RELAY_OPERATOR_API_ORIGIN is set. The NIP-98 \
                 admin console does not require it and is unaffected."
            );
        }

        let relay_operator_emails = parse_operator_email_allowlist()?;

        let auth = buzz_auth::AuthConfig {
            rate_limits: rate_limit_config_from_env()?,
        };
        let accounts = account_config_from_lookup(|name| std::env::var(name).ok())?;
        // Sign-in hashes emails, addresses and tokens with a key derived from the account key.
        // Without it sign-in would be silently off, so refuse to start instead.
        ss_sign_in_needs_account_key(&ss, &accounts)?;
        // The canary never touches a live PayFast merchant: refuse to start rather than rely on the
        // connection check alone.
        let payments = payments_config_for_ss(&ss, |name| std::env::var(name).ok())?;
        let cloud_agents = crate::cloud_agents::config::CloudAgentsConfig::from_env(|name| {
            std::env::var(name).ok()
        })?;

        if !require_auth_token {
            warn!(
                "BUZZ_REQUIRE_AUTH_TOKEN is false — REST API requests bypass token auth. \
                 WebSocket protocol auth is unaffected. Set to true for production."
            );
        }

        let cors_origins = std::env::var("BUZZ_CORS_ORIGINS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        let relay_private_key = std::env::var("BUZZ_RELAY_PRIVATE_KEY").ok();

        let uds_path = std::env::var("BUZZ_UDS_PATH")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let health_port = std::env::var("BUZZ_HEALTH_PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(8080);

        let metrics_port = std::env::var("BUZZ_METRICS_PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(9102);

        let s3_addressing_style = match std::env::var("BUZZ_S3_ADDRESSING_STYLE") {
            Ok(value) => value.parse().map_err(ConfigError::InvalidValue)?,
            Err(std::env::VarError::NotPresent) => buzz_media::config::S3AddressingStyle::default(),
            Err(std::env::VarError::NotUnicode(_)) => {
                return Err(ConfigError::InvalidValue(
                    "BUZZ_S3_ADDRESSING_STYLE must be valid Unicode and one of 'path' or 'virtual'"
                        .to_string(),
                ));
            }
        };
        let media = buzz_media::MediaConfig {
            s3_endpoint: std::env::var("BUZZ_S3_ENDPOINT")
                .unwrap_or_else(|_| "http://localhost:9000".to_string()),
            s3_access_key: std::env::var("BUZZ_S3_ACCESS_KEY")
                .unwrap_or_else(|_| "buzz_dev".to_string()),
            s3_secret_key: std::env::var("BUZZ_S3_SECRET_KEY")
                .unwrap_or_else(|_| "buzz_dev_secret".to_string()),
            s3_bucket: std::env::var("BUZZ_S3_BUCKET").unwrap_or_else(|_| "buzz-media".to_string()),
            s3_region: std::env::var("BUZZ_S3_REGION")
                .or_else(|_| std::env::var("AWS_REGION"))
                .unwrap_or_else(|_| "us-east-1".to_string()),
            s3_addressing_style,
            max_image_bytes: std::env::var("BUZZ_MAX_IMAGE_BYTES")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(50 * 1024 * 1024),
            max_gif_bytes: std::env::var("BUZZ_MAX_GIF_BYTES")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(10 * 1024 * 1024),
            max_video_bytes: std::env::var("BUZZ_MAX_VIDEO_BYTES")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(500 * 1024 * 1024),
            max_file_bytes: std::env::var("BUZZ_MAX_FILE_BYTES")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(100 * 1024 * 1024),
            public_base_url: std::env::var("BUZZ_MEDIA_BASE_URL")
                .unwrap_or_else(|_| "http://localhost:3000/media".to_string()),
            // Per-upload-event records (`_uploads/` moderation side channel).
            // Off by default; coherence between the three knobs is enforced in
            // MediaConfig::validate at startup.
            upload_records_enabled: std::env::var("BUZZ_MEDIA_UPLOAD_RECORDS")
                .map(|v| v == "true" || v == "1")
                .unwrap_or(false),
            upload_ip_header: std::env::var("BUZZ_MEDIA_UPLOAD_IP_HEADER")
                .ok()
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty()),
            upload_port_header: std::env::var("BUZZ_MEDIA_UPLOAD_PORT_HEADER")
                .ok()
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty()),
        };
        let media_max_concurrent_uploads: usize =
            std::env::var("BUZZ_MEDIA_MAX_CONCURRENT_UPLOADS")
                .ok()
                .and_then(|v| v.parse().ok())
                .filter(|&v| v > 0)
                .unwrap_or(8);
        let media_max_concurrent_uploads_per_pubkey: u32 =
            std::env::var("BUZZ_MEDIA_MAX_CONCURRENT_UPLOADS_PER_PUBKEY")
                .ok()
                .and_then(|v| v.parse().ok())
                .filter(|&v| v > 0)
                .unwrap_or(2)
                .min(u32::try_from(media_max_concurrent_uploads).unwrap_or(u32::MAX));
        let media_uploads_per_minute: u32 = std::env::var("BUZZ_MEDIA_UPLOADS_PER_MINUTE")
            .ok()
            .and_then(|v| v.parse().ok())
            .filter(|&v| v > 0)
            .unwrap_or(30);

        for name in inert_env_vars(&INERT_MEDIA_READ_AUTH_VARS, |n| std::env::var(n).ok()) {
            warn!(
                "{name} is set but is no longer read — GET/HEAD /media/* always require \
                 Blossom t=get auth plus relay membership. Remove it; a value of `false` \
                 does not re-open unauthenticated media reads."
            );
        }

        let ephemeral_ttl_override = std::env::var("BUZZ_EPHEMERAL_TTL_OVERRIDE")
            .ok()
            .and_then(|v| v.parse::<i32>().ok())
            .filter(|&v| v > 0);

        if let Some(ttl) = ephemeral_ttl_override {
            warn!(
                "BUZZ_EPHEMERAL_TTL_OVERRIDE={ttl}s — all ephemeral channels will use \
                 this TTL instead of the client-provided value."
            );
        }

        // Git server config
        let git_repo_path = ensure_git_repo_path(
            std::env::var("BUZZ_GIT_REPO_PATH").unwrap_or_else(|_| "./repos".to_string()),
        )?;
        let git_pack_cache_path = ensure_git_path(
            "BUZZ_GIT_PACK_CACHE_PATH",
            std::env::var("BUZZ_GIT_PACK_CACHE_PATH")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|_| git_repo_path.join(".pack-cache")),
        )?;
        let git_max_pack_bytes: u64 = std::env::var("BUZZ_GIT_MAX_PACK_BYTES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(500 * 1024 * 1024); // 500 MB
        let git_max_repo_bytes: u64 = std::env::var("BUZZ_GIT_MAX_REPO_BYTES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| git_max_pack_bytes.saturating_mul(2)); // 1 GB at defaults
        let git_pack_cache_max_bytes: u64 = std::env::var("BUZZ_GIT_PACK_CACHE_MAX_BYTES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| git_max_repo_bytes.saturating_mul(5)); // 5 GB at defaults
        let git_pack_cache_max_concurrent_populations: usize =
            std::env::var("BUZZ_GIT_PACK_CACHE_MAX_CONCURRENT_POPULATIONS")
                .ok()
                .and_then(|v| v.parse().ok())
                .filter(|value| *value > 0)
                .unwrap_or(2);
        let git_max_repos_per_pubkey: u32 = std::env::var("BUZZ_GIT_MAX_REPOS_PER_PUBKEY")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(100);
        let git_max_concurrent_ops: usize = std::env::var("BUZZ_GIT_MAX_CONCURRENT_OPS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(20);
        let git_hook_hmac_secret: String = std::env::var("BUZZ_GIT_HOOK_HMAC_SECRET")
            .unwrap_or_else(|_| {
                // Generate a random secret if not configured (dev mode).
                let secret: [u8; 32] = rand::random();
                hex::encode(secret)
            });
        let factory_pr_allowed_hosts = match std::env::var("BUZZ_FACTORY_PR_HOSTS") {
            Ok(raw) => parse_factory_pr_allowed_hosts(Some(&raw))?,
            Err(std::env::VarError::NotPresent) => Vec::new(),
            Err(error) => {
                return Err(ConfigError::InvalidValue(format!(
                    "BUZZ_FACTORY_PR_HOSTS must be valid UTF-8: {error}"
                )));
            }
        };
        let push_enabled = parse_bool("BUZZ_PUSH_ENABLED", false)?;
        let push_executor_key_id =
            std::env::var("BUZZ_PUSH_EXECUTOR_KEY_ID").unwrap_or_else(|_| "relay-v1".to_string());
        if push_executor_key_id.is_empty() || push_executor_key_id.len() > 64 {
            return Err(ConfigError::InvalidValue(
                "BUZZ_PUSH_EXECUTOR_KEY_ID must contain 1..=64 bytes".to_string(),
            ));
        }
        let push_gateway_delivery_url = match std::env::var("BUZZ_PUSH_GATEWAY_DELIVERY_URL") {
            Ok(raw) if raw.trim().is_empty() && push_enabled => {
                return Err(ConfigError::InvalidValue(
                    "BUZZ_PUSH_GATEWAY_DELIVERY_URL must not be empty when BUZZ_PUSH_ENABLED=true"
                        .to_string(),
                ));
            }
            Ok(raw) if raw.trim().is_empty() => None,
            Ok(raw) => Some(parse_push_gateway_delivery_url(&raw)?),
            Err(std::env::VarError::NotPresent) if push_enabled => {
                return Err(ConfigError::InvalidValue(
                    "BUZZ_PUSH_GATEWAY_DELIVERY_URL must be configured when BUZZ_PUSH_ENABLED=true"
                        .to_string(),
                ));
            }
            Err(std::env::VarError::NotPresent) => None,
            Err(error) => {
                return Err(ConfigError::InvalidValue(format!(
                    "BUZZ_PUSH_GATEWAY_DELIVERY_URL must be valid UTF-8: {error}"
                )));
            }
        };
        let push_gateway_timeout_millis = match std::env::var("BUZZ_PUSH_GATEWAY_TIMEOUT_MS") {
            Ok(raw) => raw
                .parse::<u64>()
                .ok()
                .filter(|millis| (100..=10_000).contains(millis))
                .ok_or_else(|| {
                    ConfigError::InvalidValue(
                        "BUZZ_PUSH_GATEWAY_TIMEOUT_MS must be an integer in 100..=10000"
                            .to_string(),
                    )
                })?,
            Err(_) => 2_000,
        };
        let push_gateway_timeout = Duration::from_millis(push_gateway_timeout_millis);

        const MAX_POLICY_MARKDOWN_BYTES: usize = 256 * 1024;
        let read_policy_markdown = |name: &str| -> Result<Option<String>, ConfigError> {
            let value = std::env::var(name)
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty());
            if value
                .as_ref()
                .is_some_and(|value| value.len() > MAX_POLICY_MARKDOWN_BYTES)
            {
                return Err(ConfigError::InvalidValue(format!(
                    "{name} must contain at most {MAX_POLICY_MARKDOWN_BYTES} bytes"
                )));
            }
            Ok(value)
        };
        let terms_markdown = read_policy_markdown("BUZZ_TERMS_OF_SERVICE_MARKDOWN")?;
        let privacy_markdown = read_policy_markdown("BUZZ_PRIVACY_POLICY_MARKDOWN")?;
        let age_attestation_required = parse_optional_bool("BUZZ_AGE_ATTESTATION_REQUIRED")?;
        let audit_enabled = parse_bool("BUZZ_AUDIT_ENABLED", true)?;
        let join_policy = if terms_markdown.is_none()
            && privacy_markdown.is_none()
            && !age_attestation_required
        {
            None
        } else {
            let mut hasher = Sha256::new();
            hasher.update(terms_markdown.as_deref().unwrap_or_default().as_bytes());
            hasher.update([0]);
            hasher.update(privacy_markdown.as_deref().unwrap_or_default().as_bytes());
            hasher.update([0, u8::from(age_attestation_required)]);
            Some(JoinPolicyConfig {
                terms_markdown,
                privacy_markdown,
                age_attestation_required,
                version: hex::encode(hasher.finalize()),
            })
        };

        // Deployment-admin surface. The route is absent when the host is unset.
        let admin = match std::env::var("BUZZ_ADMIN_HOST")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
        {
            None => {
                if std::env::var_os("BUZZ_ADMIN_TOKEN").is_some() {
                    tracing::warn!(
                        "BUZZ_ADMIN_TOKEN is set but token authentication was removed — \
                         the value is ignored; the admin API now supports only \
                         BUZZ_ADMIN_AUTH=nip98 (default) or disabled; remove \
                         BUZZ_ADMIN_TOKEN from the environment"
                    );
                }
                if std::env::var_os("BUZZ_ADMIN_AUTH").is_some() {
                    tracing::warn!(
                        "BUZZ_ADMIN_AUTH is set without BUZZ_ADMIN_HOST — \
                         the admin dashboard and API stay disabled and the value is ignored"
                    );
                }
                None
            }
            Some(host) => {
                if host.contains(['/', '\\', '@']) {
                    return Err(ConfigError::InvalidValue(
                        "BUZZ_ADMIN_HOST must be an exact authority".to_string(),
                    ));
                }

                // IPv6 authorities must be bracketed (RFC 3986). An unbracketed
                // literal such as `::1` cannot form a valid URI authority — the
                // advertised NIP-11 origin and the NIP-98 `u`-tag verifier would
                // emit `http://::1`, which no URL parser accepts, and no real
                // client sends an unbracketed IPv6 `Host` header. Reject it here
                // so every accepted host yields usable discovery and signing URLs.
                if !host.starts_with('[') && host.matches(':').count() > 1 {
                    return Err(ConfigError::InvalidValue(format!(
                        "BUZZ_ADMIN_HOST={host} looks like a bare IPv6 literal; \
                         wrap IPv6 addresses in brackets, e.g. [::1] or [::1]:3000"
                    )));
                }

                // Catch-all authority gate: every accepted host is interpolated
                // into the NIP-11 advertisement and NIP-98 `u`-tag URLs, so it
                // must be exactly an authority — a host with an optional port and
                // nothing else. Parsing `http://{host}` and requiring the sentinel
                // to carry only a host rejects any shape that smuggles a path,
                // query, fragment, or credentials into the value (the bracket guard
                // above already names the honest bare-IPv6 shape).
                // Structural check, not parse-only: `admin.example.com?x=1` parses
                // as a valid URL but lands `?x=1` in the query, which would corrupt
                // both the advertised origin and the canonical `u`-tag URL. Mirrors
                // `parse_operator_api_origin`. After passing the gate the host is
                // lowercased (hostnames are case-insensitive per RFC 4343) so a
                // mixed-case BUZZ_ADMIN_HOST round-trips correctly through desktop
                // URL parsing, which always lowercases hostnames (the `url` crate
                // normalizes an empty path to `/`, so a bare authority satisfies
                // `path == "/"`).
                let is_bare_authority =
                    url::Url::parse(&format!("http://{host}")).is_ok_and(|url| {
                        url.host().is_some()
                            && url.username().is_empty()
                            && url.password().is_none()
                            && url.path() == "/"
                            && url.query().is_none()
                            && url.fragment().is_none()
                    });
                if !is_bare_authority {
                    return Err(ConfigError::InvalidValue(format!(
                        "BUZZ_ADMIN_HOST={host} is not a valid URL authority; \
                         it must be a host with an optional port and nothing else \
                         (no path, query, fragment, or credentials), e.g. \
                         relay.example.com:8443 or [::1]:3000"
                    )));
                }
                let host = host.to_lowercase();

                // Parse BUZZ_ADMIN_AUTH. Accepted values: "nip98" (default when
                // unset or empty) and "disabled". Any other value is a startup
                // error (typo-proofing). Token authentication was removed —
                // BUZZ_ADMIN_TOKEN in the environment is ignored with a startup
                // warning so a deploy that used to honor a credential learns the
                // value is now inert without bricking the boot.
                if std::env::var_os("BUZZ_ADMIN_TOKEN").is_some() {
                    tracing::warn!(
                        "BUZZ_ADMIN_TOKEN is set but token authentication was removed — \
                         the value is ignored; the admin API now supports only \
                         BUZZ_ADMIN_AUTH=nip98 (default) or disabled; remove \
                         BUZZ_ADMIN_TOKEN from the environment"
                    );
                }

                let auth = match std::env::var("BUZZ_ADMIN_AUTH")
                    .ok()
                    .as_deref()
                    .map(str::trim)
                {
                    None | Some("") | Some("nip98") => AdminAuth::Nip98,
                    Some("disabled") => {
                        tracing::warn!(
                            "BUZZ_ADMIN_AUTH=disabled — the admin API is \
                             unauthenticated; the operator has asserted that access is \
                             controlled at the network layer (reverse proxy, VPN, firewall)"
                        );
                        AdminAuth::Disabled
                    }
                    Some(other) => {
                        return Err(ConfigError::InvalidValue(format!(
                            "BUZZ_ADMIN_AUTH must be \"nip98\" or \"disabled\"; got \"{other}\""
                        )))
                    }
                };

                let web_dir = std::env::var("BUZZ_ADMIN_WEB_DIR")
                    .ok()
                    .map(|value| std::path::PathBuf::from(value.trim()))
                    .filter(|value| !value.as_os_str().is_empty());
                if let Some(ref dir) = web_dir {
                    if !dir.join("index.html").is_file() {
                        return Err(ConfigError::InvalidValue(format!(
                            "BUZZ_ADMIN_WEB_DIR={} does not contain index.html",
                            dir.display()
                        )));
                    }
                }
                Some(AdminConfig {
                    host,
                    auth,
                    web_dir,
                })
            }
        };

        // Web UI static file serving
        let web_dir = std::env::var("BUZZ_WEB_DIR")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .map(std::path::PathBuf::from);
        let serve_git_web_gui = std::env::var("BUZZ_SERVE_GIT_WEB_GUI")
            .map(|value| value == "true" || value == "1")
            .unwrap_or(false);

        if let Some(ref dir) = web_dir {
            if !dir.join("index.html").is_file() {
                return Err(ConfigError::InvalidValue(format!(
                    "BUZZ_WEB_DIR={} does not contain index.html",
                    dir.display()
                )));
            }
            tracing::info!("BUZZ_WEB_DIR={} — serving web UI from relay", dir.display());
        }

        // Reject explicitly-configured secrets that are too short.
        // The auto-generated fallback is always 64 hex chars (32 bytes), so this
        // only fires when someone sets BUZZ_GIT_HOOK_HMAC_SECRET to a weak value.
        if std::env::var("BUZZ_GIT_HOOK_HMAC_SECRET").is_ok() && git_hook_hmac_secret.len() < 32 {
            return Err(ConfigError::InvalidValue(
                "BUZZ_GIT_HOOK_HMAC_SECRET must be at least 32 characters (16 bytes hex)"
                    .to_string(),
            ));
        }

        Ok(Self {
            bind_addr,
            database_url,
            read_database_url,
            replica_read_max_age_ms,
            drain_jitter_ms,
            redis_url,
            redis_pool_size,
            db_pool_size,
            db_read_pool_size,
            relay_url,
            pairing_relay_url,
            max_connections,
            max_concurrent_handlers,
            send_buffer_size,
            max_frame_bytes,
            slow_client_grace_limit,
            auth,
            accounts,
            payments,
            cloud_agents,
            require_auth_token,
            cors_origins,
            relay_private_key,
            uds_path,
            health_port,
            metrics_port,
            pubkey_allowlist_enabled,
            require_relay_membership,
            relay_owner_pubkey,
            relay_operator_api_origin,
            relay_operator_pubkeys,
            relay_operator_emails,
            allow_nip_oa_auth,
            self_provision_domain,
            self_provision_public,
            self_provision_public_ip_limit,
            self_provision_public_global_limit,
            klipy,
            discovery,
            media,
            media_max_concurrent_uploads,
            media_max_concurrent_uploads_per_pubkey,
            media_uploads_per_minute,
            audit_enabled,
            ephemeral_ttl_override,
            git_repo_path,
            git_pack_cache_path,
            git_max_pack_bytes,
            git_max_repo_bytes,
            git_pack_cache_max_bytes,
            git_pack_cache_max_concurrent_populations,
            git_max_repos_per_pubkey,
            git_max_concurrent_ops,
            git_hook_hmac_secret,
            factory_pr_allowed_hosts,
            push_enabled,
            push_executor_key_id,
            push_gateway_delivery_url,
            push_gateway_timeout,
            join_policy,
            admin,
            web_dir,
            serve_git_web_gui,
            ss_test_clock,
            ss,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_provision_domain_reserves_room_for_the_longest_slug() {
        let longest_domain = format!("{}.{}.{}.a", "a".repeat(63), "b".repeat(63), "c".repeat(61));
        assert_eq!(longest_domain.len(), 191);
        assert_eq!(
            parse_self_provision_domain(&longest_domain).expect("valid maximum domain"),
            Some(longest_domain.clone())
        );
        assert_eq!(format!("{}.{}", "s".repeat(63), longest_domain).len(), 255);

        let too_long = format!(
            "{}.{}.{}.ab",
            "a".repeat(63),
            "b".repeat(63),
            "c".repeat(61)
        );
        assert_eq!(too_long.len(), 192);
        assert!(parse_self_provision_domain(&too_long).is_err());
    }

    #[test]
    fn self_provision_domain_normalizes_and_rejects_non_domain_values() {
        assert_eq!(
            parse_self_provision_domain(" Colony.Example. ").expect("domain"),
            Some("colony.example".to_string())
        );
        assert_eq!(
            parse_self_provision_domain("  ").expect("empty domain"),
            None
        );
        assert!(parse_self_provision_domain("https://colony.example").is_err());
        assert!(parse_self_provision_domain("-invalid.example").is_err());
    }

    #[test]
    fn factory_pr_hosts_are_exact_normalized_and_disabled_by_default() {
        assert_eq!(
            parse_factory_pr_allowed_hosts(None).expect("default"),
            Vec::<String>::new()
        );
        assert_eq!(
            parse_factory_pr_allowed_hosts(Some(
                " Code.Example.Test,code.example.test, git.example "
            ))
            .expect("valid provider hosts"),
            vec!["code.example.test", "git.example"]
        );
        assert!(parse_factory_pr_allowed_hosts(Some("https://code.example.test")).is_err());
        assert!(parse_factory_pr_allowed_hosts(Some("*.example.test")).is_err());
        assert!(parse_factory_pr_allowed_hosts(Some("code.example.test.. ")).is_err());
        assert!(parse_factory_pr_allowed_hosts(Some("code.example.test,")).is_err());
    }

    #[test]
    fn klipy_config_debug_redacts_the_api_key() {
        let config = KlipyConfig {
            api_key: "private-klipy-key".to_string(),
        };

        let debug = format!("{config:?}");
        assert!(debug.contains("[REDACTED]"));
        assert!(!debug.contains("private-klipy-key"));
    }

    #[test]
    fn discovery_config_debug_redacts_the_api_key() {
        let config = DiscoveryConfig::new(
            "private-outscraper-key".to_string(),
            DEFAULT_OUTSCRAPER_API_BASE.to_string(),
            DEFAULT_OUTSCRAPER_POLL_BASE.to_string(),
        );

        let debug = format!("{config:?}");
        assert!(debug.contains("[REDACTED]"));
        assert!(!debug.contains("private-outscraper-key"));
    }

    #[test]
    fn discovery_config_needs_a_key_and_defaults_to_the_provider_hosts() {
        assert!(discovery_config_from_lookup(env_of(&[]))
            .expect("unset")
            .is_none());
        assert!(
            discovery_config_from_lookup(env_of(&[("OUTSCRAPER_API_KEY", "   ")]))
                .expect("blank")
                .is_none()
        );

        let config = discovery_config_from_lookup(env_of(&[("OUTSCRAPER_API_KEY", " key ")]))
            .expect("configured")
            .expect("key present");
        assert_eq!(config.api_key(), "key");
        assert_eq!(config.api_base(), DEFAULT_OUTSCRAPER_API_BASE);
        assert_eq!(config.poll_base(), DEFAULT_OUTSCRAPER_POLL_BASE);
    }

    #[test]
    fn discovery_config_accepts_http_overrides_and_rejects_other_urls() {
        let config = discovery_config_from_lookup(env_of(&[
            ("OUTSCRAPER_API_KEY", "key"),
            ("OUTSCRAPER_API_BASE", "http://127.0.0.1:9000"),
            ("OUTSCRAPER_POLL_BASE", "http://127.0.0.1:9001/"),
        ]))
        .expect("overrides")
        .expect("key present");
        assert_eq!(config.api_base(), "http://127.0.0.1:9000");
        assert_eq!(config.poll_base(), "http://127.0.0.1:9001/");

        for invalid in [
            "not a url",
            "ftp://example.test",
            "https://example.test/?a=b",
        ] {
            assert!(
                discovery_config_from_lookup(env_of(&[
                    ("OUTSCRAPER_API_KEY", "key"),
                    ("OUTSCRAPER_API_BASE", invalid),
                ]))
                .is_err(),
                "{invalid} must be rejected"
            );
        }
    }

    #[test]
    fn discovery_config_company_monthly_cap_defaults_and_validates() {
        let default = discovery_config_from_lookup(env_of(&[("OUTSCRAPER_API_KEY", "key")]))
            .expect("configured")
            .expect("key present");
        assert_eq!(default.company_monthly_results(), 2000);

        let custom = discovery_config_from_lookup(env_of(&[
            ("OUTSCRAPER_API_KEY", "key"),
            ("BUZZ_DISCOVERY_COMPANY_MONTHLY_RESULTS", " 150 "),
        ]))
        .expect("configured")
        .expect("key present");
        assert_eq!(custom.company_monthly_results(), 150);

        for invalid in ["0", "-5", "many", "1.5", "3000000000"] {
            assert!(
                discovery_config_from_lookup(env_of(&[
                    ("OUTSCRAPER_API_KEY", "key"),
                    ("BUZZ_DISCOVERY_COMPANY_MONTHLY_RESULTS", invalid),
                ]))
                .is_err(),
                "{invalid} must be rejected"
            );
        }
    }

    #[test]
    fn credit_policy_urls_are_configurable_and_must_be_public_https_links() {
        let defaults = payments_config_from_lookup(env_of(&[])).expect("defaults");
        assert_eq!(
            defaults.credit_terms_url(),
            "https://colony.global/terms.html"
        );
        let configured = PaymentsConfig::stripe_test_config();
        assert_eq!(
            configured.credit_terms_url(),
            "https://policies.example/custom-terms"
        );
        assert_eq!(
            configured.credit_acceptable_use_url(),
            "https://policies.example/custom-use"
        );
        for name in [
            "COLONY_CREDITS_TERMS_URL",
            "COLONY_CREDITS_ACCEPTABLE_USE_URL",
        ] {
            for invalid in [
                "",
                "http://policies.example/terms",
                "https://user@policies.example/terms",
                "https://policies.example/terms?other=1",
                "https://policies.example/terms#section",
                "https://policies.example/te\nrms",
            ] {
                assert!(
                    payments_config_from_lookup(env_of(&[(name, invalid)])).is_err(),
                    "accepted {name}: {invalid}"
                );
            }
        }
    }

    #[test]
    fn stripe_configuration_requires_both_secrets_and_never_formats_them() {
        for values in [
            vec![("STRIPE_SECRET_KEY", "fake-api")],
            vec![("STRIPE_WEBHOOK_SECRET", "fake-webhook")],
        ] {
            assert!(payments_config_from_lookup(env_of(&values)).is_err());
        }
        let config = payments_config_from_lookup(env_of(&[
            ("STRIPE_SECRET_KEY", "fake-api"),
            ("STRIPE_WEBHOOK_SECRET", "fake-webhook"),
        ]))
        .expect("stripe config");
        assert!(config.stripe_enabled());
        assert!(!config.enabled()); // PayFast remains independently configured.
        let debug = format!("{config:?}");
        assert!(!debug.contains("fake-api"));
        assert!(!debug.contains("fake-webhook"));
    }

    #[test]
    fn payments_config_defaults_to_disabled_sandbox_and_redacts_credentials() {
        let config = payments_config_from_lookup(env_of(&[])).expect("defaults");
        assert!(!config.enabled());
        assert!(config.sandbox());
        assert_eq!(config.hosting_monthly_zar_cents(), None);

        let config = payments_config_from_lookup(env_of(&[
            ("COLONY_PAYMENTS_ENABLED", "true"),
            ("COLONY_PAYMENTS_SANDBOX", "true"),
            ("PAYFAST_MERCHANT_ID", "12345678"),
            ("PAYFAST_MERCHANT_KEY", "private-test-key"),
            ("PAYFAST_PASSPHRASE", "private-test-passphrase"),
            (
                "COLONY_PAYMENTS_NOTIFY_URL",
                "https://relay.example/api/payments/webhook/payfast",
            ),
        ]))
        .expect("complete sandbox settings");
        assert!(config.enabled());
        let debug = format!("{config:?}");
        assert!(debug.contains("[REDACTED]"));
        assert!(!debug.contains("private-test-key"));
        assert!(!debug.contains("private-test-passphrase"));
    }

    #[test]
    fn payments_config_fails_closed_on_missing_credentials_or_insecure_live_callback() {
        assert!(
            payments_config_from_lookup(env_of(&[("COLONY_PAYMENTS_ENABLED", "true")])).is_err()
        );
        assert!(payments_config_from_lookup(env_of(&[
            ("COLONY_PAYMENTS_ENABLED", "true"),
            ("COLONY_PAYMENTS_SANDBOX", "false"),
            ("PAYFAST_MERCHANT_ID", "12345678"),
            ("PAYFAST_MERCHANT_KEY", "private-test-key"),
            ("PAYFAST_PASSPHRASE", "private-test-passphrase"),
            (
                "COLONY_PAYMENTS_NOTIFY_URL",
                "http://relay.example/api/payments/webhook/payfast"
            ),
        ]))
        .is_err());
        assert!(
            payments_config_from_lookup(env_of(&[("COLONY_PAYMENTS_SANDBOX", "maybe")])).is_err()
        );
    }

    #[test]
    fn account_config_parses_key_mail_sink_and_google_audiences() {
        let encoded_key = BASE64.encode([0x5a; 32]);
        let config = account_config_from_lookup(env_of(&[
            ("COLONY_ACCOUNT_KEK", &encoded_key),
            ("COLONY_MAIL_SINK", "log"),
            (
                "COLONY_GOOGLE_CLIENT_IDS",
                "desktop-test-client, mobile-test-client",
            ),
        ]))
        .expect("valid test account configuration");

        assert_eq!(config.account_kek(), Some(&[0x5a; 32]));
        assert_eq!(config.mail_mode(), Some(AccountMailMode::Log));
        assert_eq!(
            config.google_client_ids(),
            &["desktop-test-client", "mobile-test-client"]
        );
        let debug = format!("{config:?}");
        assert!(debug.contains("[REDACTED]"));
        assert!(!debug.contains(&encoded_key));
    }

    #[test]
    fn operator_email_login_startup_status_names_the_disabled_condition() {
        let email = RelayOperatorEmail::Account("operator@example.test".to_owned());
        assert_eq!(
            operator_email_login_status(
                &[],
                &AccountConfig::test_config(
                    Some([0x11; 32]),
                    Some(AccountMailMode::Resend),
                    vec![],
                    None
                ),
            ),
            OperatorEmailLoginStatus::NoEmailsConfigured
        );
        assert_eq!(
            operator_email_login_status(
                std::slice::from_ref(&email),
                &AccountConfig::test_config(
                    Some([0x11; 32]),
                    Some(AccountMailMode::Log),
                    vec![],
                    None
                ),
            ),
            OperatorEmailLoginStatus::MailModeNotResend
        );
        assert_eq!(
            operator_email_login_status(
                std::slice::from_ref(&email),
                &AccountConfig::test_config(None, Some(AccountMailMode::Resend), vec![], None),
            ),
            OperatorEmailLoginStatus::NoKek
        );
        assert_eq!(
            operator_email_login_status(
                std::slice::from_ref(&email),
                &AccountConfig::test_config(
                    Some([0x11; 32]),
                    Some(AccountMailMode::Resend),
                    vec![],
                    None
                ),
            ),
            OperatorEmailLoginStatus::Enabled
        );
    }

    #[test]
    fn account_config_rejects_missing_key_bad_mail_and_log_sink_with_resend() {
        assert!(account_config_from_lookup(env_of(&[(
            "COLONY_GOOGLE_CLIENT_IDS",
            "desktop-test-client",
        )]))
        .is_err());

        let encoded_key = BASE64.encode([0x5a; 32]);
        assert!(account_config_from_lookup(env_of(&[
            ("COLONY_ACCOUNT_KEK", &encoded_key),
            ("RESEND_API_KEY", "test-resend-token"),
        ]))
        .is_err());
        assert!(account_config_from_lookup(env_of(&[
            ("COLONY_ACCOUNT_KEK", &encoded_key),
            ("RESEND_API_KEY", "test-resend-token"),
            ("COLONY_MAIL_FROM", "accounts@example.test"),
            ("COLONY_MAIL_SINK", "log"),
        ]))
        .is_err());

        assert!(account_config_from_lookup(env_of(&[(
            "COLONY_ACCOUNT_KEK",
            "not-base64-or-32-bytes",
        )]))
        .is_err());
    }

    #[test]
    fn account_config_google_jwks_override_requires_log_sink_and_http_url() {
        let encoded_key = BASE64.encode([0x5a; 32]);
        let local_jwks = "http://127.0.0.1:48123/jwks";
        assert!(account_config_from_lookup(env_of(&[
            ("COLONY_ACCOUNT_KEK", &encoded_key),
            ("COLONY_MAIL_SINK", "log"),
            ("COLONY_GOOGLE_JWKS_URL", local_jwks),
        ]))
        .is_ok());

        assert!(account_config_from_lookup(env_of(&[
            ("COLONY_ACCOUNT_KEK", &encoded_key),
            ("COLONY_GOOGLE_JWKS_URL", local_jwks),
        ]))
        .is_err());

        assert!(account_config_from_lookup(env_of(&[
            ("COLONY_ACCOUNT_KEK", &encoded_key),
            ("COLONY_MAIL_SINK", "log"),
            ("COLONY_GOOGLE_JWKS_URL", "file:///etc/passwd"),
        ]))
        .is_err());
    }

    // Mutex to serialize tests that mutate environment variables.
    // Parallel env-var mutation causes `defaults_are_valid` to see the invalid
    // value set by `invalid_bind_addr_returns_error`, causing a flaky failure.
    static ENV_MUTEX: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Look up against a fixed set, standing in for process env.
    fn env_of<'a>(set: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + use<'a> {
        move |name| {
            set.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        }
    }

    #[test]
    fn clock_guard() {
        // Every spelling of "on" is refused outside dev and canary, so a consumer
        // that parses the flag more loosely can never turn the clock on in prod.
        for flag in ["1", "true", "TRUE", "on", "yes", "01"] {
            for env in [
                Some("prod"),
                Some("production"),
                Some("staging"),
                Some(""),
                None,
            ] {
                let mut set = vec![("SS_TEST_CLOCK", flag)];
                if let Some(env) = env {
                    set.push(("SS_ENV", env));
                }
                let err = ss_test_clock_from_lookup(env_of(&set)).unwrap_err();
                assert!(
                    err.to_string().contains("SS_TEST_CLOCK is not allowed"),
                    "{flag} {env:?}: {err}"
                );
            }
        }
        for env in ["dev", "canary"] {
            let set = [("SS_ENV", env), ("SS_TEST_CLOCK", "1")];
            assert!(ss_test_clock_from_lookup(env_of(&set)).unwrap().is_some());
        }
        // Off (unset, 0, false, empty) is fine everywhere, including prod.
        for flag in [None, Some("0"), Some("false"), Some("")] {
            let mut set = vec![("SS_ENV", "prod")];
            if let Some(f) = flag {
                set.push(("SS_TEST_CLOCK", f));
            }
            assert!(ss_test_clock_from_lookup(env_of(&set)).unwrap().is_none());
        }
    }

    /// Run `Config::from_env` with the Signal Story clock variables set, then restore.
    fn config_with_ss_clock_env(
        ss_env: Option<&str>,
        flag: Option<&str>,
    ) -> Result<Config, ConfigError> {
        const KEYS: [&str; 2] = ["SS_ENV", "SS_TEST_CLOCK"];
        let previous: Vec<_> = KEYS
            .iter()
            .map(|key| (*key, std::env::var_os(key)))
            .collect();
        for (key, value) in KEYS.iter().zip([ss_env, flag]) {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        let config = Config::from_env();
        for (key, value) in previous {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        config
    }

    /// Run `Config::from_env` with `SS_ENV` and `COLONY_PAYMENTS_SANDBOX` set (`None` removes), then restore.
    fn config_with_payments_env(
        ss_env: Option<&str>,
        sandbox: Option<&str>,
    ) -> Result<Config, ConfigError> {
        const KEYS: [&str; 2] = ["SS_ENV", "COLONY_PAYMENTS_SANDBOX"];
        let previous: Vec<_> = KEYS
            .iter()
            .map(|key| (*key, std::env::var_os(key)))
            .collect();
        for (key, value) in KEYS.iter().zip([ss_env, sandbox]) {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        let config = Config::from_env();
        for (key, value) in previous {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        config
    }

    /// The startup entry point: `Config::from_env` itself refuses to start on the canary with a live
    /// PayFast merchant, and only there. Reverting the call in `from_process_env` (to the plain
    /// `payments_config_from_lookup`, or to nothing) fails this test, which the helper-level test
    /// `canary_refuses_a_live_merchant_and_only_canary` would not.
    #[test]
    fn from_env_refuses_a_live_merchant_on_canary_only() {
        let _guard = ENV_MUTEX.lock().unwrap();
        for live in ["false", "0"] {
            let err = config_with_payments_env(Some("canary"), Some(live))
                .unwrap_err()
                .to_string();
            assert!(
                err.contains("canary") && err.contains("COLONY_PAYMENTS_SANDBOX"),
                "{live}: {err}"
            );
            for other in ["dev", "prod"] {
                config_with_payments_env(Some(other), Some(live))
                    .unwrap_or_else(|e| panic!("{other} {live}: {e}"));
            }
        }
        for sandbox in [Some("true"), None] {
            config_with_payments_env(Some("canary"), sandbox)
                .unwrap_or_else(|e| panic!("canary {sandbox:?}: {e}"));
        }
    }

    /// The production seam: `Config::from_env` itself refuses to start. Removing the
    /// guard call from `from_env` fails this test.
    #[test]
    fn from_env_refuses_the_test_clock_on_prod() {
        let _guard = ENV_MUTEX.lock().unwrap();
        for flag in ["1", "true", "on"] {
            let err = config_with_ss_clock_env(Some("prod"), Some(flag)).unwrap_err();
            assert!(
                err.to_string().contains("SS_TEST_CLOCK is not allowed"),
                "{flag}: {err}"
            );
        }
        // Fail closed with no SS_ENV at all.
        assert!(config_with_ss_clock_env(None, Some("1")).is_err());
    }

    #[test]
    fn from_env_keeps_the_proof_on_dev_and_canary_only() {
        let _guard = ENV_MUTEX.lock().unwrap();
        for env in ["dev", "canary"] {
            let config = config_with_ss_clock_env(Some(env), Some("1")).expect("allowed");
            assert!(config.ss_test_clock.is_some(), "{env}");
        }
        let config = config_with_ss_clock_env(Some("prod"), None).expect("off is fine");
        assert!(config.ss_test_clock.is_none());
    }

    /// The name the Signal Story tests use for [`env_of`].
    fn lookup<'a>(set: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + use<'a> {
        env_of(set)
    }

    /// The portal host needs a preview host and a folder, the three hosts must differ, and bad
    /// host names are refused.
    #[test]
    fn portal_host_settings_are_validated() {
        let ok = [
            ("SS_PORTAL_HOST", "My.Canary.Example.test"),
            ("SS_PREVIEW_HOST", "preview.canary.example.test"),
            ("SS_PORTAL_DIR", "/srv/portal"),
        ];
        let c = SsConfig::from_lookup(lookup(&ok)).unwrap();
        assert_eq!(c.portal_host.as_deref(), Some("my.canary.example.test"));
        assert_eq!(
            c.preview_host.as_deref(),
            Some("preview.canary.example.test")
        );
        assert_eq!(c.portal_dir, Some(std::path::PathBuf::from("/srv/portal")));

        // A default port, a trailing dot and capitals are dropped from a configured host, the
        // same way the portal host match reads the `Host` header; another port stays.
        for (spelled, kept) in [
            ("my.example.test:443", "my.example.test"),
            ("My.Example.Test:80", "my.example.test"),
            ("my.example.test.", "my.example.test"),
            ("MY.example.test.:443", "my.example.test"),
            ("my.example.test:8443", "my.example.test:8443"),
        ] {
            let c = SsConfig::from_lookup(lookup(&[
                ("SS_PORTAL_HOST", spelled),
                ("SS_PREVIEW_HOST", "preview.example.test"),
                ("SS_PORTAL_DIR", "/srv/portal"),
            ]))
            .unwrap();
            assert_eq!(c.portal_host.as_deref(), Some(kept), "{spelled}");
        }

        // Off by default; a preview host alone is allowed.
        let off = SsConfig::from_lookup(lookup(&[])).unwrap();
        assert!(off.portal_host.is_none() && off.preview_host.is_none());
        assert!(SsConfig::from_lookup(lookup(&[("SS_PREVIEW_HOST", "p.example.test")])).is_ok());

        let refuses = |set: &[(&str, &str)], needle: &str| {
            let err = SsConfig::from_lookup(lookup(set)).unwrap_err();
            assert!(err.to_string().contains(needle), "{set:?}: {err}");
        };
        refuses(
            &[
                ("SS_PORTAL_HOST", "my.example.test"),
                ("SS_PORTAL_DIR", "/x"),
            ],
            "SS_PREVIEW_HOST",
        );
        refuses(
            &[
                ("SS_PORTAL_HOST", "my.example.test"),
                ("SS_PREVIEW_HOST", "p.example.test"),
            ],
            "SS_PORTAL_DIR",
        );
        refuses(
            &[
                ("SS_PORTAL_HOST", "same.example.test"),
                ("SS_PREVIEW_HOST", "SAME.example.test"),
                ("SS_PORTAL_DIR", "/x"),
            ],
            "must be different hosts",
        );
        refuses(
            &[
                ("SS_PORTAL_HOST", "api.example.test"),
                ("SS_PREVIEW_HOST", "p.example.test"),
                ("SS_PORTAL_DIR", "/x"),
                ("SS_PUBLIC_ORIGIN", "https://api.example.test"),
                ("SS_MAIL_FROM", "no-reply@example.invalid"),
            ],
            "SS_PORTAL_HOST must not be the same host as SS_PUBLIC_ORIGIN",
        );
        // The previews (AI-built code) never share a host with the admin API either, in any case
        // and whether or not the origin spells a port.
        refuses(
            &[
                ("SS_PREVIEW_HOST", "API.example.test"),
                ("SS_PUBLIC_ORIGIN", "https://api.example.test"),
                ("SS_MAIL_FROM", "no-reply@example.invalid"),
            ],
            "SS_PREVIEW_HOST must not be the same host as SS_PUBLIC_ORIGIN",
        );
        refuses(
            &[
                ("SS_PORTAL_HOST", "my.example.test"),
                ("SS_PREVIEW_HOST", "api.example.test:8443"),
                ("SS_PORTAL_DIR", "/x"),
                ("SS_PUBLIC_ORIGIN", "https://api.example.test:8443"),
                ("SS_MAIL_FROM", "no-reply@example.invalid"),
            ],
            "SS_PREVIEW_HOST must not be the same host as SS_PUBLIC_ORIGIN",
        );
        // A default port and a trailing dot are the same host: they are dropped before the
        // comparison, so they cannot be used to look different.
        refuses(
            &[
                ("SS_PREVIEW_HOST", "api.example.test:443"),
                ("SS_PUBLIC_ORIGIN", "https://api.example.test"),
                ("SS_MAIL_FROM", "no-reply@example.invalid"),
            ],
            "SS_PREVIEW_HOST must not be the same host as SS_PUBLIC_ORIGIN",
        );
        refuses(
            &[
                ("SS_PORTAL_HOST", "API.example.test.:443"),
                ("SS_PREVIEW_HOST", "p.example.test"),
                ("SS_PORTAL_DIR", "/x"),
                ("SS_PUBLIC_ORIGIN", "https://api.example.test"),
                ("SS_MAIL_FROM", "no-reply@example.invalid"),
            ],
            "SS_PORTAL_HOST must not be the same host as SS_PUBLIC_ORIGIN",
        );
        refuses(
            &[
                ("SS_PORTAL_HOST", "same.example.test:80"),
                ("SS_PREVIEW_HOST", "same.example.test."),
                ("SS_PORTAL_DIR", "/x"),
            ],
            "must be different hosts",
        );
        // Three different hosts are fine, and so is a preview host on another port.
        assert!(SsConfig::from_lookup(lookup(&[
            ("SS_PORTAL_HOST", "my.example.test"),
            ("SS_PREVIEW_HOST", "p.example.test"),
            ("SS_PORTAL_DIR", "/x"),
            ("SS_PUBLIC_ORIGIN", "https://api.example.test"),
            ("SS_MAIL_FROM", "no-reply@example.invalid"),
        ]))
        .is_ok());
        for bad in [
            "https://my.example.test",
            "my.example.test/path",
            "my example.test",
            "-my.example.test",
            "my..example.test",
            ".my.example.test",
            "my.example.test:",
            "my.example.test:80x",
            "*.example.test",
            "my_host.example.test",
        ] {
            refuses(
                &[("SS_PORTAL_HOST", bad)],
                "SS_PORTAL_HOST must be a host name",
            );
        }
    }

    /// With the portal host on, the folder must hold the built app.
    #[test]
    fn portal_dir_must_hold_index_html() {
        let dir = tempfile::tempdir().unwrap();
        let dir_text = dir.path().display().to_string();
        let set = [
            ("SS_PORTAL_HOST", "my.example.test"),
            ("SS_PREVIEW_HOST", "p.example.test"),
            ("SS_PORTAL_DIR", dir_text.as_str()),
        ];
        let c = SsConfig::from_lookup(lookup(&set)).unwrap();
        let err = c.check_portal_dir().unwrap_err();
        assert!(
            err.to_string().contains("does not contain index.html"),
            "{err}"
        );
        std::fs::write(dir.path().join("index.html"), "x").unwrap();
        c.check_portal_dir().unwrap();
        // Off means nothing to check.
        SsConfig::from_lookup(lookup(&[("SS_PORTAL_DIR", "/nowhere")]))
            .unwrap()
            .check_portal_dir()
            .unwrap();
    }

    #[test]
    fn test_endpoints_refused_on_canary_and_prod() {
        for env in ["canary", "prod"] {
            let err = Config::from_lookup(lookup(&[("SS_ENV", env), ("SS_TEST_ENDPOINTS", "1")]))
                .unwrap_err();
            assert!(
                err.to_string().contains("SS_TEST_ENDPOINTS is not allowed"),
                "{env}: {err}"
            );
        }
    }

    /// Fail closed: unset, empty and every near miss of "dev" refuse test endpoints. Matching is
    /// exact and case sensitive (`Dev` is refused), so a typo never unlocks anything.
    #[test]
    fn test_endpoints_need_ss_env_to_be_exactly_dev() {
        // Unset and empty parse, but test endpoints are refused with the plain message.
        for set in [
            &[("SS_TEST_ENDPOINTS", "1")][..],
            &[("SS_ENV", ""), ("SS_TEST_ENDPOINTS", "1")][..],
        ] {
            let err = SsConfig::from_lookup(lookup(set)).unwrap_err();
            assert!(
                err.to_string().contains("SS_TEST_ENDPOINTS is not allowed"),
                "{set:?}: {err}"
            );
        }
        // Wrong spellings are a startup error, with or without the flag.
        for bad in [
            "production",
            "staging",
            "Dev",
            "DEV",
            "Canary",
            " dev",
            "dev ",
            "development",
        ] {
            for flag in ["1", "0"] {
                let err =
                    SsConfig::from_lookup(lookup(&[("SS_ENV", bad), ("SS_TEST_ENDPOINTS", flag)]))
                        .unwrap_err();
                assert!(
                    err.to_string().contains("SS_ENV must be exactly"),
                    "{bad:?}/{flag}: {err}"
                );
            }
            assert!(
                Config::from_lookup(lookup(&[("SS_ENV", bad), ("SS_TEST_ENDPOINTS", "1")]))
                    .is_err()
            );
        }
        // Only an exact `dev` allows them.
        let c = SsConfig::from_lookup(lookup(&[("SS_ENV", "dev"), ("SS_TEST_ENDPOINTS", "1")]))
            .unwrap();
        assert!(c.test_endpoints);
        assert_eq!(c.env, SsEnv::Dev);
    }

    #[test]
    fn ss_public_origin_is_a_bare_https_origin() {
        const FROM: (&str, &str) = ("SS_MAIL_FROM", "Signal Story <no-reply@example.invalid>");
        let ok = SsConfig::from_lookup(lookup(&[
            ("SS_PUBLIC_ORIGIN", "https://api.canary.signalstory.co.za"),
            FROM,
        ]))
        .unwrap();
        assert_eq!(
            ok.public_origin.as_deref(),
            Some("https://api.canary.signalstory.co.za")
        );
        let local = SsConfig::from_lookup(lookup(&[
            ("SS_PUBLIC_ORIGIN", "http://localhost:3000"),
            FROM,
        ]))
        .unwrap();
        assert_eq!(
            local.public_origin.as_deref(),
            Some("http://localhost:3000")
        );
        for bad in [
            "http://api.signalstory.co.za",
            "https://api.signalstory.co.za/",
            "https://api.signalstory.co.za/path",
            "https://api.signalstory.co.za?x=1",
            "https://user:pw@api.signalstory.co.za",
            "api.signalstory.co.za",
        ] {
            assert!(
                SsConfig::from_lookup(lookup(&[("SS_PUBLIC_ORIGIN", bad), FROM])).is_err(),
                "{bad}"
            );
        }
        let unset = SsConfig::from_lookup(lookup(&[])).unwrap();
        assert!(unset.public_origin.is_none());
        assert!(unset.mail_from.is_none());
    }

    #[test]
    fn ss_secrets_kek_is_32_bytes_of_base64_or_unset_and_is_never_shown() {
        let good = BASE64.encode([0x42_u8; 32]);
        let c = SsConfig::from_lookup(lookup(&[("SS_SECRETS_KEK", &good)])).unwrap();
        assert_eq!(c.secrets_kek.as_deref().map(|k| **k), Some([0x42_u8; 32]));
        let shown = format!("{c:?}");
        assert!(!shown.contains(&good) && shown.contains("kek"));
        // Surrounding whitespace (a pasted newline) is trimmed.
        let padded = format!("  {good}\n");
        assert!(
            SsConfig::from_lookup(lookup(&[("SS_SECRETS_KEK", &padded)]))
                .unwrap()
                .secrets_kek
                .is_some()
        );
        for unset in ["", "   "] {
            assert!(SsConfig::from_lookup(lookup(&[("SS_SECRETS_KEK", unset)]))
                .unwrap()
                .secrets_kek
                .is_none());
        }
        assert!(SsConfig::from_lookup(lookup(&[]))
            .unwrap()
            .secrets_kek
            .is_none());
        for bad in [
            BASE64.encode([1_u8; 31]),
            BASE64.encode([1_u8; 33]),
            "not base64!".to_owned(),
        ] {
            let err = SsConfig::from_lookup(lookup(&[("SS_SECRETS_KEK", &bad)])).unwrap_err();
            assert!(err.to_string().contains("SS_SECRETS_KEK"), "{err}");
            assert!(!err.to_string().contains(&bad));
        }
    }

    #[test]
    fn ss_mail_sender_comes_only_from_config_and_fails_closed() {
        let sender = "Signal Story <no-reply@example.invalid>";
        // Mail on, sender missing: startup fails and the error names the variable.
        for on in [
            ("SS_PUBLIC_ORIGIN", "https://api.example.invalid"),
            ("SS_BOOTSTRAP_RESEND_KEY", "re_secret_value"),
        ] {
            let err = SsConfig::from_lookup(lookup(&[on]))
                .unwrap_err()
                .to_string();
            assert!(err.contains("SS_MAIL_FROM"), "{err}");
            assert!(!err.contains("re_secret_value"), "{err}");
        }
        // Mail on, sender given: kept exactly.
        let c = SsConfig::from_lookup(lookup(&[
            ("SS_PUBLIC_ORIGIN", "https://api.example.invalid"),
            ("SS_MAIL_FROM", sender),
        ]))
        .unwrap();
        assert_eq!(c.mail_from.as_deref(), Some(sender));
        let bare =
            SsConfig::from_lookup(lookup(&[("SS_MAIL_FROM", "no-reply@example.invalid")])).unwrap();
        assert_eq!(bare.mail_from.as_deref(), Some("no-reply@example.invalid"));
        // Malformed is refused, even with mail off.
        for bad in [
            "Signal Story",
            "Signal Story <no-reply>",
            "Signal Story <no-reply@example.invalid",
            "Signal Story <a@b.invalid>>",
            "<@example.invalid>",
            "a@@example.invalid",
            "a b@example.invalid",
            "Sig\"nal <a@example.invalid>",
            "Signal\nStory <a@example.invalid>",
        ] {
            assert!(
                SsConfig::from_lookup(lookup(&[("SS_MAIL_FROM", bad)])).is_err(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn ss_sign_in_without_the_account_key_refuses_to_start() {
        let sender = ("SS_MAIL_FROM", "Signal Story <no-reply@example.invalid>");
        let on = SsConfig::from_lookup(lookup(&[
            ("SS_PUBLIC_ORIGIN", "https://api.example.invalid"),
            sender,
        ]))
        .unwrap();
        let off = SsConfig::from_lookup(lookup(&[])).unwrap();
        let without_key = AccountConfig::test_config(None, None, vec![], None);
        let with_key = AccountConfig::test_config(Some([7; 32]), None, vec![], None);

        let err = ss_sign_in_needs_account_key(&on, &without_key)
            .unwrap_err()
            .to_string();
        assert!(err.contains("COLONY_ACCOUNT_KEK") && err.contains("SS_PUBLIC_ORIGIN"));
        assert!(ss_sign_in_needs_account_key(&on, &with_key).is_ok());
        assert!(ss_sign_in_needs_account_key(&off, &without_key).is_ok());
    }

    /// Guard: the canary refuses to start with a live PayFast merchant. Goes through the function
    /// startup reads its payment settings with (`payments_config_for_ss`) and the shipped parsers
    /// (`SsConfig::from_lookup`), so removing the refusal or its comparison fails this. Dev and
    /// prod may run live (prod is not decided here), and the default (setting absent) is sandbox.
    #[test]
    fn canary_refuses_a_live_merchant_and_only_canary() {
        let startup = |ss: &SsConfig, sandbox: Option<&str>| {
            let values: Vec<(String, String)> = sandbox
                .map(|v| vec![("COLONY_PAYMENTS_SANDBOX".to_owned(), v.to_owned())])
                .unwrap_or_default();
            payments_config_for_ss(ss, move |name| {
                values
                    .iter()
                    .find(|(key, _)| key == name)
                    .map(|(_, value)| value.clone())
            })
        };
        let canary = SsConfig::from_lookup(lookup(&[("SS_ENV", "canary")])).unwrap();
        let dev = SsConfig::from_lookup(lookup(&[("SS_ENV", "dev")])).unwrap();
        let unset = SsConfig::from_lookup(lookup(&[])).unwrap();
        for live in ["false", "0"] {
            let err = startup(&canary, Some(live)).unwrap_err().to_string();
            assert!(
                err.contains("canary") && err.contains("COLONY_PAYMENTS_SANDBOX"),
                "{live}: {err}"
            );
            assert!(startup(&dev, Some(live)).is_ok());
            assert!(startup(&unset, Some(live)).is_ok());
        }
        assert!(startup(&canary, Some("true")).is_ok());
        assert!(startup(&canary, None).is_ok(), "unset means sandbox");
    }

    #[test]
    fn ss_mail_key_is_never_printed() {
        let c = SsConfig::from_lookup(lookup(&[
            ("SS_BOOTSTRAP_RESEND_KEY", "re_secret_value"),
            ("SS_MAIL_FROM", "Signal Story <no-reply@example.invalid>"),
        ]))
        .unwrap();
        assert_eq!(c.bootstrap_resend_key.as_deref(), Some("re_secret_value"));
        assert!(!format!("{c:?}").contains("re_secret_value"));
    }

    #[test]
    fn ss_env_helper_for_dev_or_canary_gates_is_exact() {
        for (value, expected) in [
            (None, SsEnv::Unset),
            (Some("dev"), SsEnv::Dev),
            (Some("canary"), SsEnv::Canary),
            (Some("prod"), SsEnv::Prod),
        ] {
            let set: Vec<(&str, &str)> = value.map(|v| ("SS_ENV", v)).into_iter().collect();
            let c = SsConfig::from_lookup(lookup(&set)).unwrap();
            assert_eq!(c.env, expected);
            assert_eq!(
                c.env.is_dev_or_canary(),
                matches!(expected, SsEnv::Dev | SsEnv::Canary)
            );
        }
    }

    /// There is one rule for "dev or canary", and two places that apply it: buzz-core's
    /// `TestClockAllowed::check` (the clock witness, on raw text) and `SsEnv::is_dev_or_canary`
    /// (every other gate). They must agree on every spelling, so neither can drift.
    #[test]
    fn clock_guard_and_ss_env_agree_on_dev_or_canary() {
        for env in [
            None,
            Some(""),
            Some("dev"),
            Some("canary"),
            Some("prod"),
            Some("Dev"),
            Some("DEV"),
            Some("Canary"),
            Some("production"),
            Some("staging"),
            Some("development"),
        ] {
            let clock_allowed = TestClockAllowed::check(env, Some("1")).is_ok();
            let helper = SsEnv::parse(env).is_ok_and(SsEnv::is_dev_or_canary);
            assert_eq!(clock_allowed, helper, "SS_ENV {env:?}");
        }
        // The clock guard trims whitespace and SsEnv does not; the whole configuration still
        // refuses these spellings, because `SsConfig` is strict and runs on every start.
        for env in [" dev", "dev ", " canary"] {
            let err = Config::from_lookup(lookup(&[("SS_ENV", env)])).expect_err(env);
            assert!(
                err.to_string().contains("SS_ENV must be exactly"),
                "{env}: {err}"
            );
        }
    }

    #[test]
    fn ss_config_defaults_and_flags() {
        let c = SsConfig::from_lookup(lookup(&[])).expect("defaults");
        assert_eq!(c.env, SsEnv::Unset, "unset is never dev");
        assert!(!c.test_endpoints);
        assert_eq!(c.migration_database_url, None);

        for (value, expected) in [
            ("1", true),
            ("true", true),
            ("0", false),
            ("false", false),
            ("", false),
        ] {
            let c =
                SsConfig::from_lookup(lookup(&[("SS_ENV", "dev"), ("SS_TEST_ENDPOINTS", value)]))
                    .unwrap_or_else(|e| panic!("{value:?}: {e}"));
            assert_eq!(c.test_endpoints, expected, "{value:?}");
        }
        // Canary and prod are fine while the flag is off.
        for env in ["canary", "prod"] {
            let c = SsConfig::from_lookup(lookup(&[("SS_ENV", env), ("SS_TEST_ENDPOINTS", "0")]))
                .expect("flag off");
            assert!(!c.test_endpoints);
        }
        // An unreadable flag is a startup error, not a guess.
        assert!(SsConfig::from_lookup(lookup(&[
            ("SS_ENV", "dev"),
            ("SS_TEST_ENDPOINTS", "maybe")
        ]))
        .is_err());
    }

    #[test]
    fn ss_migration_database_url_is_trimmed_and_blank_means_unset() {
        let c = SsConfig::from_lookup(lookup(&[
            ("SS_ENV", "dev"),
            ("SS_MIGRATION_DATABASE_URL", "  postgres://owner@db/x  "),
        ]))
        .unwrap();
        assert_eq!(
            c.migration_database_url.as_deref(),
            Some("postgres://owner@db/x")
        );
        let c = SsConfig::from_lookup(lookup(&[("SS_MIGRATION_DATABASE_URL", "   ")])).unwrap();
        assert_eq!(c.migration_database_url, None);
        // The URL is a credential: it must never show up in the Debug output.
        let c = SsConfig::from_lookup(lookup(&[
            ("SS_ENV", "canary"),
            ("SS_MIGRATION_DATABASE_URL", "postgres://owner:secret@db/x"),
        ]))
        .unwrap();
        assert!(!format!("{c:?}").contains("secret"));
    }

    /// An owner URL with no `SS_ENV` is a deploy that forgot the variable: refuse to start.
    #[test]
    fn owner_url_without_ss_env_is_refused() {
        for env in [None, Some("")] {
            let mut set = vec![("SS_MIGRATION_DATABASE_URL", "postgres://owner@db/x")];
            if let Some(env) = env {
                set.push(("SS_ENV", env));
            }
            let err = SsConfig::from_lookup(lookup(&set)).expect_err("must refuse");
            assert!(err.to_string().contains("SS_ENV is not"), "{env:?}: {err}");
            let err = Config::from_lookup(lookup(&set)).expect_err("Config must refuse too");
            assert!(err.to_string().contains("SS_ENV is not"), "{env:?}: {err}");
        }
        // Setting the environment makes it fine, for each environment.
        for env in ["dev", "canary", "prod"] {
            SsConfig::from_lookup(lookup(&[
                ("SS_ENV", env),
                ("SS_MIGRATION_DATABASE_URL", "postgres://owner@db/x"),
            ]))
            .unwrap_or_else(|e| panic!("{env}: {e}"));
        }
    }

    /// The case that matters: an operator who pinned the old flag to `false`
    /// must be told it is inert, not left believing media reads are still open.
    #[test]
    fn inert_media_read_auth_vars_are_reported_even_when_false() {
        let found = inert_env_vars(
            &INERT_MEDIA_READ_AUTH_VARS,
            env_of(&[("BUZZ_REQUIRE_MEDIA_GET_AUTH", "false")]),
        );

        assert_eq!(found, vec!["BUZZ_REQUIRE_MEDIA_GET_AUTH"]);
    }

    /// `BUZZ_REQUIRE_MEDIA_READ_AUTH` was advertised in `.env.example` as an
    /// accepted alias but the relay never read it, so operators may hold it
    /// today. It warns too.
    #[test]
    fn inert_media_read_auth_vars_include_the_documented_alias() {
        let found = inert_env_vars(
            &INERT_MEDIA_READ_AUTH_VARS,
            env_of(&[
                ("BUZZ_REQUIRE_MEDIA_GET_AUTH", "true"),
                ("BUZZ_REQUIRE_MEDIA_READ_AUTH", "false"),
            ]),
        );

        assert_eq!(
            found,
            vec![
                "BUZZ_REQUIRE_MEDIA_GET_AUTH",
                "BUZZ_REQUIRE_MEDIA_READ_AUTH"
            ]
        );
    }

    #[test]
    fn inert_media_read_auth_vars_stay_quiet_when_unset() {
        let found = inert_env_vars(
            &INERT_MEDIA_READ_AUTH_VARS,
            env_of(&[("BUZZ_REQUIRE_RELAY_MEMBERSHIP", "true")]),
        );

        assert!(found.is_empty(), "unrelated vars must not warn: {found:?}");
    }

    #[test]
    fn defaults_are_valid() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let config = Config::from_env().expect("default config");
        assert!(config.bind_addr.port() > 0);
        assert!(!config.database_url.is_empty());
        assert!(!config.redis_url.is_empty());
        assert_eq!(config.redis_pool_size, 16);
        assert_eq!(config.db_pool_size, 50);
        assert!(config.max_connections > 0);
        assert!(config.send_buffer_size > 0);
        assert_eq!(config.max_frame_bytes, DEFAULT_MAX_FRAME_BYTES);
        assert!(config.slow_client_grace_limit > 0);
        assert!(
            !config.pubkey_allowlist_enabled,
            "pubkey_allowlist_enabled should default to false"
        );
        assert!(
            !config.require_relay_membership,
            "require_relay_membership should default to false"
        );
        assert!(
            config.relay_owner_pubkey.is_none(),
            "relay_owner_pubkey should default to None"
        );
        assert!(
            config.relay_operator_pubkeys.is_empty(),
            "relay_operator_pubkeys should default empty (provisioning disabled)"
        );
        assert!(
            config.relay_operator_emails.is_empty(),
            "relay_operator_emails should default empty (email admin sign-in disabled)"
        );
        assert!(
            !config.allow_nip_oa_auth,
            "allow_nip_oa_auth should default to false"
        );
        assert!(
            !config.serve_git_web_gui,
            "serve_git_web_gui should default to false"
        );
        assert_eq!(
            config.media.s3_addressing_style,
            buzz_media::config::S3AddressingStyle::Path,
            "S3 addressing must default to path style for bundled MinIO compatibility"
        );
        assert!(
            config.join_policy.is_none(),
            "join_policy should default to None so policy prompts and acceptance receipts are opt-in"
        );
    }

    /// Run `Config::from_env()` with the admin variables forced to `values`,
    /// restoring the ambient environment afterwards.
    fn config_with_admin_env(values: &[(&str, Option<&str>)]) -> Result<Config, ConfigError> {
        const KEYS: [&str; 3] = ["BUZZ_ADMIN_HOST", "BUZZ_ADMIN_TOKEN", "BUZZ_ADMIN_AUTH"];
        let previous: Vec<_> = KEYS
            .iter()
            .map(|key| (*key, std::env::var_os(key)))
            .collect();
        for key in KEYS {
            std::env::remove_var(key);
        }
        for (key, value) in values {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        let config = Config::from_env();
        for (key, value) in previous {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        config
    }

    /// Like `config_with_admin_env`, but also captures the tracing output
    /// emitted during `Config::from_env()` so a test can assert the startup
    /// warning fired. The `BUZZ_ADMIN_TOKEN` warning is the sole behavioral
    /// value of retaining the guards (the variable is otherwise inert), so it
    /// must be regression-protected: deleting a warn block has to fail a test.
    fn config_with_admin_env_capturing_logs(
        values: &[(&str, Option<&str>)],
    ) -> (Result<Config, ConfigError>, String) {
        use std::sync::{Arc, Mutex};

        #[derive(Clone)]
        struct CapturingMakeWriter {
            buf: Arc<Mutex<Vec<u8>>>,
        }
        struct CapturingWriter {
            buf: Arc<Mutex<Vec<u8>>>,
        }
        impl std::io::Write for CapturingWriter {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                self.buf.lock().unwrap().extend_from_slice(data);
                Ok(data.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for CapturingMakeWriter {
            type Writer = CapturingWriter;
            fn make_writer(&'a self) -> Self::Writer {
                CapturingWriter {
                    buf: Arc::clone(&self.buf),
                }
            }
        }

        let buf = Arc::new(Mutex::new(Vec::<u8>::new()));
        let subscriber = tracing_subscriber::fmt()
            .with_writer(CapturingMakeWriter {
                buf: Arc::clone(&buf),
            })
            .with_ansi(false)
            .finish();
        let config =
            tracing::subscriber::with_default(subscriber, || config_with_admin_env(values));
        let captured = String::from_utf8(buf.lock().unwrap().clone()).unwrap_or_default();
        (config, captured)
    }

    /// Assert `captured` contains a WARN naming the removal of `BUZZ_ADMIN_TOKEN`
    /// so the migration breadcrumb Will's ruling preserved cannot silently regress.
    fn assert_admin_token_removal_warning(captured: &str) {
        assert!(
            captured.contains("WARN"),
            "expected a WARN line: {captured:?}"
        );
        for needle in ["BUZZ_ADMIN_TOKEN", "removed", "ignored"] {
            assert!(
                captured.contains(needle),
                "WARN must mention {needle:?}: {captured:?}"
            );
        }
    }

    /// A valid-looking token value, used only to prove that setting
    /// `BUZZ_ADMIN_TOKEN` is now ignored with a startup warning and never
    /// changes the resolved auth mode (token auth was removed).
    const SOME_ADMIN_TOKEN: &str =
        "5f0e1d2c3b4a59687786958493a2b1c0decadebeefcafe0123456789abcdef01";

    #[test]
    fn admin_token_set_is_ignored_and_warns_at_startup() {
        let _guard = ENV_MUTEX.lock().unwrap();
        // Token authentication was removed. A lingering BUZZ_ADMIN_TOKEN with a
        // host is ignored (logged as a warning) and never changes the resolved
        // auth mode: unset/nip98 stay nip98, disabled stays disabled.
        for (auth, expected) in [
            (None, AdminAuth::Nip98),
            (Some("nip98"), AdminAuth::Nip98),
            (Some("disabled"), AdminAuth::Disabled),
        ] {
            let (config, logs) = config_with_admin_env_capturing_logs(&[
                ("BUZZ_ADMIN_HOST", Some("admin.example")),
                ("BUZZ_ADMIN_TOKEN", Some(SOME_ADMIN_TOKEN)),
                ("BUZZ_ADMIN_AUTH", auth),
            ]);
            let admin = config
                .unwrap_or_else(|e| {
                    panic!("BUZZ_ADMIN_TOKEN with auth={auth:?} must be ignored: {e:?}")
                })
                .admin
                .expect("admin surface is configured");
            assert_eq!(admin.host, "admin.example");
            assert_eq!(
                std::mem::discriminant(&admin.auth),
                std::mem::discriminant(&expected),
                "BUZZ_ADMIN_TOKEN must not change auth mode for auth={auth:?}"
            );
            assert_admin_token_removal_warning(&logs);
        }
    }

    #[test]
    fn admin_surface_defaults_to_nip98_when_auth_unset() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let admin = config_with_admin_env(&[("BUZZ_ADMIN_HOST", Some("admin.example"))])
            .expect("config with an admin host and no BUZZ_ADMIN_AUTH")
            .admin
            .expect("admin surface is configured");
        assert_eq!(admin.host, "admin.example");
        assert!(
            matches!(admin.auth, crate::config::AdminAuth::Nip98),
            "unset BUZZ_ADMIN_AUTH must default to nip98 (fail-secure)"
        );
    }

    #[test]
    fn admin_host_bare_ipv6_literal_fails_closed() {
        let _guard = ENV_MUTEX.lock().unwrap();
        for host in ["::1", "::1:3000", "fe80::1", "2001:db8::1"] {
            let result = config_with_admin_env(&[("BUZZ_ADMIN_HOST", Some(host))]);
            assert!(
                matches!(
                    result,
                    Err(ConfigError::InvalidValue(ref message))
                        if message.contains("BUZZ_ADMIN_HOST") && message.contains("bracket")
                ),
                "bare IPv6 host {host:?} must be rejected: {result:?}"
            );
        }
    }

    #[test]
    fn admin_host_malformed_authority_fails_closed() {
        // Shapes that slip the earlier guards but are not a bare authority, so
        // they would corrupt the NIP-11 advertisement and NIP-98 `u`-tag URL:
        //   - unclosed-bracket typos start with `[` (pass the bracket guard)
        //     but are not parseable authorities;
        //   - query/fragment suffixes parse as a valid URL, but the `?x=1` /
        //     `#frag` lands in the query/fragment rather than the host, so a
        //     parse-only gate would miss them — the structural check catches them.
        let _guard = ENV_MUTEX.lock().unwrap();
        for host in [
            "[::1",
            "[::1:3000",
            "[not-closed",
            "admin.example.com?x=1",
            "admin.example.com#frag",
            "[::1]?x=1",
            "[::1]#frag",
        ] {
            let result = config_with_admin_env(&[("BUZZ_ADMIN_HOST", Some(host))]);
            assert!(
                matches!(
                    result,
                    Err(ConfigError::InvalidValue(ref message))
                        if message.contains("BUZZ_ADMIN_HOST") && message.contains("valid URL authority")
                ),
                "malformed authority {host:?} must be rejected: {result:?}"
            );
        }
    }

    #[test]
    fn admin_host_bracketed_ipv6_literal_is_accepted() {
        let _guard = ENV_MUTEX.lock().unwrap();
        for host in ["[::1]", "[::1]:3000", "[2001:db8::1]:8443"] {
            let admin = config_with_admin_env(&[("BUZZ_ADMIN_HOST", Some(host))])
                .unwrap_or_else(|e| panic!("bracketed IPv6 host {host:?} must be accepted: {e:?}"))
                .admin
                .expect("admin surface is configured");
            assert_eq!(admin.host, host);
        }
    }

    #[test]
    fn admin_host_mixed_case_is_normalized_to_lowercase() {
        let _guard = ENV_MUTEX.lock().unwrap();
        // Hostnames are case-insensitive (RFC 4343). A mixed-case BUZZ_ADMIN_HOST
        // must be stored lowercase so it round-trips through desktop URL parsing
        // (url::Url always lowercases hostnames) without a mismatch.
        for (input, expected) in [
            ("Admin.Example.com", "admin.example.com"),
            ("Admin.Example.com:8443", "admin.example.com:8443"),
            ("LOCALHOST:3000", "localhost:3000"),
        ] {
            let admin = config_with_admin_env(&[("BUZZ_ADMIN_HOST", Some(input))])
                .unwrap_or_else(|e| panic!("mixed-case host {input:?} must be accepted: {e:?}"))
                .admin
                .expect("admin surface is configured");
            assert_eq!(
                admin.host, expected,
                "host {input:?} must be stored as lowercase {expected:?}"
            );
        }
    }

    #[test]
    fn admin_token_without_a_host_is_ignored_and_warns() {
        let _guard = ENV_MUTEX.lock().unwrap();
        // Even without BUZZ_ADMIN_HOST, a lingering BUZZ_ADMIN_TOKEN is ignored
        // (logged as a warning) — token auth was removed and the admin surface
        // stays absent because the host is unset, not because of the token.
        let (config, logs) = config_with_admin_env_capturing_logs(&[
            ("BUZZ_ADMIN_HOST", None),
            ("BUZZ_ADMIN_TOKEN", Some(SOME_ADMIN_TOKEN)),
        ]);
        let admin = config
            .expect("BUZZ_ADMIN_TOKEN without a host is ignored, not a startup error")
            .admin;
        assert!(
            admin.is_none(),
            "admin surface stays absent when the host is unset: {admin:?}"
        );
        assert_admin_token_removal_warning(&logs);
    }

    #[test]
    fn disabled_mode_activates_without_a_token() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let admin = config_with_admin_env(&[
            ("BUZZ_ADMIN_HOST", Some("admin.example")),
            ("BUZZ_ADMIN_TOKEN", None),
            ("BUZZ_ADMIN_AUTH", Some("disabled")),
        ])
        .expect("disabled mode without a token is valid")
        .admin
        .expect("admin surface is configured");
        assert_eq!(admin.host, "admin.example");
        assert!(matches!(admin.auth, crate::config::AdminAuth::Disabled));
    }

    #[test]
    fn admin_auth_junk_values_all_fail_closed() {
        let _guard = ENV_MUTEX.lock().unwrap();
        for junk in [
            "1",
            "yes",
            "TRUE",
            "True",
            "false",
            "0",
            "on",
            "insecure_no_auth",
            // "token" is now a junk value — token authentication was removed.
            "token",
        ] {
            let result = config_with_admin_env(&[
                ("BUZZ_ADMIN_HOST", Some("admin.example")),
                ("BUZZ_ADMIN_TOKEN", None),
                ("BUZZ_ADMIN_AUTH", Some(junk)),
            ]);
            assert!(
                matches!(
                    result,
                    Err(ConfigError::InvalidValue(ref message))
                        if message.contains("BUZZ_ADMIN_AUTH")
                ),
                "{junk:?} must be rejected: {result:?}"
            );
        }
    }

    #[test]
    fn admin_auth_empty_string_defaults_to_nip98() {
        // An empty value (e.g. `BUZZ_ADMIN_AUTH=`) is treated as unset → nip98,
        // the fail-secure default.
        let _guard = ENV_MUTEX.lock().unwrap();
        let admin = config_with_admin_env(&[
            ("BUZZ_ADMIN_HOST", Some("admin.example")),
            ("BUZZ_ADMIN_TOKEN", None),
            ("BUZZ_ADMIN_AUTH", Some("")),
        ])
        .expect("empty BUZZ_ADMIN_AUTH defaults to nip98")
        .admin
        .expect("admin surface is configured");
        assert!(matches!(admin.auth, crate::config::AdminAuth::Nip98));
    }

    #[test]
    fn nip98_mode_parses_and_succeeds_without_pubkeys_env() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let admin = config_with_admin_env(&[
            ("BUZZ_ADMIN_HOST", Some("admin.example")),
            ("BUZZ_ADMIN_AUTH", Some("nip98")),
        ])
        .expect(
            "nip98 mode succeeds without BUZZ_ADMIN_PUBKEYS (role resolution is at request time)",
        )
        .admin
        .expect("admin surface is configured");
        assert!(matches!(admin.auth, crate::config::AdminAuth::Nip98));
    }

    #[test]
    fn malformed_relay_owner_pubkey_is_a_startup_error_not_warn_and_ignore() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("RELAY_OWNER_PUBKEY");
        for bad in ["not-a-pubkey", &"a".repeat(63), &"z".repeat(64), "abcd"] {
            std::env::set_var("RELAY_OWNER_PUBKEY", bad);
            let result = Config::from_env();
            std::env::remove_var("RELAY_OWNER_PUBKEY");
            assert!(
                matches!(
                    result,
                    Err(ConfigError::InvalidValue(ref message))
                        if message.contains("RELAY_OWNER_PUBKEY")
                ),
                "malformed RELAY_OWNER_PUBKEY {bad:?} must be a startup error, got: {result:?}"
            );
        }
        // Restore.
        match previous {
            Some(v) => std::env::set_var("RELAY_OWNER_PUBKEY", v),
            None => std::env::remove_var("RELAY_OWNER_PUBKEY"),
        }
    }

    #[test]
    fn valid_relay_owner_pubkey_parses_correctly() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("RELAY_OWNER_PUBKEY");
        let valid = "a".repeat(64);
        std::env::set_var("RELAY_OWNER_PUBKEY", &valid);
        let config = Config::from_env().expect("valid RELAY_OWNER_PUBKEY parses");
        std::env::remove_var("RELAY_OWNER_PUBKEY");
        if let Some(v) = previous {
            std::env::set_var("RELAY_OWNER_PUBKEY", v);
        }
        assert_eq!(config.relay_owner_pubkey, Some(valid));
    }

    #[test]
    fn s3_addressing_style_env_accepts_virtual_and_rejects_invalid_values() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("BUZZ_S3_ADDRESSING_STYLE");

        std::env::set_var("BUZZ_S3_ADDRESSING_STYLE", "virtual");
        let configured = Config::from_env()
            .expect("virtual style config")
            .media
            .s3_addressing_style;

        std::env::set_var("BUZZ_S3_ADDRESSING_STYLE", "auto");
        let invalid = Config::from_env();

        if let Some(value) = previous {
            std::env::set_var("BUZZ_S3_ADDRESSING_STYLE", value);
        } else {
            std::env::remove_var("BUZZ_S3_ADDRESSING_STYLE");
        }

        assert_eq!(configured, buzz_media::config::S3AddressingStyle::Virtual);
        assert!(matches!(
            invalid,
            Err(ConfigError::InvalidValue(ref message))
                if message.contains("BUZZ_S3_ADDRESSING_STYLE must be 'path' or 'virtual'")
        ));
    }

    #[cfg(unix)]
    #[test]
    fn s3_addressing_style_env_rejects_non_unicode_values() {
        use std::os::unix::ffi::OsStringExt;

        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("BUZZ_S3_ADDRESSING_STYLE");
        std::env::set_var(
            "BUZZ_S3_ADDRESSING_STYLE",
            std::ffi::OsString::from_vec(vec![0xff]),
        );

        let invalid = Config::from_env();

        if let Some(value) = previous {
            std::env::set_var("BUZZ_S3_ADDRESSING_STYLE", value);
        } else {
            std::env::remove_var("BUZZ_S3_ADDRESSING_STYLE");
        }

        assert!(matches!(
            invalid,
            Err(ConfigError::InvalidValue(ref message))
                if message.contains("must be valid Unicode")
        ));
    }

    #[test]
    fn redis_pool_size_env_override_and_invalid_fallback() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("BUZZ_REDIS_POOL_SIZE");

        std::env::set_var("BUZZ_REDIS_POOL_SIZE", "32");
        let overridden = Config::from_env().expect("config").redis_pool_size;

        std::env::set_var("BUZZ_REDIS_POOL_SIZE", "0");
        let zero = Config::from_env().expect("config").redis_pool_size;

        std::env::set_var("BUZZ_REDIS_POOL_SIZE", "not-a-number");
        let junk = Config::from_env().expect("config").redis_pool_size;

        if let Some(value) = previous {
            std::env::set_var("BUZZ_REDIS_POOL_SIZE", value);
        } else {
            std::env::remove_var("BUZZ_REDIS_POOL_SIZE");
        }

        assert_eq!(overridden, 32);
        assert_eq!(zero, 16, "zero must fall back to the default");
        assert_eq!(junk, 16, "unparsable value must fall back to the default");
    }

    #[test]
    fn db_pool_size_env_override_and_invalid_fallback() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("BUZZ_DB_POOL_SIZE");

        std::env::set_var("BUZZ_DB_POOL_SIZE", "80");
        let overridden = Config::from_env().expect("config").db_pool_size;

        std::env::set_var("BUZZ_DB_POOL_SIZE", "0");
        let zero = Config::from_env().expect("config").db_pool_size;

        std::env::set_var("BUZZ_DB_POOL_SIZE", "not-a-number");
        let junk = Config::from_env().expect("config").db_pool_size;

        if let Some(value) = previous {
            std::env::set_var("BUZZ_DB_POOL_SIZE", value);
        } else {
            std::env::remove_var("BUZZ_DB_POOL_SIZE");
        }

        assert_eq!(overridden, 80);
        assert_eq!(zero, 50, "zero must fall back to the default");
        assert_eq!(junk, 50, "unparsable value must fall back to the default");
    }

    #[test]
    fn db_read_pool_size_env_override_and_invalid_fallback() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("BUZZ_DB_READ_POOL_SIZE");

        std::env::remove_var("BUZZ_DB_READ_POOL_SIZE");
        let unset = Config::from_env().expect("config").db_read_pool_size;

        std::env::set_var("BUZZ_DB_READ_POOL_SIZE", "40");
        let overridden = Config::from_env().expect("config").db_read_pool_size;

        std::env::set_var("BUZZ_DB_READ_POOL_SIZE", "0");
        let zero = Config::from_env().expect("config").db_read_pool_size;

        std::env::set_var("BUZZ_DB_READ_POOL_SIZE", "not-a-number");
        let junk = Config::from_env().expect("config").db_read_pool_size;

        if let Some(value) = previous {
            std::env::set_var("BUZZ_DB_READ_POOL_SIZE", value);
        } else {
            std::env::remove_var("BUZZ_DB_READ_POOL_SIZE");
        }

        assert_eq!(unset, None, "unset must inherit the writer pool sizing");
        assert_eq!(overridden, Some(40));
        assert_eq!(zero, None, "zero must fall back to inheriting");
        assert_eq!(junk, None, "unparsable value must fall back to inheriting");
    }

    #[test]
    fn read_database_url_unset_or_blank_is_none() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("READ_DATABASE_URL");

        std::env::remove_var("READ_DATABASE_URL");
        let unset = Config::from_env().expect("config").read_database_url;

        std::env::set_var("READ_DATABASE_URL", "   ");
        let blank = Config::from_env().expect("config").read_database_url;

        std::env::set_var("READ_DATABASE_URL", "postgres://buzz:pw@replica:5432/buzz"); // sadscan:disable np.postgres.1
        let set = Config::from_env().expect("config").read_database_url;

        if let Some(value) = previous {
            std::env::set_var("READ_DATABASE_URL", value);
        } else {
            std::env::remove_var("READ_DATABASE_URL");
        }

        assert_eq!(unset, None, "unset READ_DATABASE_URL must disable routing");
        assert_eq!(blank, None, "blank READ_DATABASE_URL must disable routing");
        assert_eq!(
            set.as_deref(),
            Some("postgres://buzz:pw@replica:5432/buzz") // sadscan:disable np.postgres.1
        );
    }

    #[test]
    fn replica_read_max_age_defaults_off_and_rejects_junk() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("BUZZ_REPLICA_READ_MAX_AGE_MS");
        let previous_old = std::env::var_os("BUZZ_REPLICA_HEAD_MAX_AGE_SECS");
        std::env::remove_var("BUZZ_REPLICA_HEAD_MAX_AGE_SECS");

        std::env::remove_var("BUZZ_REPLICA_READ_MAX_AGE_MS");
        let unset = Config::from_env().expect("config").replica_read_max_age_ms;

        std::env::set_var("BUZZ_REPLICA_READ_MAX_AGE_MS", "1000");
        let set = Config::from_env().expect("config").replica_read_max_age_ms;

        std::env::set_var("BUZZ_REPLICA_READ_MAX_AGE_MS", "0");
        let zero = Config::from_env().expect("config").replica_read_max_age_ms;

        std::env::set_var("BUZZ_REPLICA_READ_MAX_AGE_MS", "soon");
        let junk = Config::from_env();

        // The retired seconds-denominated name must be a hard startup
        // error even alongside a valid new-name value: silently ignoring
        // it (or honouring it) would mean 1000x the intended budget.
        std::env::set_var("BUZZ_REPLICA_READ_MAX_AGE_MS", "1000");
        std::env::set_var("BUZZ_REPLICA_HEAD_MAX_AGE_SECS", "5");
        let old_name = Config::from_env();

        std::env::remove_var("BUZZ_REPLICA_HEAD_MAX_AGE_SECS");
        if let Some(value) = previous {
            std::env::set_var("BUZZ_REPLICA_READ_MAX_AGE_MS", value);
        } else {
            std::env::remove_var("BUZZ_REPLICA_READ_MAX_AGE_MS");
        }
        if let Some(value) = previous_old {
            std::env::set_var("BUZZ_REPLICA_HEAD_MAX_AGE_SECS", value);
        }

        assert_eq!(unset, 0, "replica read routing must default off");
        assert_eq!(set, 1000);
        assert_eq!(zero, 0, "explicit 0 is off");
        assert!(
            junk.is_err(),
            "an unparsable budget must fail loudly, not silently disable"
        );
        match old_name {
            Err(ConfigError::InvalidValue(message)) => assert!(
                message.contains("BUZZ_REPLICA_READ_MAX_AGE_MS"),
                "the error must name the replacement env var, got: {message}"
            ),
            other => panic!("old env name must hard-fail startup, got {other:?}"),
        }
    }

    #[test]
    fn drain_jitter_defaults_off_and_rejects_junk() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("BUZZ_DRAIN_JITTER_MS");

        std::env::remove_var("BUZZ_DRAIN_JITTER_MS");
        let unset = Config::from_env().expect("config").drain_jitter_ms;

        std::env::set_var("BUZZ_DRAIN_JITTER_MS", "20000");
        let set = Config::from_env().expect("config").drain_jitter_ms;

        std::env::set_var("BUZZ_DRAIN_JITTER_MS", "60000");
        let capped = Config::from_env().expect("config").drain_jitter_ms;

        std::env::set_var("BUZZ_DRAIN_JITTER_MS", "0");
        let zero = Config::from_env().expect("config").drain_jitter_ms;

        std::env::set_var("BUZZ_DRAIN_JITTER_MS", "soon");
        let junk = Config::from_env();

        std::env::set_var("BUZZ_DRAIN_JITTER_MS", "");
        let empty = Config::from_env()
            .expect("empty is a valid kill switch")
            .drain_jitter_ms;

        std::env::set_var("BUZZ_DRAIN_JITTER_MS", "   ");
        let blank = Config::from_env()
            .expect("whitespace-only is a valid kill switch")
            .drain_jitter_ms;

        if let Some(value) = previous {
            std::env::set_var("BUZZ_DRAIN_JITTER_MS", value);
        } else {
            std::env::remove_var("BUZZ_DRAIN_JITTER_MS");
        }

        assert_eq!(unset, 0, "drain jitter must default off");
        assert_eq!(set, MAX_DRAIN_JITTER_MS);
        assert_eq!(
            capped, MAX_DRAIN_JITTER_MS,
            "oversized jitter leaves close-frame flush headroom"
        );
        assert_eq!(zero, 0, "explicit 0 is off");
        assert!(
            junk.is_err(),
            "an unparsable jitter must fail loudly, not silently disable"
        );
        assert_eq!(
            empty, 0,
            "an empty value is treated as unset — a kill switch, not a crashloop"
        );
        assert_eq!(blank, 0, "a whitespace-only value is treated as unset");
    }

    #[test]
    fn audit_logging_defaults_on_and_accepts_explicit_off() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("BUZZ_AUDIT_ENABLED");
        std::env::remove_var("BUZZ_AUDIT_ENABLED");
        assert!(parse_bool("BUZZ_AUDIT_ENABLED", true).unwrap());
        std::env::set_var("BUZZ_AUDIT_ENABLED", "false");
        assert!(!parse_bool("BUZZ_AUDIT_ENABLED", true).unwrap());
        if let Some(value) = previous {
            std::env::set_var("BUZZ_AUDIT_ENABLED", value);
        } else {
            std::env::remove_var("BUZZ_AUDIT_ENABLED");
        }
    }

    #[test]
    fn audit_logging_rejects_invalid_boolean() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("BUZZ_AUDIT_ENABLED");
        std::env::set_var("BUZZ_AUDIT_ENABLED", "sometimes");
        let result = parse_bool("BUZZ_AUDIT_ENABLED", true);
        if let Some(value) = previous {
            std::env::set_var("BUZZ_AUDIT_ENABLED", value);
        } else {
            std::env::remove_var("BUZZ_AUDIT_ENABLED");
        }
        assert!(matches!(
            result,
            Err(ConfigError::InvalidValue(ref message))
                if message.contains("BUZZ_AUDIT_ENABLED")
        ));
    }

    #[test]
    fn join_policy_age_attestation_rejects_invalid_boolean() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("BUZZ_AGE_ATTESTATION_REQUIRED");
        std::env::set_var("BUZZ_AGE_ATTESTATION_REQUIRED", "sometimes");
        let result = parse_optional_bool("BUZZ_AGE_ATTESTATION_REQUIRED");
        if let Some(value) = previous {
            std::env::set_var("BUZZ_AGE_ATTESTATION_REQUIRED", value);
        } else {
            std::env::remove_var("BUZZ_AGE_ATTESTATION_REQUIRED");
        }
        assert!(matches!(
            result,
            Err(ConfigError::InvalidValue(ref message))
                if message.contains("BUZZ_AGE_ATTESTATION_REQUIRED")
        ));
    }

    #[test]
    fn rate_limits_can_be_overridden() {
        let _guard = ENV_MUTEX.lock().unwrap();
        std::env::set_var("BUZZ_RATE_LIMIT_HUMAN_MESSAGES_PER_MIN", "1001");
        std::env::set_var("BUZZ_RATE_LIMIT_HUMAN_RECORD_WRITES_PER_MIN", "1005");
        std::env::set_var("BUZZ_RATE_LIMIT_GIF_SEARCHES_PER_MIN", "1004");
        std::env::set_var("BUZZ_RATE_LIMIT_HUMAN_API_CALLS_PER_MIN", "1002");
        std::env::set_var("BUZZ_RATE_LIMIT_HUMAN_WS_EVENTS_PER_SEC", "1003");

        let config = Config::from_env().expect("config");

        std::env::remove_var("BUZZ_RATE_LIMIT_HUMAN_MESSAGES_PER_MIN");
        std::env::remove_var("BUZZ_RATE_LIMIT_HUMAN_RECORD_WRITES_PER_MIN");
        std::env::remove_var("BUZZ_RATE_LIMIT_GIF_SEARCHES_PER_MIN");
        std::env::remove_var("BUZZ_RATE_LIMIT_HUMAN_API_CALLS_PER_MIN");
        std::env::remove_var("BUZZ_RATE_LIMIT_HUMAN_WS_EVENTS_PER_SEC");
        assert_eq!(config.auth.rate_limits.human_messages_per_min, 1001);
        assert_eq!(config.auth.rate_limits.human_record_writes_per_min, 1005);
        assert_eq!(config.auth.rate_limits.gif_searches_per_min, 1004);
        assert_eq!(config.auth.rate_limits.human_api_calls_per_min, 1002);
        assert_eq!(config.auth.rate_limits.human_ws_events_per_sec, 1003);
    }

    #[test]
    fn rate_limit_overrides_reject_zero() {
        let _guard = ENV_MUTEX.lock().unwrap();
        std::env::set_var("BUZZ_RATE_LIMIT_HUMAN_WS_EVENTS_PER_SEC", "0");
        let result = Config::from_env();
        std::env::remove_var("BUZZ_RATE_LIMIT_HUMAN_WS_EVENTS_PER_SEC");

        assert!(matches!(
            result,
            Err(ConfigError::InvalidValue(ref message))
                if message.contains("BUZZ_RATE_LIMIT_HUMAN_WS_EVENTS_PER_SEC")
        ));
    }

    #[test]
    fn relay_operator_pubkeys_parse_dedupe_and_normalize() {
        let _guard = ENV_MUTEX.lock().unwrap();
        std::env::set_var(
            "RELAY_OPERATOR_PUBKEYS",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA,bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb,aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        );
        std::env::set_var(
            "RELAY_OPERATOR_API_ORIGIN",
            "http://buzz.mesh.bb-production.com",
        );
        let config = Config::from_env().expect("config");
        std::env::remove_var("RELAY_OPERATOR_PUBKEYS");
        std::env::remove_var("RELAY_OPERATOR_API_ORIGIN");

        assert_eq!(
            config.relay_operator_pubkeys,
            vec![
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string(),
            ]
        );
    }

    #[test]
    fn relay_operator_pubkeys_invalid_entry_is_error() {
        let _guard = ENV_MUTEX.lock().unwrap();
        std::env::set_var("RELAY_OPERATOR_PUBKEYS", "not-a-pubkey");
        let result = Config::from_env();
        std::env::remove_var("RELAY_OPERATOR_PUBKEYS");

        assert!(matches!(
            result,
            Err(ConfigError::InvalidValue(ref msg)) if msg.contains("RELAY_OPERATOR_PUBKEYS")
        ));
    }

    #[test]
    fn relay_operator_emails_parse_dedupe_and_normalize() {
        let _guard = ENV_MUTEX.lock().unwrap();
        std::env::set_var(
            "RELAY_OPERATOR_EMAILS",
            " Admin@Example.Test ,admin@example.test, SECOND@EXAMPLE.TEST ",
        );
        let config = Config::from_env().expect("config");
        std::env::remove_var("RELAY_OPERATOR_EMAILS");

        assert_eq!(
            config.relay_operator_emails,
            vec![
                RelayOperatorEmail::Account("admin@example.test".to_owned()),
                RelayOperatorEmail::Account("second@example.test".to_owned()),
            ]
        );
    }

    #[test]
    fn relay_operator_emails_parse_normalized_alias_entries() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let pubkey = "A".repeat(64);
        std::env::set_var(
            "RELAY_OPERATOR_EMAILS",
            format!("alias@Example.Test = {pubkey}, plain@example.test"),
        );
        let config = Config::from_env().expect("config");
        std::env::remove_var("RELAY_OPERATOR_EMAILS");

        assert_eq!(
            config.relay_operator_emails,
            vec![
                RelayOperatorEmail::Alias {
                    email: "alias@example.test".to_owned(),
                    pubkey: "a".repeat(64),
                },
                RelayOperatorEmail::Account("plain@example.test".to_owned()),
            ]
        );
    }

    #[test]
    fn relay_operator_emails_reject_invalid_entries() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let invalid = "not-an-email=must-not-appear-in-startup-error";
        std::env::set_var("RELAY_OPERATOR_EMAILS", invalid);
        let result = Config::from_env();
        std::env::remove_var("RELAY_OPERATOR_EMAILS");

        assert!(matches!(
            result,
            Err(ConfigError::InvalidValue(ref message))
                if message.contains("RELAY_OPERATOR_EMAILS entry 1")
                    && !message.contains("must-not-appear-in-startup-error")
        ));
    }

    #[test]
    fn relay_operator_pubkeys_without_api_origin_boots_and_warns() {
        // Regression: RELAY_OPERATOR_PUBKEYS is the shared allowlist for both
        // community provisioning and the NIP-98 admin console. Configuring the
        // admin console (pubkeys) must NOT force the provisioning origin — boot
        // succeeds; provisioning stays fail-closed at request time.
        let _guard = ENV_MUTEX.lock().unwrap();
        std::env::set_var(
            "RELAY_OPERATOR_PUBKEYS",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        );
        std::env::remove_var("RELAY_OPERATOR_API_ORIGIN");
        let result = Config::from_env();
        std::env::remove_var("RELAY_OPERATOR_PUBKEYS");

        let config = result.expect("pubkeys-set/origin-unset must boot, not fail closed");
        assert_eq!(
            config.relay_operator_pubkeys,
            vec!["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string()]
        );
        assert!(
            config.relay_operator_api_origin.is_none(),
            "origin stays unset — only the provisioning path requires it, at request time"
        );
    }

    #[test]
    fn relay_operator_api_origin_rejects_paths() {
        let _guard = ENV_MUTEX.lock().unwrap();
        std::env::set_var("RELAY_OPERATOR_API_ORIGIN", "https://buzz.example/operator");
        let result = Config::from_env();
        std::env::remove_var("RELAY_OPERATOR_API_ORIGIN");

        assert!(matches!(
            result,
            Err(ConfigError::InvalidValue(ref msg)) if msg.contains("must be an http(s) origin")
        ));
    }

    #[test]
    fn push_is_opt_in_and_gateway_is_required_when_enabled() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous_enabled = std::env::var_os("BUZZ_PUSH_ENABLED");
        let previous = std::env::var_os("BUZZ_PUSH_GATEWAY_DELIVERY_URL");
        std::env::remove_var("BUZZ_PUSH_ENABLED");
        std::env::remove_var("BUZZ_PUSH_GATEWAY_DELIVERY_URL");
        let config = Config::from_env().expect("default config");
        assert!(!config.push_enabled);
        assert!(config.push_gateway_delivery_url.is_none());

        std::env::set_var("BUZZ_PUSH_ENABLED", "true");
        let result = Config::from_env();
        assert!(matches!(
            result,
            Err(ConfigError::InvalidValue(ref message))
                if message.contains("must be configured")
        ));

        std::env::set_var(
            "BUZZ_PUSH_GATEWAY_DELIVERY_URL",
            "https://push.example/v1/deliveries/apns",
        );
        let config = Config::from_env().expect("enabled push config");
        assert!(config.push_enabled);
        assert_eq!(
            config
                .push_gateway_delivery_url
                .as_ref()
                .map(url::Url::as_str),
            Some("https://push.example/v1/deliveries/apns")
        );

        std::env::set_var("BUZZ_PUSH_GATEWAY_DELIVERY_URL", "");
        let result = Config::from_env();
        assert!(matches!(
            result,
            Err(ConfigError::InvalidValue(ref message))
                if message.contains("must not be empty")
        ));

        std::env::set_var("BUZZ_PUSH_ENABLED", "false");
        let config = Config::from_env().expect("disabled push config");
        assert!(config.push_gateway_delivery_url.is_none());

        if let Some(value) = previous_enabled {
            std::env::set_var("BUZZ_PUSH_ENABLED", value);
        } else {
            std::env::remove_var("BUZZ_PUSH_ENABLED");
        }
        if let Some(value) = previous {
            std::env::set_var("BUZZ_PUSH_GATEWAY_DELIVERY_URL", value);
        } else {
            std::env::remove_var("BUZZ_PUSH_GATEWAY_DELIVERY_URL");
        }
    }

    #[test]
    fn invalid_push_enabled_value_is_rejected() {
        let _guard = ENV_MUTEX.lock().unwrap();
        let previous = std::env::var_os("BUZZ_PUSH_ENABLED");
        std::env::set_var("BUZZ_PUSH_ENABLED", "sometimes");
        let result = Config::from_env();
        if let Some(value) = previous {
            std::env::set_var("BUZZ_PUSH_ENABLED", value);
        } else {
            std::env::remove_var("BUZZ_PUSH_ENABLED");
        }
        assert!(matches!(
            result,
            Err(ConfigError::InvalidValue(ref message))
                if message.contains("BUZZ_PUSH_ENABLED")
        ));
    }

    #[test]
    fn push_gateway_url_is_exact_and_fail_closed() {
        assert!(parse_push_gateway_delivery_url("https://push.example/v1/deliveries/apns").is_ok());
        for invalid in [
            "http://push.example/v1/deliveries/apns",
            "https://push.example:8443/v1/deliveries/apns",
            "https://push.example/v1/deliveries/apns/",
            "https://push.example/v1/deliveries/apns?token=x",
            "https://user@push.example/v1/deliveries/apns",
        ] {
            assert!(
                parse_push_gateway_delivery_url(invalid).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn invalid_push_gateway_timeout_is_not_silently_defaulted() {
        let _guard = ENV_MUTEX.lock().unwrap();
        std::env::set_var("BUZZ_PUSH_GATEWAY_TIMEOUT_MS", "99");
        let result = Config::from_env();
        std::env::remove_var("BUZZ_PUSH_GATEWAY_TIMEOUT_MS");
        assert!(matches!(
            result,
            Err(ConfigError::InvalidValue(ref message))
                if message.contains("BUZZ_PUSH_GATEWAY_TIMEOUT_MS")
        ));
    }

    #[test]
    fn invalid_push_executor_key_id_is_rejected() {
        let _guard = ENV_MUTEX.lock().unwrap();
        std::env::set_var("BUZZ_PUSH_EXECUTOR_KEY_ID", "");
        let result = Config::from_env();
        std::env::remove_var("BUZZ_PUSH_EXECUTOR_KEY_ID");
        assert!(matches!(
            result,
            Err(ConfigError::InvalidValue(ref message))
                if message.contains("BUZZ_PUSH_EXECUTOR_KEY_ID")
        ));
    }

    #[test]
    fn invalid_bind_addr_returns_error() {
        assert!(matches!(
            parse_bind_addr("not-an-addr"),
            Err(ConfigError::InvalidBindAddr(_))
        ));
    }

    #[test]
    fn pairing_relay_url_accepts_websocket_urls_and_rejects_http() {
        let _guard = ENV_MUTEX.lock().unwrap();
        std::env::set_var("BUZZ_PAIRING_RELAY_URL", "wss://pairing.buzz.xyz");
        let config = Config::from_env().expect("config");
        assert_eq!(
            config.pairing_relay_url.as_deref(),
            Some("wss://pairing.buzz.xyz")
        );

        std::env::set_var("BUZZ_PAIRING_RELAY_URL", "https://pairing.buzz.xyz");
        let result = Config::from_env();
        std::env::remove_var("BUZZ_PAIRING_RELAY_URL");
        assert!(matches!(
            result,
            Err(ConfigError::InvalidValue(ref msg)) if msg.contains("BUZZ_PAIRING_RELAY_URL")
        ));
    }

    #[test]
    fn max_frame_bytes_can_be_configured() {
        let _guard = ENV_MUTEX.lock().unwrap();
        std::env::set_var("BUZZ_MAX_FRAME_BYTES", "262144");
        let config = Config::from_env().expect("config");
        std::env::remove_var("BUZZ_MAX_FRAME_BYTES");
        assert_eq!(config.max_frame_bytes, 262_144);
    }

    #[test]
    fn git_repo_path_is_created_if_missing() {
        let _guard = ENV_MUTEX.lock().unwrap();
        // Pick a path under temp_dir that definitely doesn't exist yet.
        let base = std::env::temp_dir().join(format!(
            "buzz-test-git-repo-path-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let nested = base.join("nested").join("repos");
        assert!(!nested.exists(), "test precondition: path must not exist");

        std::env::set_var("BUZZ_GIT_REPO_PATH", &nested);
        let result = Config::from_env();
        std::env::remove_var("BUZZ_GIT_REPO_PATH");

        let config = result.expect("config should self-bootstrap missing git_repo_path");
        assert_eq!(config.git_repo_path, nested);
        assert!(
            nested.is_dir(),
            "git_repo_path should exist after config load"
        );

        // Cleanup.
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    #[cfg(unix)]
    fn git_repo_path_unwritable_returns_error() {
        // Try to create a path under a regular file — must fail.
        // Using /dev/null as the parent guarantees create_dir_all fails on unix.
        let bogus = std::path::PathBuf::from("/dev/null/cannot-create-here");
        let result = ensure_git_repo_path(&bogus);
        assert!(
            matches!(result, Err(ConfigError::InvalidValue(ref msg)) if msg.contains("BUZZ_GIT_REPO_PATH")),
            "expected InvalidValue mentioning BUZZ_GIT_REPO_PATH, got {result:?}"
        );
    }
}
