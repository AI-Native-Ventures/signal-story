-- Signal Story Phase 4, leaving: a client cancelling (or choosing to buy their website instead)
-- and the hand-over of a bought website.
--
-- ss_cancellations: one row per request to leave. At most one is open (status requested) per
--   business. The date it takes effect (effective_on) is worked out by the billing crate and only
--   stored here. The app role can change a row (won back, effective) but cannot delete one.
-- ss_buyouts: one row per cancellation that became a purchase (a cancellation has at most one).
--   The price is whole cents in bigint. Hand-over steps are recorded as the time each was done.
--
-- business_id and job_id point at other phases' tables, so they are plain uuids with no foreign
-- key. MIGRATION 1307 IS RESERVED for the cross-phase foreign keys (a later task owns it). It must
-- add, for this file:
--   ss_cancellations.business_id, ss_buyouts.business_id -> ss_businesses (id)         (Phase 2, 1101)
--   ss_buyouts.job_id -> ss_agent_jobs (id)                                            (Phase 2, 1103)
-- charge_id points at ss_charges (1304), and a buyout names the business of its cancellation (a
-- composite key, so the two cannot disagree). One charge pays for at most one buyout.
--
-- COST SHAPE: a few rows a month (leavers are a small share of 500 clients, 5,000 at 10x). The
-- daily pass reads cancellations that are due and not yet taken down (partial index on
-- effective_on). The Revenue Leaving list reads the newest rows (index on requested_at).
-- Open buyouts are a partial index.

CREATE TABLE ss_cancellations (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id       UUID        NOT NULL,
    option            TEXT        NOT NULL CHECK (option IN ('cancel', 'buy')),
    reason            TEXT        CHECK (reason IN ('too_expensive', 'closing', 'wants_to_own',
                                                    'found_other', 'other')),
    requested_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    effective_on      DATE        NOT NULL,
    status            TEXT        NOT NULL DEFAULT 'requested'
                      CHECK (status IN ('requested', 'won_back', 'effective', 'bought')),
    takedown_done_at  TIMESTAMPTZ,
    won_back_at       TIMESTAMPTZ,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Lets a buyout point at its cancellation AND its business together.
    CONSTRAINT ss_cancellations_id_business_unique UNIQUE (id, business_id)
);

-- One requested cancellation per business. A won back or finished one does not block a new one.
CREATE UNIQUE INDEX ss_cancellations_one_requested_idx
    ON ss_cancellations (business_id)
    WHERE status = 'requested';

-- The daily pass: cancellations that take effect, not yet taken down, soonest first.
CREATE INDEX ss_cancellations_due_idx
    ON ss_cancellations (effective_on)
    WHERE status IN ('requested', 'effective') AND takedown_done_at IS NULL;

-- Revenue Leaving: newest first. A client's own history.
CREATE INDEX ss_cancellations_requested_idx ON ss_cancellations (requested_at DESC);
CREATE INDEX ss_cancellations_business_idx ON ss_cancellations (business_id, requested_at DESC);

CREATE TABLE ss_buyouts (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id       UUID        NOT NULL,
    cancellation_id   UUID        NOT NULL,
    price_cents       BIGINT      NOT NULL CHECK (price_cents >= 0),
    charge_id         UUID        REFERENCES ss_charges (id),
    paid_at           TIMESTAMPTZ,
    address_moved_at  TIMESTAMPTZ,
    site_moved_at     TIMESTAMPTZ,
    files_sent_at     TIMESTAMPTZ,
    job_id            UUID,
    done_at           TIMESTAMPTZ,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- One purchase per cancellation: a retry cannot start a second one.
    CONSTRAINT ss_buyouts_one_per_cancellation UNIQUE (cancellation_id),
    -- The buyout belongs to the same business as its cancellation.
    CONSTRAINT ss_buyouts_cancellation_fk FOREIGN KEY (cancellation_id, business_id)
        REFERENCES ss_cancellations (id, business_id)
);

-- One charge pays for at most one buyout.
CREATE UNIQUE INDEX ss_buyouts_charge_idx ON ss_buyouts (charge_id) WHERE charge_id IS NOT NULL;

-- Hand-overs still to finish, oldest first.
CREATE INDEX ss_buyouts_open_idx ON ss_buyouts (created_at) WHERE done_at IS NULL;

-- History is never rewritten: the app role cannot delete or truncate a cancellation or a buyout
-- (they can still be changed: won back, paid, handed over).
REVOKE DELETE, TRUNCATE ON TABLE ss_cancellations, ss_buyouts FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_cancellations', 'Signal Story single community: requests to leave'),
    ('ss_buyouts',       'Signal Story single community: websites a client bought');
