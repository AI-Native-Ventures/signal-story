-- Signal Story Phase 5, who looks after a business and who is credited with each step.
--
-- ss_business_entrepreneur: the history of which entrepreneur owns a business. One open row
-- (to_at IS NULL) per business. A takeover closes the open row and opens another, so history is
-- never lost.
--
-- ss_step_credits: an append-only ledger. A credit says "this person brought the business in
-- (brought_in), got the yes (got_yes) or got the first payment (got_payment)", with evidence. A
-- credit is never edited or removed: a correction is a reversing row (reverses_id points at the
-- credit it undoes). A credit is LIVE when no row reverses it. There is at most one live credit per
-- (business, step). The database enforces it: a trigger takes an advisory lock by business, so two
-- inserts at the same moment are served one after the other and the second one fails, and after a
-- reversing row a new credit is accepted. entrepreneur_id null means Signal Story itself holds the
-- step (nobody earns it).
--
-- The ledger guard (ss_ledger_refuse_change) is created in 1402.
--
-- business_id is a plain uuid with no foreign key. MIGRATION 1407 IS RESERVED for the cross-phase
-- foreign keys.
--
-- COST SHAPE (5,000 businesses, 3 steps each at ten times the expected size: at most 15,000 live
-- credits and a few thousand reversing rows):
--   ss_step_credits  the insert trigger takes one advisory lock and reads the live credits of one
--                    (business, step) through ss_step_credits_live_idx (at most a few rows, each
--                    checked for a reversal through the unique reverses_id index): about six
--                    index probes, whatever the size of the table.
--   ss_business_entrepreneur  one open row per business (unique partial index) and the closed
--                    history. Read by business and by entrepreneur (his clients).
--   ss_commission_queries  a few per person per month; read by state and by person.

CREATE TABLE ss_business_entrepreneur (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id      UUID        NOT NULL,
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    from_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    to_at            TIMESTAMPTZ,
    via              TEXT        NOT NULL CHECK (via IN ('link', 'added', 'call', 'admin')),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_business_entrepreneur_ends_after_it_starts CHECK (to_at IS NULL OR to_at >= from_at)
);

-- One entrepreneur per business at a time.
CREATE UNIQUE INDEX ss_business_entrepreneur_one_open
    ON ss_business_entrepreneur (business_id)
    WHERE to_at IS NULL;

-- A person's clients right now.
CREATE INDEX ss_business_entrepreneur_person_idx
    ON ss_business_entrepreneur (entrepreneur_id, business_id)
    WHERE to_at IS NULL;

-- A business's ownership history.
CREATE INDEX ss_business_entrepreneur_history_idx
    ON ss_business_entrepreneur (business_id, from_at DESC, id DESC);

CREATE TABLE ss_step_credits (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id      UUID        NOT NULL,
    step             TEXT        NOT NULL CHECK (step IN ('brought_in', 'got_yes', 'got_payment')),
    entrepreneur_id  UUID        REFERENCES ss_entrepreneurs (id),
    -- What proves it: never empty. A credit with nothing behind it is refused.
    evidence         JSONB       NOT NULL
                     CHECK (jsonb_typeof(evidence) = 'object' AND evidence <> '{}'::jsonb),
    reverses_id      UUID        REFERENCES ss_step_credits (id),
    reason           TEXT,
    created_by       UUID,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- A reversing row says why.
    CONSTRAINT ss_step_credits_reversal_has_reason CHECK (reverses_id IS NULL OR reason IS NOT NULL)
);

-- The credits of one (business, step), which the one-live-credit check and the commission facts read.
CREATE INDEX ss_step_credits_live_idx
    ON ss_step_credits (business_id, step)
    WHERE reverses_id IS NULL;

-- A credit is reversed at most once.
CREATE UNIQUE INDEX ss_step_credits_reverses_once
    ON ss_step_credits (reverses_id)
    WHERE reverses_id IS NOT NULL;

-- What a person holds (the earnings and People views).
CREATE INDEX ss_step_credits_person_idx
    ON ss_step_credits (entrepreneur_id, created_at DESC, id DESC)
    WHERE entrepreneur_id IS NOT NULL AND reverses_id IS NULL;

CREATE FUNCTION ss_step_credits_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    target RECORD;
BEGIN
    -- Serve inserts for one business one after the other, so two at the same moment cannot both
    -- see "no live credit" and both insert. The lock is released when the transaction ends.
    PERFORM pg_advisory_xact_lock(hashtextextended('ss_step_credits:' || NEW.business_id::text, 0));

    IF NEW.reverses_id IS NULL THEN
        IF EXISTS (
            SELECT 1
              FROM ss_step_credits c
             WHERE c.business_id = NEW.business_id
               AND c.step = NEW.step
               AND c.reverses_id IS NULL
               AND NOT EXISTS (SELECT 1 FROM ss_step_credits r WHERE r.reverses_id = c.id)
        ) THEN
            RAISE EXCEPTION 'a live step credit already exists for this business and step'
                USING ERRCODE = 'unique_violation',
                      CONSTRAINT = 'ss_step_credits_one_live_per_business_step';
        END IF;
    ELSE
        SELECT c.business_id, c.step, c.reverses_id INTO target
          FROM ss_step_credits c
         WHERE c.id = NEW.reverses_id;
        IF NOT FOUND
           OR target.reverses_id IS NOT NULL
           OR target.business_id <> NEW.business_id
           OR target.step <> NEW.step THEN
            RAISE EXCEPTION 'a reversal must point at a credit of the same business and step'
                USING ERRCODE = 'check_violation',
                      CONSTRAINT = 'ss_step_credits_reversal_matches_credit';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER ss_step_credits_check_insert
    BEFORE INSERT ON ss_step_credits
    FOR EACH ROW EXECUTE FUNCTION ss_step_credits_check();
CREATE TRIGGER ss_step_credits_append_only_rows
    BEFORE UPDATE OR DELETE ON ss_step_credits
    FOR EACH ROW EXECUTE FUNCTION ss_ledger_refuse_change();
CREATE TRIGGER ss_step_credits_append_only_truncate
    BEFORE TRUNCATE ON ss_step_credits
    FOR EACH STATEMENT EXECUTE FUNCTION ss_ledger_refuse_change();

CREATE TABLE ss_commission_queries (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    business_id      UUID        NOT NULL,
    step             TEXT        NOT NULL CHECK (step IN ('brought_in', 'got_yes', 'got_payment')),
    text             TEXT        NOT NULL,
    state            TEXT        NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'granted', 'kept', 'asked')),
    answer           TEXT,
    decided_by       UUID        REFERENCES ss_admins (id),
    decided_at       TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- What an admin still has to decide, oldest first.
CREATE INDEX ss_commission_queries_undecided_idx
    ON ss_commission_queries (created_at, id)
    WHERE state IN ('open', 'asked');

CREATE INDEX ss_commission_queries_person_idx
    ON ss_commission_queries (entrepreneur_id, created_at DESC, id DESC);

CREATE INDEX ss_commission_queries_business_idx
    ON ss_commission_queries (business_id, created_at DESC);

REVOKE DELETE, TRUNCATE ON TABLE ss_business_entrepreneur, ss_commission_queries FROM ss_app;
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_step_credits FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_business_entrepreneur', 'Signal Story single community: which entrepreneur owns which business, with history'),
    ('ss_step_credits',          'Signal Story single community: append-only commission step credits'),
    ('ss_commission_queries',    'Signal Story single community: an entrepreneur asks about a step credit');
