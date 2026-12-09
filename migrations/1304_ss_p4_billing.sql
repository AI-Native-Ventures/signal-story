-- Signal Story Phase 4, billing: every attempt to take money, the failed-payment ladder, whether a
-- website is serving, and the history of what happened to each subscription.
--
-- MONEY is whole cents in bigint, never a float, and every amount is zero or more. The schema
-- stores amounts and dates that the billing crate (ss-billing) worked out. It never recomputes
-- cycle or part-month maths in SQL, so there is one cycle definition.
--
-- ss_charges: one row per attempt. Two relays or a retry cannot make a second row for the same
--   attempt, because idempotency_key is unique (for example cycle:<business>:2026-12-25). Every
--   payment reference starts SS. The app role cannot delete a charge.
-- ss_dunning: at most one OPEN failed-payment row per business. A resolved row is history and
--   does not block the next failure.
-- ss_site_serving: whether the website is live, paused or down. A website is never deleted.
-- ss_subscription_events: append-only history (the app role can insert and read, not change).
--
-- Ids that point at other phases' tables (business, payment, website) are plain uuids with no
-- foreign key. The one link inside this phase, ss_addons.part_month_charge_id, is added at the end.
--
-- COST SHAPE (500 clients at launch, 5,000 at 10x):
--   ss_charges     one row per client per month plus retries, add-on and upgrade charges: about
--                  6,000 a month at 10x, 150k over two years. The 25th run finds an existing
--                  attempt by the unique idempotency_key (one index probe per client, no scan) and
--                  the revenue overview groups this cycle's rows on (cycle_end, kind, status).
--                  Rows still waiting for a gateway answer are a partial index.
--   ss_dunning     open rows are under 5% of clients (250 at 10x). The ladder tick is one scan of
--                  the partial index on (state, next_retry_on) over open rows.
--   ss_site_serving one row per website. Rows waiting to be applied to Cloudflare are a partial index.
--   ss_subscription_events a handful per client per year. Revenue reads one day's rows by (kind, at).

CREATE TABLE ss_charges (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id       UUID        NOT NULL,
    kind              TEXT        NOT NULL
                      CHECK (kind IN ('cycle', 'retry', 'addon_part_month', 'upgrade_part_month',
                                      'fix_now', 'buyout')),
    cycle_end         DATE        NOT NULL,
    attempt           SMALLINT    NOT NULL DEFAULT 0 CHECK (attempt >= 0),
    amount_cents      BIGINT      NOT NULL CHECK (amount_cents >= 0),
    credit_used_cents BIGINT      NOT NULL DEFAULT 0 CHECK (credit_used_cents >= 0),
    lines             JSONB       NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(lines) = 'array'),
    reference         TEXT        NOT NULL CHECK (reference ~ '^SS.+'),
    idempotency_key   TEXT        NOT NULL CHECK (length(idempotency_key) > 0),
    status            TEXT        NOT NULL DEFAULT 'pending'
                      CHECK (status IN ('pending', 'paid', 'declined', 'errored', 'simulated')),
    payment_id        UUID,
    decline_code      TEXT,
    due_on            DATE        NOT NULL,
    attempted_at      TIMESTAMPTZ,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_charges_reference_unique UNIQUE (reference),
    CONSTRAINT ss_charges_idempotency_key_unique UNIQUE (idempotency_key)
);

-- A client's charge history, newest first.
CREATE INDEX ss_charges_business_idx ON ss_charges (business_id, created_at DESC);

-- This cycle's charges, grouped by kind and status (revenue overview, run-over-run checks).
CREATE INDEX ss_charges_cycle_idx ON ss_charges (cycle_end, kind, status);

-- Attempts still waiting for a gateway answer (the reconciler reads only these).
CREATE INDEX ss_charges_unsettled_idx
    ON ss_charges (created_at)
    WHERE status IN ('pending', 'errored');

CREATE TABLE ss_dunning (
    id             UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id    UUID        NOT NULL,
    state          TEXT        NOT NULL
                   CHECK (state IN ('retrying', 'being_called', 'paused', 'taken_down')),
    failed_on      DATE        NOT NULL,
    amount_cents   BIGINT      NOT NULL CHECK (amount_cents >= 0),
    retries_done   SMALLINT    NOT NULL DEFAULT 0 CHECK (retries_done >= 0),
    next_retry_on  DATE,
    call_with      TEXT        CHECK (call_with IN ('admin', 'entrepreneur')),
    called_at      TIMESTAMPTZ,
    paused_at      TIMESTAMPTZ,
    taken_down_at  TIMESTAMPTZ,
    resolved_at    TIMESTAMPTZ,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- One open failed payment per business. A resolved row does not block a new one.
CREATE UNIQUE INDEX ss_dunning_one_open_idx
    ON ss_dunning (business_id)
    WHERE resolved_at IS NULL;

-- The ladder tick: open rows by state, the next retry first.
CREATE INDEX ss_dunning_open_idx
    ON ss_dunning (state, next_retry_on)
    WHERE resolved_at IS NULL;

CREATE TABLE ss_site_serving (
    website_id     UUID        PRIMARY KEY,
    state          TEXT        NOT NULL DEFAULT 'live' CHECK (state IN ('live', 'paused', 'down')),
    reason         TEXT,
    pending_apply  BOOLEAN     NOT NULL DEFAULT false,
    changed_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Changes not yet applied at Cloudflare: the retry reads only these.
CREATE INDEX ss_site_serving_pending_idx
    ON ss_site_serving (changed_at)
    WHERE pending_apply;

CREATE TABLE ss_subscription_events (
    id            BIGINT      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    business_id   UUID        NOT NULL,
    kind          TEXT        NOT NULL
                  CHECK (kind IN ('addon_added', 'plan_upgraded', 'plan_ended', 'cancelled', 'paid',
                                  'failed', 'paused', 'taken_down', 'restored', 'bought')),
    at            TIMESTAMPTZ NOT NULL DEFAULT now(),
    amount_cents  BIGINT      CHECK (amount_cents >= 0),
    details       JSONB       NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(details) = 'object'),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- One client's history, newest first.
CREATE INDEX ss_subscription_events_business_idx ON ss_subscription_events (business_id, at DESC);

-- One kind over a time window (upgrades and endings for the day, for Phase 5 and revenue).
CREATE INDEX ss_subscription_events_kind_idx ON ss_subscription_events (kind, at);

-- A part-month add-on charge is one of the charges above.
ALTER TABLE ss_addons
    ADD CONSTRAINT ss_addons_part_month_charge_fk
    FOREIGN KEY (part_month_charge_id) REFERENCES ss_charges (id);

-- History is never rewritten: no delete on a charge, and the events table is append-only (insert
-- and read only). This is the rule 1002 sets for tables created later. 1309 states the whole set.
REVOKE DELETE, TRUNCATE ON TABLE ss_charges FROM ss_app;
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_subscription_events FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_charges',              'Signal Story single community: every attempt to take money'),
    ('ss_dunning',              'Signal Story single community: the failed-payment ladder'),
    ('ss_site_serving',         'Signal Story single community: whether a website is serving'),
    ('ss_subscription_events',  'Signal Story single community: append-only subscription history');
