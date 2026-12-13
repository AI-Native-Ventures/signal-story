//! One-time sign-in codes, kept in Redis.
//!
//! - A code is six digits. Redis holds only a keyed hash of it (HMAC-SHA256 under a key derived from
//!   `SS_SECRETS_KEK`, over the number and the code), and the Redis key itself is a keyed hash of the
//!   number, so a Redis dump shows neither numbers nor codes.
//! - It lives `portal.code_minutes` (10) and is single use: a right code deletes it in the same
//!   script that checked it (the effect of `GETDEL`), so two verifies of one code are one 200 and
//!   one 401.
//! - `portal.code_attempts` (5) wrong tries burn it: the fifth wrong try deletes it, and the right
//!   code after that is as wrong as any other.
//! - A second request inside `portal.code_resend_seconds` (30) is refused with the seconds left, and
//!   more than `portal.codes_per_hour` (5) requests in an hour are refused with the seconds until
//!   the oldest one ages out.
//!
//! Every limit is checked and written by ONE Lua script, so two requests at once cannot both slip
//! under a limit. The scripts take the time as an argument (the Clock port's `now`), not from Redis,
//! so the calendar rules (expiry, the gap, the hour) are provable with the test clock; the real
//! Redis expiry is only a backstop a minute past the logical one.
//!
//! The limits count requests for a number whether or not an account is behind it (see
//! [`Requested::Counted`]): a 429 must not tell a stranger that a number has an account.
//!
//! # Cost shape
//!
//! A request is one script of a handful of Redis commands on two small keys (a hash of four fields
//! and a sorted set of at most `portal.codes_per_hour` members); a verify is one script on one key.
//! Neither depends on how many numbers or codes exist.

use std::sync::Arc;

use deadpool_redis::Pool;
use hmac::{Hmac, KeyInit, Mac};
use redis::Script;
use sha2::Sha256;
use zeroize::Zeroizing;

type HmacSha256 = Hmac<Sha256>;

/// The rules, read from the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeRules {
    /// How long a code lives, in milliseconds (`portal.code_minutes`).
    pub ttl_ms: i64,
    /// Wrong tries that burn a code (`portal.code_attempts`).
    pub attempts: i64,
    /// The gap between two requests, in milliseconds (`portal.code_resend_seconds`).
    pub resend_ms: i64,
    /// Requests per number per hour (`portal.codes_per_hour`).
    pub per_hour: i64,
}

/// What a code request came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Requested {
    /// The code was stored: send it.
    Stored,
    /// The request was counted but there is nothing to send (no active account behind the number).
    Counted,
    /// Too soon after the last request.
    Gap {
        /// Seconds until another request is allowed.
        retry_after_seconds: u64,
    },
    /// Too many requests this hour.
    HourlyCap {
        /// Seconds until another request is allowed.
        retry_after_seconds: u64,
    },
}

/// Why Redis could not answer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodeError {
    /// Redis is unreachable or answered something unreadable.
    #[error("the code store is unavailable")]
    Unavailable,
}

const HOUR_MS: i64 = 3_600_000;
/// How long past its logical end a key lingers in Redis, so the script (which uses the Clock port's
/// time) is what decides, and Redis only cleans up.
const BACKSTOP_MS: i64 = 60_000;

const REQUEST_SCRIPT: &str = r"
local now = tonumber(ARGV[1])
local gap = tonumber(ARGV[2])
local hour = tonumber(ARGV[3])
local cap = tonumber(ARGV[4])
local ttl = tonumber(ARGV[5])
local newest = redis.call('ZRANGE', KEYS[2], -1, -1, 'WITHSCORES')
if #newest > 0 then
  local age = now - tonumber(newest[2])
  if age >= 0 and age < gap then
    return {-1, gap - age}
  end
end
redis.call('ZREMRANGEBYSCORE', KEYS[2], '-inf', now - hour)
if redis.call('ZCARD', KEYS[2]) >= cap then
  local oldest = redis.call('ZRANGE', KEYS[2], 0, 0, 'WITHSCORES')
  return {-2, tonumber(oldest[2]) + hour - now}
end
redis.call('ZADD', KEYS[2], now, ARGV[8])
redis.call('PEXPIRE', KEYS[2], hour + tonumber(ARGV[9]))
if ARGV[6] == '1' then
  redis.call('DEL', KEYS[1])
  redis.call('HSET', KEYS[1], 'h', ARGV[7], 'tries', 0, 'exp', now + ttl)
  redis.call('PEXPIRE', KEYS[1], ttl + tonumber(ARGV[9]))
  return {1, 0}
end
return {0, 0}
";

const VERIFY_SCRIPT: &str = r"
local now = tonumber(ARGV[1])
local fields = redis.call('HMGET', KEYS[1], 'h', 'tries', 'exp')
if not fields[1] then
  return 0
end
if tonumber(fields[3]) <= now then
  redis.call('DEL', KEYS[1])
  return 0
end
if fields[1] == ARGV[3] then
  redis.call('DEL', KEYS[1])
  return 1
end
local tries = redis.call('HINCRBY', KEYS[1], 'tries', 1)
if tries >= tonumber(ARGV[2]) then
  redis.call('DEL', KEYS[1])
end
return 0
";

/// The code store.
#[derive(Clone)]
pub struct Codes {
    redis: Pool,
    key: Arc<Zeroizing<[u8; 32]>>,
}

impl std::fmt::Debug for Codes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Codes")
            .field("key", &"[redacted]")
            .finish_non_exhaustive()
    }
}

fn keyed(key: &[u8; 32], parts: &[&[u8]]) -> String {
    // HMAC accepts a key of any length, so this cannot fail; the fallback keeps the function total
    // without an `expect` on a production path.
    let Ok(mut mac) = HmacSha256::new_from_slice(key) else {
        return "0".repeat(64);
    };
    for part in parts {
        mac.update(&(part.len() as u64).to_le_bytes());
        mac.update(part);
    }
    hex::encode(mac.finalize().into_bytes())
}

impl Codes {
    /// A store over `redis`, keyed from `SS_SECRETS_KEK`.
    pub fn new(redis: Pool, kek: &[u8; 32]) -> Self {
        let derived = keyed(kek, &[b"ss-portal-codes-v1"]);
        let mut key = Zeroizing::new([0_u8; 32]);
        if let Ok(bytes) = hex::decode(derived) {
            key.copy_from_slice(&bytes[..32]);
        }
        Self {
            redis,
            key: Arc::new(key),
        }
    }

    fn code_key(&self, cell: &str) -> String {
        format!(
            "ss:portal:code:{}",
            &keyed(&self.key, &[b"cell", cell.as_bytes()])[..40]
        )
    }

    fn sends_key(&self, cell: &str) -> String {
        format!(
            "ss:portal:code-sends:{}",
            &keyed(&self.key, &[b"cell", cell.as_bytes()])[..40]
        )
    }

    fn code_hash(&self, cell: &str, code: &str) -> String {
        keyed(&self.key, &[b"code", cell.as_bytes(), code.as_bytes()])
    }

    /// A new code: six digits, evenly spread (a value that would favour low digits is redrawn).
    pub fn new_code() -> Zeroizing<String> {
        loop {
            let n: u32 = rand::random();
            if n < 4_294_000_000 {
                return Zeroizing::new(format!("{:06}", n % 1_000_000));
            }
        }
    }

    /// Whether `code` is six digits, the only shape a code has.
    pub fn is_well_formed(code: &str) -> bool {
        code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit())
    }

    /// Count a code request for `cell` and, when `code` is `Some`, store it. `now_ms` is the Clock
    /// port's time in milliseconds.
    pub async fn request(
        &self,
        cell: &str,
        code: Option<&str>,
        rules: CodeRules,
        now_ms: i64,
    ) -> Result<Requested, CodeError> {
        let mut conn = self.redis.get().await.map_err(|_| CodeError::Unavailable)?;
        let nonce = format!("{now_ms}:{}", hex::encode(rand::random::<[u8; 8]>()));
        let answer: Vec<i64> = Script::new(REQUEST_SCRIPT)
            .key(self.code_key(cell))
            .key(self.sends_key(cell))
            .arg(now_ms)
            .arg(rules.resend_ms)
            .arg(HOUR_MS)
            .arg(rules.per_hour)
            .arg(rules.ttl_ms)
            .arg(if code.is_some() { "1" } else { "0" })
            .arg(code.map(|c| self.code_hash(cell, c)).unwrap_or_default())
            .arg(nonce)
            .arg(BACKSTOP_MS)
            .invoke_async(&mut *conn)
            .await
            .map_err(|_| CodeError::Unavailable)?;
        let wait = |ms: i64| u64::try_from((ms.max(0) + 999) / 1000).unwrap_or(0);
        match answer.as_slice() {
            [1, _] => Ok(Requested::Stored),
            [0, _] => Ok(Requested::Counted),
            [-1, ms] => Ok(Requested::Gap {
                retry_after_seconds: wait(*ms),
            }),
            [-2, ms] => Ok(Requested::HourlyCap {
                retry_after_seconds: wait(*ms),
            }),
            _ => Err(CodeError::Unavailable),
        }
    }

    /// Check `code` for `cell`: `true` once, and the code is gone. A wrong code counts toward
    /// burning it.
    pub async fn verify(
        &self,
        cell: &str,
        code: &str,
        rules: CodeRules,
        now_ms: i64,
    ) -> Result<bool, CodeError> {
        let mut conn = self.redis.get().await.map_err(|_| CodeError::Unavailable)?;
        let answer: i64 = Script::new(VERIFY_SCRIPT)
            .key(self.code_key(cell))
            .arg(now_ms)
            .arg(rules.attempts)
            .arg(self.code_hash(cell, code))
            .invoke_async(&mut *conn)
            .await
            .map_err(|_| CodeError::Unavailable)?;
        Ok(answer == 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_six_digits_and_the_shape_check_is_exact() {
        for _ in 0..200 {
            assert!(Codes::is_well_formed(&Codes::new_code()));
        }
        assert!(Codes::is_well_formed("004821"));
        for bad in [
            "",
            "12345",
            "1234567",
            "12345a",
            " 12345",
            "١٢٣٤٥٦",
            "12 456",
        ] {
            assert!(!Codes::is_well_formed(bad), "{bad:?}");
        }
    }

    #[test]
    fn codes_are_spread_over_the_whole_range() {
        let mut leading_zero = 0;
        for _ in 0..3000 {
            if Codes::new_code().starts_with('0') {
                leading_zero += 1;
            }
        }
        // One in ten start with 0; allow a wide band so the check never flakes.
        assert!((150..450).contains(&leading_zero), "{leading_zero}");
    }
}
