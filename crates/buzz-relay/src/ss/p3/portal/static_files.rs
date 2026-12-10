//! The built portal app: `index.html` and the hashed files under `assets/`.
//!
//! Two kinds of answer. `/assets/*` files carry a content hash in their name, so they are cached
//! for a year and never revalidated (`immutable`). Everything else the browser asks for is a page
//! of the single-page app, which is `index.html` with `Cache-Control: no-store`, so a new release
//! reaches every owner on their next visit.
//!
//! Cost shape: one file read per request (a few kilobytes for the index, a hashed bundle for an
//! asset), no database, no lock. The operating system caches the files.

use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::http::header::{CACHE_CONTROL, CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use tokio_util::io::ReaderStream;

/// An asset larger than this is refused (the build never makes one; this only bounds a mistake).
const MAX_ASSET_BYTES: u64 = 32 * 1024 * 1024;

/// What a hashed asset is cached as: forever.
pub const IMMUTABLE: &str = "public, max-age=31536000, immutable";

/// What the app shell is cached as: never.
pub const NO_STORE: &str = "no-store";

/// The portal app on disk.
#[derive(Debug, Clone)]
pub struct StaticFiles {
    dir: PathBuf,
}

impl StaticFiles {
    /// The folder holding `index.html` and `assets/` (the `SS_PORTAL_DIR` build output).
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// `index.html`, with no-store. `head` sends the headers only.
    pub async fn index(&self, head: bool) -> Response {
        let path = self.dir.join("index.html");
        match tokio::fs::read(&path).await {
            Ok(bytes) => {
                let length = bytes.len();
                let body = if head {
                    Body::empty()
                } else {
                    Body::from(bytes)
                };
                let mut response = Response::new(body);
                let headers = response.headers_mut();
                headers.insert(
                    CONTENT_TYPE,
                    HeaderValue::from_static("text/html; charset=utf-8"),
                );
                headers.insert(CACHE_CONTROL, HeaderValue::from_static(NO_STORE));
                headers.insert(CONTENT_LENGTH, HeaderValue::from(length));
                response
            }
            Err(error) => {
                // The folder was checked at startup, so this is a deployment fault: say so
                // plainly and never leak the path.
                tracing::error!(path = %path.display(), %error, "portal index.html unreadable");
                unavailable()
            }
        }
    }

    /// One file under `assets/`, named by its path segments below it. A segment that is empty,
    /// hidden (starts with a dot) or carries a separator makes the whole name a 404, so no name
    /// can leave the folder.
    pub async fn asset(&self, segments: &[String], head: bool) -> Response {
        if segments.is_empty() || !segments.iter().all(|s| safe_segment(s)) {
            return not_found();
        }
        let mut path = self.dir.join("assets");
        for segment in segments {
            path.push(segment);
        }
        let Ok(file) = tokio::fs::File::open(&path).await else {
            return not_found();
        };
        let Ok(meta) = file.metadata().await else {
            return not_found();
        };
        if !meta.is_file() || meta.len() > MAX_ASSET_BYTES {
            return not_found();
        }
        let mut response = if head {
            Response::new(Body::empty())
        } else {
            Response::new(Body::from_stream(ReaderStream::new(file)))
        };
        let headers = response.headers_mut();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type(&path)));
        headers.insert(CACHE_CONTROL, HeaderValue::from_static(IMMUTABLE));
        headers.insert(CONTENT_LENGTH, HeaderValue::from(meta.len()));
        response
    }
}

/// A path segment that names one ordinary file or folder: not empty, not hidden, no separator,
/// no control character.
fn safe_segment(segment: &str) -> bool {
    !segment.is_empty()
        && !segment.starts_with('.')
        && !segment.contains(['/', '\\', '\0'])
        && !segment.chars().any(char::is_control)
}

/// The content type for a build output file, by extension. Anything unknown is a download.
fn content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("html") => "text/html; charset=utf-8",
        Some("json" | "map") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("avif") => "image/avif",
        Some("gif") => "image/gif",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("txt") => "text/plain; charset=utf-8",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// 404 with the same plain body everywhere on the portal host.
pub fn not_found() -> Response {
    let mut response = (StatusCode::NOT_FOUND, "Not found").into_response();
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(NO_STORE));
    response
}

fn unavailable() -> Response {
    let mut response = (
        StatusCode::SERVICE_UNAVAILABLE,
        "This page is not available right now. Try again in a moment.",
    )
        .into_response();
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(NO_STORE));
    response
}
