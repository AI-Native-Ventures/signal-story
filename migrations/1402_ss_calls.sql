-- Signal Story Phase 5, calls: the call list, every attempt at a call, and the owner's one tap on
-- "Was that call helpful?".
--
-- This file also creates the ledger guard used by four tables (ss_call_attempts here,
-- ss_step_credits in 1403, ss_absence_events and ss_cover_days in 1404): ss_ledger_refuse_change.
-- A ledger row is never edited or removed, by anyone: the row triggers refuse UPDATE and DELETE and
-- the statement trigger refuses TRUNCATE, for every role including the table owner, with the text
-- "ss ledger is append-only". A correction is a new row (a reversing row), never an edit. The app
-- role also has no UPDATE, DELETE or TRUNCATE privilege on them (REVOKE below). A superuser can
-- still disable a trigger, and the privilege check is the second wall for the relay's own role.
--
-- business_id is a plain uuid with no foreign key. MIGRATION 1407 IS RESERVED for the cross-phase
-- foreign keys (a later task adds them NOT VALID and validates them).
--
-- COST SHAPE (5,000 businesses, 200 entrepreneurs, 50,000 attempts at ten times the expected size):
--   ss_calls          one row per call ever made: at most one open call per business (the
--                     partial unique index), so about 5,000 open rows plus history. Read by:
--                     business (open call, unique partial index), a person's calls by tab
--                     (ss_calls_person_idx, keyset on id), the unassigned queue
--                     (ss_calls_waiting_idx), call-backs due (ss_calls_call_back_idx).
--   ss_call_attempts  up to 3 per call: 50,000 rows at 10x. Read by call (unique call_id, try_no)
--                     and by person newest first (ss_call_attempts_person_idx). Insert-only.
--   ss_call_helpful   one row per attempt that asked the owner, read by token hash (unique).

CREATE FUNCTION ss_ledger_refuse_change() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    RAISE EXCEPTION 'ss ledger is append-only'
        USING ERRCODE = 'restrict_violation',
              DETAIL = format('%s on %s was refused', TG_OP, TG_TABLE_NAME);
END;
$$;

CREATE TABLE ss_calls (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id       UUID        NOT NULL,
    reason            TEXT        NOT NULL
                      CHECK (reason IN ('offer_ignored', 'preview_unopened', 'preview_unpaid',
                                        'asked_for_person', 'self_added')),
    entrepreneur_id   UUID        REFERENCES ss_entrepreneurs (id),
    state             TEXT        NOT NULL DEFAULT 'waiting_unassigned'
                      CHECK (state IN ('waiting_unassigned', 'to_call', 'call_back', 'done', 'left_list')),
    tries_used        INTEGER     NOT NULL DEFAULT 0 CHECK (tries_used >= 0),
    call_back_at      TIMESTAMPTZ,
    is_trial          BOOLEAN     NOT NULL DEFAULT false,
    trial_no          INTEGER     CHECK (trial_no >= 1),
    assigned_at       TIMESTAMPTZ,
    closed_at         TIMESTAMPTZ,
    close_reason      TEXT,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- A call nobody has taken has no person; a closed call has a close time and an open one has none.
    CONSTRAINT ss_calls_unassigned_has_no_person
        CHECK (state <> 'waiting_unassigned' OR entrepreneur_id IS NULL),
    CONSTRAINT ss_calls_closed_matches_state
        CHECK ((closed_at IS NOT NULL) = (state IN ('done', 'left_list'))),
    CONSTRAINT ss_calls_trial_number_is_for_trials
        CHECK (trial_no IS NULL OR is_trial)
);

-- One open call per business, however many sweeps run or relay machines there are.
CREATE UNIQUE INDEX ss_calls_one_open_per_business
    ON ss_calls (business_id)
    WHERE state IN ('waiting_unassigned', 'to_call', 'call_back');

-- A person's calls by tab, newest first, keyset paged.
CREATE INDEX ss_calls_person_idx
    ON ss_calls (entrepreneur_id, state, created_at DESC, id DESC)
    WHERE entrepreneur_id IS NOT NULL;

-- Calls nobody has taken yet, oldest first (the share-out reads these).
CREATE INDEX ss_calls_waiting_idx
    ON ss_calls (created_at, id)
    WHERE state = 'waiting_unassigned';

-- Call-backs that have come due.
CREATE INDEX ss_calls_call_back_idx
    ON ss_calls (call_back_at)
    WHERE state = 'call_back';

-- A business's history of calls, newest first.
CREATE INDEX ss_calls_business_idx
    ON ss_calls (business_id, created_at DESC, id DESC);

CREATE TABLE ss_call_attempts (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    call_id           UUID        NOT NULL REFERENCES ss_calls (id),
    business_id       UUID        NOT NULL,
    entrepreneur_id   UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    try_no            INTEGER     NOT NULL CHECK (try_no >= 1),
    result            TEXT        NOT NULL
                      CHECK (result IN ('will_pay', 'wants_change', 'call_back', 'no_answer',
                                        'not_interested')),
    note              TEXT,
    call_started_at   TIMESTAMPTZ,
    recorded_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    call_back_at      TIMESTAMPTZ,
    link_sent_at      TIMESTAMPTZ,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_call_attempts_try_unique UNIQUE (call_id, try_no)
);

CREATE INDEX ss_call_attempts_person_idx
    ON ss_call_attempts (entrepreneur_id, recorded_at DESC, id DESC);

CREATE INDEX ss_call_attempts_business_idx
    ON ss_call_attempts (business_id, recorded_at DESC, id DESC);

CREATE TRIGGER ss_call_attempts_append_only_rows
    BEFORE UPDATE OR DELETE ON ss_call_attempts
    FOR EACH ROW EXECUTE FUNCTION ss_ledger_refuse_change();
CREATE TRIGGER ss_call_attempts_append_only_truncate
    BEFORE TRUNCATE ON ss_call_attempts
    FOR EACH STATEMENT EXECUTE FUNCTION ss_ledger_refuse_change();

CREATE TABLE ss_call_helpful (
    attempt_id   UUID        PRIMARY KEY REFERENCES ss_call_attempts (id),
    -- SHA-256 of the 128 bit token in the owner's one tap link. The token is never stored.
    token_hash   BYTEA       NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    helpful      BOOLEAN,
    tapped_at    TIMESTAMPTZ,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_call_helpful_tap_is_dated CHECK ((helpful IS NULL) = (tapped_at IS NULL))
);

REVOKE DELETE, TRUNCATE ON TABLE ss_calls, ss_call_helpful FROM ss_app;
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_call_attempts FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_calls',         'Signal Story single community: the call list'),
    ('ss_call_attempts', 'Signal Story single community: append-only record of every call attempt'),
    ('ss_call_helpful',  'Signal Story single community: the owner''s one tap on a call');
