//! Keeps an open Signal Story WebSocket honest after its device is signed out.
//!
//! Sign-out closes sockets right away on this machine and tells the others over Redis, but that
//! message is a speed-up, not the guarantee: Redis can be down, a subscriber can lag, the client
//! can drop its request after the commit. The guarantee is here, and it only needs the database:
//!
//! - every authenticated socket in the Signal Story community looks its device row up again at
//!   most every [`RECHECK_EVERY`] (30 seconds) and closes when the device is signed out or its
//!   admin was removed ([`watch`]);
//! - every write (`EVENT`) looks the row up before the event is handled and is refused, and the
//!   socket closed, when the device is gone ([`write_verdict`]).
//!
//! The work is bounded: one primary key lookup (two index probes, see `device_state`) per socket
//! per interval, one per write, none for reads (`REQ`, `COUNT`, `CLOSE`) in between. A signed-out
//! device therefore keeps its socket for at most 30 seconds, and can write nothing in that time.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use buzz_core::tenant::SS_COMMUNITY_ID;
use tokio::time::MissedTickBehavior;

use crate::api::relay_members::{ss_device, SsDevice};
use crate::connection::{AuthState, ConnectionState};
use crate::protocol::RelayMessage;
use crate::state::AppState;

/// How often an open socket looks its device up again. Part of the sign-out promise: a signed-out
/// device keeps its socket for at most this long.
pub(crate) const RECHECK_EVERY: Duration = Duration::from_secs(30);

/// What a test sets to shorten the recheck for the real connection loop (0 means the real one).
#[cfg(test)]
static RECHECK_OVERRIDE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The interval the connection loop uses: [`RECHECK_EVERY`], except in tests that drive the real
/// connection and cannot wait 30 seconds.
pub(crate) fn recheck_every() -> Duration {
    #[cfg(test)]
    {
        let ms = RECHECK_OVERRIDE_MS.load(std::sync::atomic::Ordering::Relaxed);
        if ms > 0 {
            return Duration::from_millis(ms);
        }
    }
    RECHECK_EVERY
}

/// Test hook: make the real connection loop recheck every `every` (`None` restores 30 seconds).
#[cfg(test)]
pub(crate) fn set_recheck_every_for_test(every: Option<Duration>) {
    let ms = every.map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    RECHECK_OVERRIDE_MS.store(ms, std::sync::atomic::Ordering::Relaxed);
}

/// What the closed socket is told.
const SIGNED_OUT_NOTICE: &str = "restricted: this computer was signed out";

/// Where the device row is read from. Production reads Postgres; tests can inject an answer.
#[async_trait]
pub(crate) trait DeviceLookup: Send + Sync {
    /// Whether the device key (64 hex characters) is registered, not signed out and belongs to
    /// an active admin. `Err` means the database could not be asked.
    async fn standing(&self, pubkey_hex: &str) -> Result<SsDevice, String>;
}

/// The production lookup: the relay's own database pool.
pub(crate) struct StateLookup(pub(crate) Arc<AppState>);

#[async_trait]
impl DeviceLookup for StateLookup {
    async fn standing(&self, pubkey_hex: &str) -> Result<SsDevice, String> {
        match ss_device(&self.0, pubkey_hex).await? {
            // Not an admin device: still welcome when it is a registered agent key (R88).
            SsDevice::Unknown => {
                let member = self
                    .0
                    .db
                    .is_relay_member(
                        buzz_core::tenant::CommunityId::from_uuid(SS_COMMUNITY_ID),
                        pubkey_hex,
                    )
                    .await
                    .map_err(|e| format!("relay membership check failed: {e}"))?;
                Ok(if member {
                    SsDevice::Active
                } else {
                    SsDevice::Unknown
                })
            }
            known => Ok(known),
        }
    }
}

/// The device key an open socket depends on: its own key, or the owner's when it came in through
/// a NIP-OA attestation. `None` outside the Signal Story community and before AUTH finishes.
pub(crate) fn device_key(conn: &ConnectionState) -> Option<String> {
    if *conn.tenant.community().as_uuid() != SS_COMMUNITY_ID {
        return None;
    }
    match conn.auth_state_snapshot() {
        AuthState::Authenticated(ctx) => {
            Some(ctx.agent_owner_pubkey.unwrap_or(ctx.pubkey).to_hex())
        }
        AuthState::Pending { .. } | AuthState::Failed => None,
    }
}

/// What one recheck found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Recheck {
    /// Not a Signal Story socket, or not signed in yet: nothing to check.
    NotApplicable,
    /// The device is still good.
    Active,
    /// The device was signed out (or removed); the socket has been told and cancelled.
    Closed,
    /// The database could not be asked; the socket is left as it is and asked again next time.
    Unavailable,
}

fn close_signed_out(conn: &ConnectionState) {
    conn.send(RelayMessage::notice(SIGNED_OUT_NOTICE));
    conn.cancel.cancel();
}

/// Look the socket's device up once and close the socket when it is gone.
pub(crate) async fn check_once(conn: &ConnectionState, lookup: &dyn DeviceLookup) -> Recheck {
    let Some(key) = device_key(conn) else {
        return Recheck::NotApplicable;
    };
    match lookup.standing(&key).await {
        Ok(SsDevice::Active) => {
            metrics::counter!("buzz_ss_socket_recheck_total", "outcome" => "active").increment(1);
            Recheck::Active
        }
        Ok(SsDevice::SignedOut | SsDevice::Unknown) => {
            metrics::counter!("buzz_ss_socket_recheck_total", "outcome" => "closed").increment(1);
            close_signed_out(conn);
            Recheck::Closed
        }
        Err(error) => {
            metrics::counter!("buzz_ss_socket_recheck_total", "outcome" => "unavailable")
                .increment(1);
            tracing::warn!(
                conn_id = %conn.conn_id,
                error = %error,
                "signal story socket recheck could not read the device row; trying again later"
            );
            Recheck::Unavailable
        }
    }
}

/// Recheck the socket's device every `every` until the socket ends. Spawned once per Signal
/// Story socket; it ends when the socket is cancelled, including by itself.
pub(crate) async fn watch(
    conn: Arc<ConnectionState>,
    lookup: Arc<dyn DeviceLookup>,
    every: Duration,
) {
    // The first check is one full interval after the socket opens: AUTH has just looked the
    // device up.
    let mut ticks = tokio::time::interval_at(tokio::time::Instant::now() + every, every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = conn.cancel.cancelled() => return,
            _ = ticks.tick() => {}
        }
        if check_once(&conn, lookup.as_ref()).await == Recheck::Closed {
            return;
        }
    }
}

/// What a write is told when its device was signed out.
pub(crate) const WRITE_SIGNED_OUT: &str = SIGNED_OUT_NOTICE;

/// What a write is told when the database could not be asked. The device may be perfectly fine,
/// so this never says "signed out". The code before the colon is the machine-readable part.
pub(crate) const WRITE_UNAVAILABLE: &str =
    "session_check_unavailable: Could not check this computer's sign-in. Try again.";

/// The answer to "may this socket write right now".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteVerdict {
    /// Go ahead (also: not a Signal Story socket).
    Allowed,
    /// The device is signed out (or removed); the socket was told and closed.
    SignedOut,
    /// The database could not be asked: this write is refused, the socket stays open.
    Unavailable,
}

impl WriteVerdict {
    /// The refusal text for the client, `None` when the write may go ahead.
    pub(crate) fn refusal(self) -> Option<&'static str> {
        match self {
            Self::Allowed => None,
            Self::SignedOut => Some(WRITE_SIGNED_OUT),
            Self::Unavailable => Some(WRITE_UNAVAILABLE),
        }
    }
}

/// Whether this socket may write right now. Looks the device up before the event is handled.
/// A Signal Story socket whose device is gone is closed; one whose device cannot be read is
/// refused this write (fail closed, with its own words) and left open. Other communities are
/// always allowed.
pub(crate) async fn write_verdict(
    conn: &ConnectionState,
    lookup: &dyn DeviceLookup,
) -> WriteVerdict {
    match check_once(conn, lookup).await {
        Recheck::NotApplicable | Recheck::Active => WriteVerdict::Allowed,
        Recheck::Closed => WriteVerdict::SignedOut,
        Recheck::Unavailable => {
            metrics::counter!("buzz_ss_write_check_unavailable_total").increment(1);
            WriteVerdict::Unavailable
        }
    }
}

/// How long ending a socket waits for its watch task after asking it to stop.
const WATCH_STOP_BOUND: Duration = Duration::from_secs(1);

/// End the watch task of a socket that is going away. The task may be inside a device lookup
/// (a pool acquire can wait for the pool's whole timeout), so it is aborted instead of waited
/// for, and the join is bounded: a stuck lookup never delays the socket's cleanup.
pub(crate) async fn stop_watch(task: tokio::task::JoinHandle<()>) {
    task.abort();
    let _ = tokio::time::timeout(WATCH_STOP_BOUND, task).await;
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;
    use crate::connection::tests::authenticated_state;
    use buzz_core::tenant::{CommunityId, TenantContext};

    /// A lookup the test steers: signed out or not, readable or not, and how often it was asked.
    #[derive(Default)]
    struct Fake {
        signed_out: AtomicBool,
        unreadable: AtomicBool,
        asked: AtomicUsize,
    }

    #[async_trait]
    impl DeviceLookup for Fake {
        async fn standing(&self, _pubkey_hex: &str) -> Result<SsDevice, String> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            if self.unreadable.load(Ordering::SeqCst) {
                return Err("database down".to_owned());
            }
            Ok(if self.signed_out.load(Ordering::SeqCst) {
                SsDevice::SignedOut
            } else {
                SsDevice::Active
            })
        }
    }

    fn ss_conn(community: uuid::Uuid) -> Arc<ConnectionState> {
        let (conn, _rx) = crate::connection::tests::test_conn_with_auth(authenticated_state());
        let mut owned = Arc::try_unwrap(conn).unwrap_or_else(|_| unreachable!("fresh connection"));
        owned.tenant =
            TenantContext::resolved(CommunityId::from_uuid(community), "ss.test".to_owned());
        Arc::new(owned)
    }

    /// Let every ready task run to its next wait.
    async fn settle() {
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
    }

    async fn advance(by: Duration) {
        tokio::time::advance(by).await;
        settle().await;
    }

    /// The window is the interval: open and untouched just before it, closed just after, and
    /// the lookup was asked once per interval, not once per message or per second.
    #[tokio::test(start_paused = true)]
    async fn a_signed_out_device_loses_its_socket_at_the_next_recheck() {
        assert_eq!(RECHECK_EVERY, Duration::from_secs(30));
        let conn = ss_conn(SS_COMMUNITY_ID);
        let fake = Arc::new(Fake::default());
        let task = tokio::spawn(watch(
            Arc::clone(&conn),
            Arc::clone(&fake) as Arc<dyn DeviceLookup>,
            RECHECK_EVERY,
        ));
        // The watch must have started (and set its first tick) before the clock moves.
        settle().await;

        advance(Duration::from_secs(29)).await;
        assert_eq!(
            fake.asked.load(Ordering::SeqCst),
            0,
            "no lookup before the interval"
        );
        advance(Duration::from_secs(2)).await;
        assert_eq!(fake.asked.load(Ordering::SeqCst), 1, "one lookup at 30 s");
        assert!(
            !conn.cancel.is_cancelled(),
            "an active device keeps its socket"
        );

        // The device is signed out (and the Redis message never arrived).
        fake.signed_out.store(true, Ordering::SeqCst);
        advance(Duration::from_secs(28)).await;
        assert!(!conn.cancel.is_cancelled(), "still inside the interval");
        advance(Duration::from_secs(3)).await;
        assert!(conn.cancel.is_cancelled(), "closed by the next recheck");
        assert_eq!(fake.asked.load(Ordering::SeqCst), 2);
        task.await.expect("the watch ends with the socket");
    }

    /// A database that cannot be read does not close every socket, and the next interval asks
    /// again.
    #[tokio::test(start_paused = true)]
    async fn an_unreadable_database_leaves_the_socket_and_asks_again() {
        let conn = ss_conn(SS_COMMUNITY_ID);
        let fake = Arc::new(Fake::default());
        fake.unreadable.store(true, Ordering::SeqCst);
        let task = tokio::spawn(watch(
            Arc::clone(&conn),
            Arc::clone(&fake) as Arc<dyn DeviceLookup>,
            RECHECK_EVERY,
        ));
        // The watch must have started (and set its first tick) before the clock moves.
        settle().await;
        advance(Duration::from_secs(31)).await;
        assert!(!conn.cancel.is_cancelled());
        fake.unreadable.store(false, Ordering::SeqCst);
        fake.signed_out.store(true, Ordering::SeqCst);
        advance(Duration::from_secs(30)).await;
        assert!(conn.cancel.is_cancelled());
        task.await.expect("the watch ends");
    }

    /// A socket that ends on its own ends the watch without another lookup.
    #[tokio::test(start_paused = true)]
    async fn the_watch_ends_with_the_socket() {
        let conn = ss_conn(SS_COMMUNITY_ID);
        let fake = Arc::new(Fake::default());
        let task = tokio::spawn(watch(
            Arc::clone(&conn),
            Arc::clone(&fake) as Arc<dyn DeviceLookup>,
            RECHECK_EVERY,
        ));
        // The watch must have started (and set its first tick) before the clock moves.
        settle().await;
        conn.cancel.cancel();
        task.await.expect("the watch ends");
        assert_eq!(fake.asked.load(Ordering::SeqCst), 0);
    }

    /// Writes look the device up every time, inside the interval, and close on a signed-out
    /// device; an unreadable database refuses the write but keeps the socket.
    #[tokio::test]
    async fn a_write_is_checked_before_it_is_handled() {
        let conn = ss_conn(SS_COMMUNITY_ID);
        let fake = Fake::default();
        assert_eq!(write_verdict(&conn, &fake).await, WriteVerdict::Allowed);
        assert_eq!(write_verdict(&conn, &fake).await, WriteVerdict::Allowed);
        assert_eq!(fake.asked.load(Ordering::SeqCst), 2, "one lookup per write");

        fake.unreadable.store(true, Ordering::SeqCst);
        assert_eq!(
            write_verdict(&conn, &fake).await,
            WriteVerdict::Unavailable,
            "fail closed"
        );
        assert!(!conn.cancel.is_cancelled(), "but the socket stays");

        fake.unreadable.store(false, Ordering::SeqCst);
        fake.signed_out.store(true, Ordering::SeqCst);
        assert_eq!(write_verdict(&conn, &fake).await, WriteVerdict::SignedOut);
        assert!(conn.cancel.is_cancelled());
    }

    /// A lookup that never answers, as a stuck pool would.
    struct Stuck;

    #[async_trait]
    impl DeviceLookup for Stuck {
        async fn standing(&self, _pubkey_hex: &str) -> Result<SsDevice, String> {
            std::future::pending().await
        }
    }

    /// The write refusal for an unreadable database is its own thing: it carries the code
    /// `session_check_unavailable`, and never the words "signed out".
    #[test]
    fn an_unreadable_database_is_not_called_signed_out() {
        let unavailable = WriteVerdict::Unavailable.refusal().expect("refused");
        assert!(unavailable.starts_with("session_check_unavailable: "));
        assert!(unavailable.contains("Could not check this computer's sign-in. Try again."));
        assert!(!unavailable.contains("signed out"));
        let signed_out = WriteVerdict::SignedOut.refusal().expect("refused");
        assert!(signed_out.contains("signed out"));
        assert_eq!(WriteVerdict::Allowed.refusal(), None);
    }

    /// Ending a socket whose watch is stuck inside a device lookup does not wait for the lookup:
    /// the cleanup finishes inside the bound (here with the clock paused, so the only way to pass
    /// is to not wait at all, or to wait exactly the bound).
    #[tokio::test(start_paused = true)]
    async fn a_stuck_lookup_does_not_hold_up_the_end_of_the_socket() {
        let conn = ss_conn(SS_COMMUNITY_ID);
        let task = tokio::spawn(watch(
            Arc::clone(&conn),
            Arc::new(Stuck) as Arc<dyn DeviceLookup>,
            RECHECK_EVERY,
        ));
        settle().await;
        // The watch is now inside the lookup that never returns.
        advance(Duration::from_secs(31)).await;
        assert!(!task.is_finished());
        conn.cancel.cancel();
        settle().await;
        assert!(!task.is_finished(), "the lookup still holds the watch");

        let handle = task.abort_handle();
        let started = tokio::time::Instant::now();
        tokio::time::timeout(Duration::from_secs(2), stop_watch(task))
            .await
            .expect("cleanup must finish inside the bound");
        assert!(
            started.elapsed() < Duration::from_millis(100),
            "an aborted watch is not waited for"
        );
        assert!(handle.is_finished(), "and the stuck lookup was dropped");
    }

    /// Other communities, and sockets that have not signed in, are never looked up.
    #[tokio::test]
    async fn only_signed_in_signal_story_sockets_are_checked() {
        let fake = Fake::default();
        fake.signed_out.store(true, Ordering::SeqCst);
        let colony = ss_conn(uuid::Uuid::from_u128(7));
        assert_eq!(write_verdict(&colony, &fake).await, WriteVerdict::Allowed);
        assert!(!colony.cancel.is_cancelled());

        let (pending, _rx) = crate::connection::tests::test_conn_with_auth(AuthState::Failed);
        assert_eq!(check_once(&pending, &fake).await, Recheck::NotApplicable);
        assert_eq!(fake.asked.load(Ordering::SeqCst), 0);
    }
}
