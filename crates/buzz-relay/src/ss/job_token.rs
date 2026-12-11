//! The claim token: what a Mac holds for one claimed job, and the extractor that checks it.
//!
//! A claim hands the Mac one token. The token is `ssjt.<job id>.<generation>.<secret>`: the job
//! id and the claim generation are plain, the secret is 32 random bytes (base64url). The database
//! keeps only the sha256 of the secret (`claim_token_hash`), never the token, so a database leak
//! gives nobody a token. The token travels only in the `Authorization: Bearer` header, never in a
//! URL, and is never logged: [`ClaimToken`] has no `Display` and prints as `ClaimToken(<hidden>)`.
//!
//! What a token is good for, checked on every call ([`verify`]):
//! * a token that does not parse, names no job, whose secret is not the one the job holds now, or
//!   whose generation is not the job's: 401 `invalid_job_token`. The secret is checked first and
//!   the answer is the same for every one of these, so a probe, a guess or a stale token learns
//!   nothing, not even that the job exists or was claimed again. The first claimer's late calls
//!   after another claim took the job are refused this way and change nothing (the job keeps only
//!   the hash of the newest secret);
//! * the token the job last gave out, for a job that is queued again after its lease ran out (its
//!   secret still matches until the next claim): 409 `job_reassigned`;
//! * the token the job last gave out, for a job that finished: 409 `job_finished`;
//! * otherwise the call is allowed, for that job only. [`JobAuth`] carries the job's agent and
//!   its [`JobScope`] (the typed ids it was given), which the tool endpoints of later tasks check
//!   before touching anything.

use axum::extract::{FromRef, FromRequestParts};
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use buzz_core::ss::jobs::{AgentSlug, JobInputs, JobType};
use buzz_db::ss_agent_jobs::{self, JobRow};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use super::permission::ApiError;

/// What every token starts with.
const PREFIX: &str = "ssjt";

/// The most characters a token header may hold before it is refused without parsing.
const MAX_TOKEN_CHARS: usize = 200;

/// A job's claim token. Hold it, send it, never log it.
#[derive(Clone, PartialEq, Eq)]
pub struct ClaimToken(String);

impl ClaimToken {
    /// The token text, for the one response that hands it to the Mac and for the Mac's header.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for ClaimToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClaimToken(<hidden>)")
    }
}

/// A fresh token for `job_id` at claim `generation`, and the hash the database keeps.
pub fn issue(job_id: Uuid, generation: i64) -> (ClaimToken, [u8; 32]) {
    let secret = rand::random::<[u8; 32]>();
    let hash = hash_secret(&secret);
    let token = format!(
        "{PREFIX}.{}.{generation}.{}",
        job_id.simple(),
        URL_SAFE_NO_PAD.encode(secret)
    );
    (ClaimToken(token), hash)
}

fn hash_secret(secret: &[u8]) -> [u8; 32] {
    Sha256::digest(secret).into()
}

/// The parts of a token.
struct Parsed {
    job_id: Uuid,
    generation: i64,
    secret_hash: [u8; 32],
}

fn parse(token: &str) -> Option<Parsed> {
    if token.len() > MAX_TOKEN_CHARS {
        return None;
    }
    let mut parts = token.splitn(4, '.');
    if parts.next()? != PREFIX {
        return None;
    }
    let job_id = Uuid::try_parse(parts.next()?).ok()?;
    let generation: i64 = parts.next()?.parse().ok()?;
    let secret = URL_SAFE_NO_PAD.decode(parts.next()?).ok()?;
    if secret.len() != 32 || generation < 1 {
        return None;
    }
    Some(Parsed {
        job_id,
        generation,
        secret_hash: hash_secret(&secret),
    })
}

/// Why a token was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenError {
    /// No token, a token that does not parse, an unknown job or a wrong secret.
    Invalid,
    /// The job was claimed again (or is queued again): this token is no longer the holder's.
    Reassigned,
    /// The job finished.
    Finished,
}

impl From<TokenError> for ApiError {
    fn from(e: TokenError) -> Self {
        match e {
            TokenError::Invalid => ApiError {
                status: StatusCode::UNAUTHORIZED,
                code: "invalid_job_token",
                message: "That job token is not valid.",
            },
            TokenError::Reassigned => ApiError {
                status: StatusCode::CONFLICT,
                code: "job_reassigned",
                message: "This job was given to another run.",
            },
            TokenError::Finished => ApiError {
                status: StatusCode::CONFLICT,
                code: "job_finished",
                message: "This job is finished.",
            },
        }
    }
}

/// Why [`verify`] failed.
#[derive(Debug)]
pub enum VerifyError {
    /// The token was refused.
    Token(TokenError),
    /// The database failed.
    Database(sqlx::Error),
}

impl From<sqlx::Error> for VerifyError {
    fn from(e: sqlx::Error) -> Self {
        VerifyError::Database(e)
    }
}

impl From<VerifyError> for ApiError {
    fn from(e: VerifyError) -> Self {
        match e {
            VerifyError::Token(t) => t.into(),
            VerifyError::Database(e) => e.into(),
        }
    }
}

/// The token in the `Authorization: Bearer` header, or `None`.
pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let token = value.strip_prefix("Bearer ")?.trim();
    (!token.is_empty()).then_some(token)
}

/// Check a token against its job and return the job. `lock` takes the job's row lock until the
/// transaction ends (the lifecycle calls do, so a lease sweep or a second call cannot interleave);
/// without it the row is only read.
pub async fn verify(
    conn: &mut PgConnection,
    token: Option<&str>,
    lock: bool,
) -> Result<JobRow, VerifyError> {
    let invalid = || VerifyError::Token(TokenError::Invalid);
    let parsed = token.and_then(parse).ok_or_else(invalid)?;
    let job = if lock {
        ss_agent_jobs::get_for_update(conn, parsed.job_id).await?
    } else {
        ss_agent_jobs::get(conn, parsed.job_id).await?
    }
    .ok_or_else(invalid)?;
    // The secret first: it must be the one the job holds now. The comparison is constant time, and
    // an absent hash fails it the same way a wrong one does. Nothing else about the token is
    // looked at until it passes, so a wrong or stale token gets one answer whatever it names.
    let stored = job.claim_token_hash.as_deref().unwrap_or(&[0u8; 32]);
    let secret_matches: bool = parsed.secret_hash.ct_eq(stored).into();
    if !secret_matches || job.claim_token_hash.is_none() {
        return Err(invalid());
    }
    // Each claim issues a new secret, so a matching secret has the job's generation. A token that
    // names another generation was made up.
    if parsed.generation != job.claim_generation {
        return Err(invalid());
    }
    match job.status.as_str() {
        "claimed" | "running" => Ok(job),
        "queued" => Err(VerifyError::Token(TokenError::Reassigned)),
        _ => Err(VerifyError::Token(TokenError::Finished)),
    }
}

/// The ids a job was given. A tool endpoint allows a call only on these.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JobScope {
    /// The campaign the job works for.
    pub campaign_id: Option<Uuid>,
    /// The prospects a `scout_read_pages` job may read.
    pub prospect_ids: Vec<Uuid>,
    /// The daily list a `messenger_prepare_list` job prepares.
    pub list_id: Option<Uuid>,
    /// The inbound message a `messenger_read_reply` job reads.
    pub message_id: Option<Uuid>,
}

impl JobScope {
    /// The scope of a job's typed inputs.
    pub fn from_inputs(inputs: &JobInputs) -> Self {
        match inputs {
            JobInputs::ScoutFindProspects { campaign_id } => Self {
                campaign_id: Some(*campaign_id),
                ..Self::default()
            },
            JobInputs::ScoutReadPages {
                campaign_id,
                prospect_ids,
            } => Self {
                campaign_id: Some(*campaign_id),
                prospect_ids: prospect_ids.clone(),
                ..Self::default()
            },
            JobInputs::MessengerPrepareList { list_id } => Self {
                list_id: Some(*list_id),
                ..Self::default()
            },
            JobInputs::MessengerReadReply { message_id } => Self {
                message_id: Some(*message_id),
                ..Self::default()
            },
        }
    }

    /// The job works for this campaign.
    pub fn allows_campaign(&self, id: Uuid) -> bool {
        self.campaign_id == Some(id)
    }

    /// The job was given this prospect to read.
    pub fn allows_prospect(&self, id: Uuid) -> bool {
        self.prospect_ids.contains(&id)
    }

    /// The job prepares this list.
    pub fn allows_list(&self, id: Uuid) -> bool {
        self.list_id == Some(id)
    }

    /// The job reads this message.
    pub fn allows_message(&self, id: Uuid) -> bool {
        self.message_id == Some(id)
    }
}

/// A request carrying a valid claim token: which job, which agent, and what it may touch. Later
/// tasks' tool endpoints take this as an argument; a request with no valid token never reaches
/// their handler.
#[derive(Debug, Clone)]
pub struct JobAuth {
    /// The job the token belongs to.
    pub job_id: Uuid,
    /// The agent running it.
    pub agent: AgentSlug,
    /// The job's type.
    pub job_type: JobType,
    /// The ids the job was given.
    pub scope: JobScope,
}

impl JobAuth {
    /// Build from a verified job row.
    pub fn from_job(job: &JobRow) -> Result<Self, ApiError> {
        let (Some(agent), Some(job_type)) = (
            AgentSlug::parse(&job.agent_slug),
            JobType::parse(&job.job_type),
        ) else {
            tracing::error!(job_id = %job.id, "a claimed job has an unknown agent or type");
            return Err(ApiError::internal());
        };
        let inputs = JobInputs::parse(job_type, &job.inputs).map_err(|e| {
            tracing::error!(job_id = %job.id, error = %e, "a claimed job has invalid inputs");
            ApiError::internal()
        })?;
        Ok(Self {
            job_id: job.id,
            agent,
            job_type,
            scope: JobScope::from_inputs(&inputs),
        })
    }
}

impl<S> FromRequestParts<S> for JobAuth
where
    PgPool: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let pool = PgPool::from_ref(state);
        let mut conn = pool.acquire().await?;
        let job = verify(&mut conn, bearer(&parts.headers), false).await?;
        JobAuth::from_job(&job)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_round_trips_and_only_its_hash_is_kept() {
        let id = Uuid::new_v4();
        let (token, hash) = issue(id, 3);
        let parsed = parse(token.expose()).expect("parses");
        assert_eq!(parsed.job_id, id);
        assert_eq!(parsed.generation, 3);
        assert_eq!(parsed.secret_hash, hash);
        // The hash is not in the token.
        assert!(!token.expose().contains(&hex::encode(hash)));
    }

    #[test]
    fn two_tokens_for_one_job_differ() {
        let id = Uuid::new_v4();
        let (a, ha) = issue(id, 1);
        let (b, hb) = issue(id, 1);
        assert_ne!(a.expose(), b.expose());
        assert_ne!(ha, hb);
    }

    #[test]
    fn the_secret_is_32_random_bytes() {
        let (token, _) = issue(Uuid::new_v4(), 1);
        let secret = token.expose().rsplit('.').next().expect("secret part");
        assert_eq!(URL_SAFE_NO_PAD.decode(secret).expect("base64url").len(), 32);
    }

    #[test]
    fn a_token_never_prints() {
        let (token, _) = issue(Uuid::new_v4(), 1);
        let shown = format!("{token:?}");
        assert_eq!(shown, "ClaimToken(<hidden>)");
        assert!(!shown.contains(token.expose()));
    }

    #[test]
    fn bad_tokens_do_not_parse() {
        let id = Uuid::new_v4();
        let (good, _) = issue(id, 1);
        let secret = good.expose().rsplit('.').next().expect("secret").to_owned();
        let bad = [
            String::new(),
            "ssjt".to_owned(),
            format!("nope.{}.1.{secret}", id.simple()),
            format!("ssjt.not-a-uuid.1.{secret}"),
            format!("ssjt.{}.0.{secret}", id.simple()),
            format!("ssjt.{}.-4.{secret}", id.simple()),
            format!("ssjt.{}.x.{secret}", id.simple()),
            format!("ssjt.{}.1.{}", id.simple(), "AAAA"),
            format!("ssjt.{}.1.{}", id.simple(), "a".repeat(400)),
            format!("ssjt.{}.1.***", id.simple()),
        ];
        for text in bad {
            assert!(parse(&text).is_none(), "{text}");
        }
    }

    #[test]
    fn the_bearer_header_is_read_exactly() {
        let mut headers = HeaderMap::new();
        assert_eq!(bearer(&headers), None);
        headers.insert(AUTHORIZATION, "Bearer abc".parse().expect("header"));
        assert_eq!(bearer(&headers), Some("abc"));
        headers.insert(AUTHORIZATION, "Nostr abc".parse().expect("header"));
        assert_eq!(bearer(&headers), None);
        headers.insert(AUTHORIZATION, "Bearer ".parse().expect("header"));
        assert_eq!(bearer(&headers), None);
    }

    #[test]
    fn scope_holds_only_the_given_ids() {
        let (c, p, other) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let scope = JobScope::from_inputs(&JobInputs::ScoutReadPages {
            campaign_id: c,
            prospect_ids: vec![p],
        });
        assert!(scope.allows_campaign(c) && !scope.allows_campaign(other));
        assert!(scope.allows_prospect(p) && !scope.allows_prospect(other));
        assert!(!scope.allows_list(other) && !scope.allows_message(other));
        let scope = JobScope::from_inputs(&JobInputs::MessengerReadReply { message_id: p });
        assert!(scope.allows_message(p) && !scope.allows_campaign(c));
    }
}
