//! The headers every response on the portal host carries.
//!
//! The portal app is first-party code, but it shows owners pictures served from the preview host
//! and posts a form to PayFast, so the policy names exactly those two outside places and nothing
//! else. Built websites never run here: they run on the preview host, a different origin.

use axum::http::header::{HeaderName, CONTENT_SECURITY_POLICY, REFERRER_POLICY};
use axum::http::{HeaderMap, HeaderValue};

/// `X-Content-Type-Options`.
const X_CONTENT_TYPE_OPTIONS: HeaderName = HeaderName::from_static("x-content-type-options");

/// The `Content-Security-Policy` value for the portal, with `preview_host` as the one outside
/// place pictures may come from. `preview_host` is the validated `SS_PREVIEW_HOST`.
pub fn content_security_policy(preview_host: &str) -> String {
    format!(
        "default-src 'self'; img-src 'self' data: https://{preview_host}; connect-src 'self'; \
         form-action 'self' https://www.payfast.co.za https://sandbox.payfast.co.za; \
         frame-ancestors 'none'; base-uri 'none'"
    )
}

/// The three security headers, ready to put on a response. Built once at startup.
#[derive(Debug, Clone)]
pub struct SecurityHeaders {
    csp: HeaderValue,
}

impl SecurityHeaders {
    /// `None` when the preview host cannot be written as a header value (config validation
    /// already refuses such a host, so this does not happen in a running relay).
    pub fn new(preview_host: &str) -> Option<Self> {
        Some(Self {
            csp: HeaderValue::from_str(&content_security_policy(preview_host)).ok()?,
        })
    }

    /// Set the policy, `Referrer-Policy: no-referrer` and `X-Content-Type-Options: nosniff`,
    /// replacing any value a handler set: the portal host has one policy.
    pub fn apply(&self, headers: &mut HeaderMap) {
        headers.insert(CONTENT_SECURITY_POLICY, self.csp.clone());
        headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
        headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    }
}
