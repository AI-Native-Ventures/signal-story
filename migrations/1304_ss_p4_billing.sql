-- Signal Story Phase 4, billing: every attempt to take money, the failed-payment ladder, whether a
-- website is serving, and the history of what happened to each subscription.
--
-- MONEY is whole cents in bigint, never a float, and every amount is zero or more. The schema
-- stores amounts and dates that the billing crate (ss-billing) worked out. It never recomputes
-- cycle or part-month maths in SQL, so there is one cycle definition.
--
-- ss_charges: one row per attempt to take money.
--   amount_cents is what the gateway is asked to take, AFTER credit. It can be 0 when credit
--   covers the whole bill. credit_used_cents is the credit taken off the bill. So the bill (the sum
--   of the lines) is amount_cents + credit_used_cents. Example: bill R500, credit R150 gives
--   amount_cents 35000 and credit_used_cents 15000. The shown "next run" and what the run charges
--   must use the same reading.
--   The money fields are fixed once the row exists (a trigger refuses to change them, for every
--   role). Only the outcome columns change: status, payment_id, decline_code, attempted_at.
--   The status can only move forward, and the same trigger enforces it, so a live charge can never
--   leave the one-live-charge index by an UPDATE (which would let a second charge in):
--     pending -> paid, declined, errored or simulated
--     errored -> paid or declined       (settled after a gateway status lookup)
--     paid, declined and simulated are final. A refund is a separate record, not a status change.
--   An update that leaves the status as it is (for example setting payment_id) is allowed.
--   The app role cannot delete a charge. Every payment reference starts SS.
--
-- DOUBLE-CHARGE GUARDS IN THE DATABASE (they do not trust a key a caller builds):
--   1. idempotency_key is unique: the same attempt cannot be written twice (two relays, a retry).
--   2. ss_charges_one_live_per_cycle_idx: for one business and one cycle (cycle_end) there is at
--      most ONE charge of kind cycle, retry or fix_now that is still alive. Alive means status
--      pending, paid, simulated or errored. A declined charge is a finished failure and does not
--      count, so a retry (or Pay now) after a declined charge is allowed, and a retry or Pay now
--      while the first is pending or paid is refused. errored counts on purpose: the gateway call
--      timed out and nobody knows yet whether the money moved, so it has to be settled (paid or
--      declined) by the reconciler before another charge is made.
--   3. ss_charges_one_retry_per_attempt_idx: retry number N of a cycle exists once, whatever came of it.
--   Add-on, upgrade and buyout charges (addon_part_month, upgrade_part_month, buyout) are outside
--   guard 2: they are separate purchases, each held once by its own idempotency_key and by the
--   link from its add-on or buyout row (one charge pays for one add-on or one buyout).
--
-- WHO MUST TAKE THE LOCK: the unique indexes refuse the second charge, but the code must not even
-- call the gateway for it. The retry code (P4-T22), the Pay now route (fix_now) and the 25th run
-- must first take a row lock, in the same transaction that creates the pending charge, on the
-- business's single open ss_dunning row (SELECT ... FROM ss_dunning WHERE business_id = $1 AND
-- resolved_at IS NULL FOR UPDATE; the partial unique index below makes that row the per-business
-- handle). Only then check for a live charge and insert the pending one. The 25th run (kind cycle)
-- has no dunning row yet: it relies on the unique index and treats 23505 as "already running".
--
-- ss_dunning: at most one OPEN failed-payment row per business. A resolved row is history and does
--   not block the next failure. A second failure while one is open (for example an add-on part
--   month declined during an open cycle failure) hits the unique index (23505): P4-T22 must treat
--   that as "already open" and add the amount to the open row, not lose it.
-- ss_site_serving: whether the website is live, paused or down. A website is never deleted.
-- ss_subscription_events: append-only history (the app role can insert and read, not change).
--
-- Ids that point at other phases' tables are plain uuids with no foreign key.
-- MIGRATION 1307 IS RESERVED for the cross-phase foreign keys (a later task owns it).
-- It must add, for this file:
--   ss_charges.business_id, ss_dunning.business_id, ss_subscription_events.business_id
--     -> ss_businesses (id)                                                              (Phase 2, 1101)
--   ss_charges.payment_id -> ss_payments (id)                                            (Phase 3)
--   ss_site_serving.website_id -> ss_websites (id)                                       (Phase 3, 1200)
-- The one link inside this phase, ss_addons.part_month_charge_id, is added at the end of this file.
--
-- COST SHAPE (500 clients at launch, 5,000 at 10x):
--   ss_charges     one row per client per month plus retries, add-on and upgrade charges: about
--                  6,000 a month at 10x, 150k over two years. The 25th run finds the clients that
--                  already have this cycle's charge with ONE set-based query:
--                  WHERE cycle_end = $1 AND kind = 'cycle', joined to the due clients. That is an
--                  index range scan on ss_charges_cycle_idx (about 5,000 rows, a fraction of a
--                  millisecond to a few milliseconds), not one probe per client and not a scan of
--                  all charge history. The unique idempotency_key lookup is for ONE attempt (a
--                  retry or a Pay now). The revenue overview groups this cycle's rows on
--                  (cycle_end, kind, status). Rows still waiting for a gateway answer are a partial index.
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

-- Guard 2: one live charge per business per cycle across cycle, retry and fix_now.
CREATE UNIQUE INDEX ss_charges_one_live_per_cycle_idx
    ON ss_charges (business_id, cycle_end)
    WHERE kind IN ('cycle', 'retry', 'fix_now')
      AND status IN ('pending', 'paid', 'simulated', 'errored');

-- Guard 3: retry number N of a cycle exists once.
CREATE UNIQUE INDEX ss_charges_one_retry_per_attempt_idx
    ON ss_charges (business_id, cycle_end, attempt)
    WHERE kind = 'retry';

-- A client's charge history, newest first.
CREATE INDEX ss_charges_business_idx ON ss_charges (business_id, created_at DESC);

-- This cycle's charges: the 25th run's "who is already charged" (cycle_end = $1 AND kind = 'cycle')
-- and the revenue overview's grouping by kind and status.
CREATE INDEX ss_charges_cycle_idx ON ss_charges (cycle_end, kind, status);

-- Attempts still waiting for a gateway answer (the reconciler reads only these).
CREATE INDEX ss_charges_unsettled_idx
    ON ss_charges (created_at)
    WHERE status IN ('pending', 'errored');

-- The money fields of a charge never change after it is written, and its status only moves along
-- the allowed steps (see the header). Both refusals use SQLSTATE 23001 (restrict_violation).
CREATE FUNCTION ss_charges_guard_update() RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF (NEW.business_id, NEW.kind, NEW.cycle_end, NEW.attempt, NEW.amount_cents,
        NEW.credit_used_cents, NEW.lines, NEW.reference, NEW.idempotency_key, NEW.due_on)
       IS DISTINCT FROM
       (OLD.business_id, OLD.kind, OLD.cycle_end, OLD.attempt, OLD.amount_cents,
        OLD.credit_used_cents, OLD.lines, OLD.reference, OLD.idempotency_key, OLD.due_on)
    THEN
        RAISE EXCEPTION 'ss_charges: the money fields of a charge cannot be changed'
            USING ERRCODE = 'restrict_violation';
    END IF;
    IF NEW.status IS DISTINCT FROM OLD.status
       AND NOT (
           (OLD.status = 'pending' AND NEW.status IN ('paid', 'declined', 'errored', 'simulated'))
        OR (OLD.status = 'errored' AND NEW.status IN ('paid', 'declined'))
       )
    THEN
        RAISE EXCEPTION 'ss_charges: a charge cannot go from % to %', OLD.status, NEW.status
            USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER ss_charges_guard_update
    BEFORE UPDATE ON ss_charges
    FOR EACH ROW EXECUTE FUNCTION ss_charges_guard_update();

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

-- One open failed payment per business. A resolved row does not block a new one. This row is also
-- the lock handle the retry, Pay now and cycle code take (see the header).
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

-- A part-month add-on charge is one of the charges above, and one charge pays for one add-on.
ALTER TABLE ss_addons
    ADD CONSTRAINT ss_addons_part_month_charge_fk
    FOREIGN KEY (part_month_charge_id) REFERENCES ss_charges (id);

CREATE UNIQUE INDEX ss_addons_part_month_charge_idx
    ON ss_addons (part_month_charge_id)
    WHERE part_month_charge_id IS NOT NULL;

-- The app role reads, inserts and changes these rows, but cannot delete or truncate them, and the
-- events table is append-only (insert and read only). This is the rule 1002 sets for tables
-- created later. 1309 states the whole set.
REVOKE DELETE, TRUNCATE ON TABLE ss_charges, ss_dunning, ss_site_serving FROM ss_app;
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_subscription_events FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_charges',              'Signal Story single community: every attempt to take money'),
    ('ss_dunning',              'Signal Story single community: the failed-payment ladder'),
    ('ss_site_serving',         'Signal Story single community: whether a website is serving'),
    ('ss_subscription_events',  'Signal Story single community: append-only subscription history');
