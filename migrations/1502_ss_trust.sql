-- Signal Story Phase 6, earned trust: which kinds of ask can go ahead without an admin, the mode
-- each one is in, and the ledger that says whether the record earns more trust.
--
-- ss_approval_types: the 13 kinds of ask, in the Autonomy board's order. Eight can be trusted, five
--   always stay with an admin (always_admin). The key is the one `ss_p6_rules::trust` uses.
-- ss_trust: one row per trustable kind with its mode (ask, spot_check, trusted). A kind that must
--   always ask has no row at all: the composite foreign key below points at (key, always_admin)
--   with always_admin pinned to false, so the database itself refuses a trust row for an
--   always-admin kind. Seeded with the starting modes: previews spot checked, buying an address
--   trusted, everything else asks.
-- ss_trust_ledger: what happened to each approval. Append only (a row trigger refuses UPDATE and
--   DELETE, a statement trigger refuses TRUNCATE, and ss_app has neither privilege). A correction
--   is a new row with reverses_id pointing at the row it corrects. An approval is resolved once:
--   the partial unique index allows one resolving row (approved_unchanged, approved_edited,
--   auto_approved or rejected) per approval_id; later events (an edit, an undo, a complaint) are
--   new rows that point at it.
-- ss_approval_seen: the first time an admin opened an approval card. The ledger copies seen_at when
--   the approval is decided, so "time on approvals" can be worked out from the ledger alone.
--
-- ss_trust_hourly: the ledger folded by kind and UTC hour, kept by a trigger on the ledger in the
--   same transaction as every insert (see the table below). The Autonomy page reads this, not the
--   ledger.
--
-- COST SHAPE. The ledger grows by about 400 rows a day (13 kinds), 150,000 a year; ten times that is
-- 1,500,000. The Autonomy page sums ss_trust_hourly for the window (8 kinds x 720 hours = 5,760
-- rows at most, whatever the ledger holds) and reads from the ledger only the partial hours at the
-- two edges of the window and the hour in progress (an index range scan on
-- ss_trust_ledger_type_time_idx). Recording an outcome is one primary key lookup on ss_trust, one
-- on ss_approval_seen, one on the resolved-once index, one insert and one upsert of its bucket.
-- ss_approval_seen gets one row per approval card opened: primary key reads and writes only.

CREATE TABLE ss_approval_types (
    key           TEXT    PRIMARY KEY CHECK (key ~ '^[a-z_]{3,40}$'),
    label         TEXT    NOT NULL CHECK (char_length(label) BETWEEN 1 AND 120),
    always_admin  BOOLEAN NOT NULL,
    position      INTEGER NOT NULL UNIQUE CHECK (position >= 1),
    agent_slug    TEXT    CHECK (agent_slug IN ('scout', 'messenger', 'designer', 'support', 'success',
                                                'publisher', 'bookkeeper')),
    UNIQUE (key, always_admin)
);

CREATE TABLE ss_trust (
    approval_type  TEXT        PRIMARY KEY,
    always_admin   BOOLEAN     NOT NULL DEFAULT false CHECK (always_admin = false),
    mode           TEXT        NOT NULL CHECK (mode IN ('ask', 'spot_check', 'trusted')),
    since          TIMESTAMPTZ NOT NULL DEFAULT now(),
    changed_by     UUID        REFERENCES ss_admins (id),
    FOREIGN KEY (approval_type, always_admin) REFERENCES ss_approval_types (key, always_admin)
);

CREATE TABLE ss_trust_ledger (
    id             BIGINT      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    approval_type  TEXT        NOT NULL REFERENCES ss_approval_types (key),
    approval_id    UUID,
    outcome        TEXT        NOT NULL CHECK (outcome IN ('approved_unchanged', 'approved_edited', 'rejected',
                                                           'undone', 'complaint', 'auto_approved',
                                                           'spot_checked')),
    actor_kind     TEXT        NOT NULL CHECK (actor_kind IN ('person', 'agent', 'system')),
    actor_id       TEXT,
    seen_at        TIMESTAMPTZ,
    decided_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    reverses_id    BIGINT      REFERENCES ss_trust_ledger (id)
);

CREATE INDEX ss_trust_ledger_type_time_idx
    ON ss_trust_ledger (approval_type, decided_at DESC);

CREATE UNIQUE INDEX ss_trust_ledger_resolved_once_idx
    ON ss_trust_ledger (approval_id)
    WHERE approval_id IS NOT NULL AND reverses_id IS NULL
      AND outcome IN ('approved_unchanged', 'approved_edited', 'rejected', 'auto_approved');

CREATE INDEX ss_trust_ledger_reverses_idx
    ON ss_trust_ledger (reverses_id) WHERE reverses_id IS NOT NULL;

CREATE TRIGGER ss_trust_ledger_append_only_rows
    BEFORE UPDATE OR DELETE ON ss_trust_ledger
    FOR EACH ROW EXECUTE FUNCTION ss_refuse_history_change('trust ledger is append-only');
CREATE TRIGGER ss_trust_ledger_append_only_truncate
    BEFORE TRUNCATE ON ss_trust_ledger
    FOR EACH STATEMENT EXECUTE FUNCTION ss_refuse_history_change('trust ledger is append-only');

-- ss_trust_hourly: the ledger folded by kind and UTC hour, kept by an AFTER INSERT trigger on the
-- ledger so it is updated in the same transaction as every ledger row and can never miss one. The
-- Autonomy page sums these buckets for the window (kinds x 720 hours) and reads only the partial
-- hours at the edges from the ledger. It is derived data: ss_trust_hourly_rebuild() recomputes it
-- from the ledger and gives the same rows the trigger built.
-- The summary must never drift from the ledger, so only the trigger function and the rebuild
-- write it: both are SECURITY DEFINER (they run as the table owner) with a pinned search_path,
-- and the app role has SELECT only on the table (and no EXECUTE on either function).
CREATE TABLE ss_trust_hourly (
    approval_type  TEXT        NOT NULL,
    bucket         TIMESTAMPTZ NOT NULL,
    approvals      BIGINT      NOT NULL DEFAULT 0,
    auto_approved  BIGINT      NOT NULL DEFAULT 0,
    changed        BIGINT      NOT NULL DEFAULT 0,
    undone         BIGINT      NOT NULL DEFAULT 0,
    complaints     BIGINT      NOT NULL DEFAULT 0,
    seconds        NUMERIC     NOT NULL DEFAULT 0,
    PRIMARY KEY (approval_type, bucket)
);

CREATE FUNCTION ss_trust_hourly_add() RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    INSERT INTO ss_trust_hourly AS h
        (approval_type, bucket, approvals, auto_approved, changed, undone, complaints, seconds)
    VALUES (
        NEW.approval_type,
        date_trunc('hour', NEW.decided_at, 'UTC'),
        (NEW.reverses_id IS NULL
            AND NEW.outcome IN ('approved_unchanged', 'approved_edited', 'auto_approved'))::int,
        (NEW.reverses_id IS NULL AND NEW.outcome = 'auto_approved')::int,
        (NEW.outcome = 'approved_edited')::int,
        (NEW.outcome = 'undone')::int,
        (NEW.outcome = 'complaint')::int,
        CASE WHEN NEW.seen_at IS NOT NULL AND NEW.reverses_id IS NULL
                  AND NEW.outcome IN ('approved_unchanged', 'approved_edited', 'rejected')
             THEN least(600, greatest(5, extract(epoch FROM NEW.decided_at - NEW.seen_at)))
             ELSE 0 END
    )
    ON CONFLICT (approval_type, bucket) DO UPDATE SET
        approvals     = h.approvals + EXCLUDED.approvals,
        auto_approved = h.auto_approved + EXCLUDED.auto_approved,
        changed       = h.changed + EXCLUDED.changed,
        undone        = h.undone + EXCLUDED.undone,
        complaints    = h.complaints + EXCLUDED.complaints,
        seconds       = h.seconds + EXCLUDED.seconds;
    RETURN NULL;
END
$$;

CREATE TRIGGER ss_trust_ledger_hourly
    AFTER INSERT ON ss_trust_ledger
    FOR EACH ROW EXECUTE FUNCTION ss_trust_hourly_add();

-- Recompute every bucket from the ledger and return how many buckets there are. An operator repair,
-- run as the table owner: it is idempotent, and safe to run at any time and any number of times: the table lock makes an insert that is in flight finish first and
-- makes later ones wait until the new buckets are committed.
CREATE FUNCTION ss_trust_hourly_rebuild() RETURNS bigint
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    buckets bigint;
BEGIN
    LOCK TABLE ss_trust_hourly IN SHARE ROW EXCLUSIVE MODE;
    DELETE FROM ss_trust_hourly;
    INSERT INTO ss_trust_hourly
        (approval_type, bucket, approvals, auto_approved, changed, undone, complaints, seconds)
    SELECT approval_type,
           date_trunc('hour', decided_at, 'UTC'),
           count(*) FILTER (WHERE reverses_id IS NULL
               AND outcome IN ('approved_unchanged', 'approved_edited', 'auto_approved')),
           count(*) FILTER (WHERE reverses_id IS NULL AND outcome = 'auto_approved'),
           count(*) FILTER (WHERE outcome = 'approved_edited'),
           count(*) FILTER (WHERE outcome = 'undone'),
           count(*) FILTER (WHERE outcome = 'complaint'),
           coalesce(sum(least(600, greatest(5, extract(epoch FROM decided_at - seen_at))))
               FILTER (WHERE seen_at IS NOT NULL AND reverses_id IS NULL
                   AND outcome IN ('approved_unchanged', 'approved_edited', 'rejected')), 0)
      FROM ss_trust_ledger
     GROUP BY approval_type, date_trunc('hour', decided_at, 'UTC');
    GET DIAGNOSTICS buckets = ROW_COUNT;
    RETURN buckets;
END
$$;

CREATE TABLE ss_approval_seen (
    approval_id  UUID        PRIMARY KEY,
    seen_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    seen_by      UUID        REFERENCES ss_admins (id)
);

INSERT INTO ss_approval_types (key, label, always_admin, position, agent_slug) VALUES
    ('daily_list_send',           'Sending the daily list of offers',                         false,  1, 'messenger'),
    ('preview_send',              'Sending a preview to an owner',                            false,  2, 'designer'),
    ('posts_schedule',            'Scheduling a week of posts',                               false,  3, 'publisher'),
    ('review_reply',              'Answering a Google review',                                false,  4, 'success'),
    ('small_change',              'Small changes a client asked for',                         false,  5, 'designer'),
    ('address_buy',               'Buying a website address',                                 false,  6, 'designer'),
    ('refund_small',              'Refunds under R500',                                       false,  7, 'bookkeeper'),
    ('entrepreneur_accept',       'Accepting an entrepreneur with a strong voice note',       false,  8, 'support'),
    ('payout_run',                'The monthly payout run',                                   true,   9, 'bookkeeper'),
    ('refund_large',              'Refunds over R500',                                        true,  10, 'bookkeeper'),
    ('price_commission_change',   'Prices, commission and billing rules',                     true,  11, NULL),
    ('remove_person',             'Removing an entrepreneur or a client',                     true,  12, NULL),
    ('agent_instructions_budget', 'An agent''s instructions and budget',                      true,  13, NULL);

INSERT INTO ss_trust (approval_type, mode) VALUES
    ('daily_list_send',     'ask'),
    ('preview_send',        'spot_check'),
    ('posts_schedule',      'ask'),
    ('review_reply',        'ask'),
    ('small_change',        'ask'),
    ('address_buy',         'trusted'),
    ('refund_small',        'ask'),
    ('entrepreneur_accept', 'ask');

-- The ledger is history: the app role reads and inserts, never changes or removes.
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_trust_ledger FROM ss_app;
GRANT SELECT, INSERT ON TABLE ss_trust_ledger TO ss_app;
-- The seeded kinds are fixed: the app role changes modes in ss_trust but cannot delete or truncate.
REVOKE DELETE, TRUNCATE ON TABLE ss_approval_types, ss_trust FROM ss_app;
REVOKE UPDATE ON TABLE ss_approval_types FROM ss_app;
-- The summary is written only by its trigger and the rebuild (SECURITY DEFINER, run as the owner):
-- the app role reads it and nothing else, and cannot call either function.
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE ss_trust_hourly FROM ss_app;
REVOKE EXECUTE ON FUNCTION ss_trust_hourly_add(), ss_trust_hourly_rebuild() FROM PUBLIC;
REVOKE DELETE, TRUNCATE ON TABLE ss_approval_seen FROM ss_app;
REVOKE UPDATE ON TABLE ss_approval_seen FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_approval_types',  'Signal Story single community: the 13 kinds of ask and which can be trusted'),
    ('ss_trust',           'Signal Story single community: how much each trustable kind of ask comes to an admin'),
    ('ss_trust_ledger',    'Signal Story single community: append-only record of how each approval went'),
    ('ss_approval_seen',   'Signal Story single community: when an admin first opened an approval'),
    ('ss_trust_hourly',    'Signal Story single community: the trust ledger folded by kind and hour');
