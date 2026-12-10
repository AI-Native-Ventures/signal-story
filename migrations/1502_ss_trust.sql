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
-- COST SHAPE. The ledger grows by about 400 rows a day (13 kinds), 150,000 a year; ten times that is
-- 1,500,000. The Autonomy page folds the last 30 days (about 12,000 rows, 120,000 at ten times) in
-- one grouped query that reads only ss_trust_ledger_type_time_idx (approval_type, decided_at DESC),
-- never the whole table. Recording an outcome is one primary key lookup on ss_trust, one on
-- ss_approval_seen, one on the resolved-once index and one insert. ss_approval_seen gets one row per
-- approval card opened: primary key reads and writes only.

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
REVOKE DELETE, TRUNCATE ON TABLE ss_approval_seen FROM ss_app;
REVOKE UPDATE ON TABLE ss_approval_seen FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_approval_types',  'Signal Story single community: the 13 kinds of ask and which can be trusted'),
    ('ss_trust',           'Signal Story single community: how much each trustable kind of ask comes to an admin'),
    ('ss_trust_ledger',    'Signal Story single community: append-only record of how each approval went'),
    ('ss_approval_seen',   'Signal Story single community: when an admin first opened an approval');
