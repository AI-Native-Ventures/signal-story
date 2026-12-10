-- Signal Story Phase 3, the notices ledger: every WhatsApp notice Signal Story means to send, is
-- holding back, skipped or sent, one row each. A notice is never dropped quietly: a skip, a wait
-- and a failure are rows with a reason, and the Messages screen reads its "WhatsApp notice sent.
-- Opened after 4 minutes." lines from them.
--
-- person_key is the number the notice goes to, as the digits of the WhatsApp id (27825550142), the
-- same spelling ss_stop_list.wa_id uses. business_id has no foreign key: it is a plain uuid until
-- the Phase 3 foreign key migration (1290) adds it. It is empty for a notice that is about no
-- business (an entrepreneur's notice).
--
-- (person_key, kind, supersede_key) is the subject of a notice: enqueueing the same subject twice
-- is one row, so a replayed webhook or a retried job cannot send a person the same notice twice.
-- kind is the template name without its ss_ prefix (preview_ready, new_message, receipt,
-- website_live); the Rust list of kinds is the gate, so a later phase adds a kind with no migration.
--
-- state: pending and deferred are both "not sent yet" (deferred says why in defer_reason);
-- sending is a row a scheduler tick has claimed; sent, skipped and failed are final. A sending row
-- is never sent a second time by the scheduler: if the relay dies mid-tick the row is marked failed
-- (interrupted) after ten minutes and shown, because a duplicate WhatsApp message to an owner is
-- worse than one a person can see and resend.
--
-- link_token_hash is the sha256 of the token in the link https://{portal}/n/{token} that the
-- notice carries. The token itself is never stored. The page at that link opens nothing: only the
-- app's own POST sets opened_at, so a link preview or a scanner never counts as an open.
--
-- COST SHAPE (launch is 5,000 clients; checked at 10 times that, 50,000 notices, and at 500
-- notices due at once):
--   one tick       three statements however many notices are due: claim the due rows (a range
--                  scan of ss_notices_due_idx for the notices the facts source never missed, then
--                  a scan of ss_notices_missed_idx for the few it did, each stopping at the
--                  limit and neither sorting the due rows, then one update of those rows), read the last two days of history for every person in that batch (one
--                  ss_notices_person_sent_idx probe per person, no per-notice query), and write
--                  every outcome with one update from unnest().
--   enqueue        one insert that probes the unique key.
--   open           one probe of ss_notices_token_idx and one update by primary key.
--   a business's   keyset on (business_id, created_at, id) over ss_notices_business_idx.
--   Messages lines

CREATE TABLE ss_notices (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    person_key       TEXT        NOT NULL CHECK (person_key ~ '^[0-9]{6,15}$'),
    business_id      UUID,
    kind             TEXT        NOT NULL CHECK (char_length(kind) BETWEEN 1 AND 64),
    vars             JSONB       NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(vars) = 'array'),
    supersede_key    TEXT        NOT NULL CHECK (char_length(supersede_key) BETWEEN 1 AND 200),
    state            TEXT        NOT NULL DEFAULT 'pending'
                     CHECK (state IN ('pending', 'deferred', 'sending', 'sent', 'skipped', 'failed')),
    send_after       TIMESTAMPTZ NOT NULL,
    attempts         INTEGER     NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    claimed_at       TIMESTAMPTZ,
    sent_at          TIMESTAMPTZ,
    opened_at        TIMESTAMPTZ,
    skip_reason      TEXT        CHECK (char_length(skip_reason) BETWEEN 1 AND 64),
    defer_reason     TEXT        CHECK (char_length(defer_reason) BETWEEN 1 AND 64),
    last_error       TEXT        CHECK (char_length(last_error) <= 500),
    link_token_hash  BYTEA       CHECK (octet_length(link_token_hash) = 32),
    provider_ref     TEXT        CHECK (char_length(provider_ref) <= 200),
    indexed_at       TIMESTAMPTZ,
    -- Times the Messages thread could not be told about this sent notice; at 10 it is left alone.
    -- Each miss waits twice as long as the last (next_index_at), so the ten tries span 8 hours.
    index_attempts   INTEGER     NOT NULL DEFAULT 0 CHECK (index_attempts >= 0),
    next_index_at    TIMESTAMPTZ,
    -- Times the facts source had no answer for this notice (or none at all); at 20 it fails
    -- visibly as facts_unavailable. The claim takes the fewest misses first.
    facts_misses     INTEGER     NOT NULL DEFAULT 0 CHECK (facts_misses >= 0),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- A skipped or failed notice says why, and nothing else carries a skip reason.
    CONSTRAINT ss_notices_skip_has_reason
        CHECK ((state IN ('skipped', 'failed')) = (skip_reason IS NOT NULL)),
    -- A notice has a sent time exactly when it was sent.
    CONSTRAINT ss_notices_sent_is_dated CHECK ((state = 'sent') = (sent_at IS NOT NULL))
);

-- One notice per person, kind and subject: enqueueing again finds this row.
CREATE UNIQUE INDEX ss_notices_subject_idx ON ss_notices (person_key, kind, supersede_key);
-- What the scheduler claims: not sent yet, soonest first. The facts source has never missed these.
CREATE INDEX ss_notices_due_idx ON ss_notices (send_after, id)
    WHERE state IN ('pending', 'deferred') AND facts_misses = 0;
-- The notices the facts source missed at least once, fewest misses first, then soonest. A small set
-- (the rows of an outage and the odd poison notice), claimed after the others; the claim reads it
-- in index order, so a large backlog is never sorted.
CREATE INDEX ss_notices_missed_idx ON ss_notices (facts_misses, send_after, id)
    WHERE state IN ('pending', 'deferred') AND facts_misses > 0;
-- A tick's history: what each person was sent in the last two days.
CREATE INDEX ss_notices_person_sent_idx ON ss_notices (person_key, sent_at DESC) WHERE state = 'sent';
-- The open link.
CREATE UNIQUE INDEX ss_notices_token_idx ON ss_notices (link_token_hash) WHERE link_token_hash IS NOT NULL;
-- Rows a crashed tick left claimed.
CREATE INDEX ss_notices_sending_idx ON ss_notices (claimed_at) WHERE state = 'sending';
-- Sent notices the Messages thread has not been told about yet.
CREATE INDEX ss_notices_unindexed_idx ON ss_notices (index_attempts, sent_at, id)
    WHERE state = 'sent' AND indexed_at IS NULL AND index_attempts < 10;
-- One business's notice lines, newest first, keyset.
CREATE INDEX ss_notices_business_idx
    ON ss_notices (business_id, created_at DESC, id DESC) WHERE business_id IS NOT NULL;

-- The ledger keeps every notice: the relay updates a row as it moves on and never deletes one.
REVOKE DELETE, TRUNCATE ON TABLE ss_notices FROM ss_app;

-- How many scheduler ticks in a row the facts source failed as a whole. One row, written only by the
-- tick that holds the notices advisory lock, so every relay machine counts toward the same run and
-- any machine's good tick ends it. The third failed tick raises one ss_alerts row; a good tick
-- (the facts source answered for notices that were due) resets the count and clears the alert.
CREATE TABLE ss_notice_facts_health (
    id            BOOLEAN     PRIMARY KEY DEFAULT true CHECK (id),
    failed_ticks  INTEGER     NOT NULL DEFAULT 0 CHECK (failed_ticks >= 0),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

REVOKE DELETE, TRUNCATE ON TABLE ss_notice_facts_health FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_notices', 'Signal Story single community: every WhatsApp notice, its state, why it was held back or skipped, and when it was opened'),
    ('ss_notice_facts_health', 'Signal Story single community: how many scheduler ticks in a row the facts source failed');
