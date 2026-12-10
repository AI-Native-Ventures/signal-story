-- Signal Story Phase 5, payouts: one run per month and the lines in it.
--
-- A run is drafted (lines are built and rebuilt), approved by an admin on the pay date (frozen) and
-- later marked paid. The database holds the freeze, not only the code:
--   * the lines of a run that is not a draft cannot be inserted, changed or deleted, by any role;
--   * a run that is not a draft cannot be deleted; an approved run may only become paid, and
--     nothing else about it may change; a paid run cannot change at all.
-- Both triggers read the run row with FOR SHARE, so a line written at the same moment the run is
-- approved either lands before the approval (and is part of it) or is refused after it.
--
-- business_id on a line is a plain uuid with no foreign key. MIGRATION 1407 IS RESERVED for the
-- cross-phase foreign keys.
--
-- COST SHAPE (200 entrepreneurs at ten times the expected 20, 5,000 businesses):
--   ss_payout_runs   one row a month. Read by month (unique) or by id.
--   ss_payout_lines  per run: one commission line per (person, client) with a stream, one support
--                    line per supported client, cover lines per (person, client), adjustments:
--                    about 15,000 lines a month at 10x. Read by run in person order
--                    (ss_payout_lines_run_idx) and by person across runs. The freeze trigger is
--                    one primary key lookup of the run per line written.

CREATE TABLE ss_payout_runs (
    id            UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    -- The first day of the month the run pays for.
    month         DATE        NOT NULL UNIQUE CHECK (month = date_trunc('month', month)::date),
    pay_date      DATE        NOT NULL,
    state         TEXT        NOT NULL DEFAULT 'draft' CHECK (state IN ('draft', 'approved', 'paid')),
    total_cents   BIGINT      NOT NULL DEFAULT 0,
    bank_missing  INTEGER     NOT NULL DEFAULT 0 CHECK (bank_missing >= 0),
    drafted_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    approved_by   UUID        REFERENCES ss_admins (id),
    approved_at   TIMESTAMPTZ,
    paid_at       TIMESTAMPTZ,
    -- SHA-256 of the lines as approved, so the export can prove it matches.
    lines_hash    BYTEA       CHECK (octet_length(lines_hash) = 32),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_payout_runs_draft_is_not_approved
        CHECK (state <> 'draft' OR (approved_by IS NULL AND approved_at IS NULL AND paid_at IS NULL)),
    CONSTRAINT ss_payout_runs_approved_is_signed
        CHECK (state = 'draft' OR (approved_by IS NOT NULL AND approved_at IS NOT NULL
                                   AND lines_hash IS NOT NULL)),
    CONSTRAINT ss_payout_runs_paid_is_dated CHECK ((state = 'paid') = (paid_at IS NOT NULL))
);

CREATE TABLE ss_payout_lines (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    run_id           UUID        NOT NULL REFERENCES ss_payout_runs (id),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    kind             TEXT        NOT NULL CHECK (kind IN ('commission', 'support', 'cover', 'adjustment')),
    business_id      UUID,
    cents            BIGINT      NOT NULL,
    state            TEXT        NOT NULL DEFAULT 'ready' CHECK (state IN ('ready', 'held')),
    -- For a late line: the month it should have been paid in.
    late_for         DATE,
    -- The working: bps, base, counted items, absent days. Printed on the statement.
    basis            JSONB       NOT NULL DEFAULT '{}'::jsonb,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Only an adjustment (a refund taken back) may be negative.
    CONSTRAINT ss_payout_lines_only_adjustments_are_negative CHECK (kind = 'adjustment' OR cents >= 0)
);

CREATE INDEX ss_payout_lines_run_idx
    ON ss_payout_lines (run_id, entrepreneur_id, kind, id);

CREATE INDEX ss_payout_lines_person_idx
    ON ss_payout_lines (entrepreneur_id, run_id);

CREATE FUNCTION ss_payout_lines_freeze() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    run_state TEXT;
BEGIN
    -- The run the line belongs to (for a line moved from one run to another, both runs).
    IF TG_OP <> 'INSERT' THEN
        SELECT r.state INTO run_state FROM ss_payout_runs r WHERE r.id = OLD.run_id FOR SHARE;
        IF FOUND AND run_state <> 'draft' THEN
            RAISE EXCEPTION 'payout lines are frozen once the run is approved'
                USING ERRCODE = 'restrict_violation';
        END IF;
    END IF;
    IF TG_OP <> 'DELETE' THEN
        SELECT r.state INTO run_state FROM ss_payout_runs r WHERE r.id = NEW.run_id FOR SHARE;
        -- A line for a run that does not exist is left to the foreign key to refuse.
        IF FOUND AND run_state <> 'draft' THEN
            RAISE EXCEPTION 'payout lines are frozen once the run is approved'
                USING ERRCODE = 'restrict_violation';
        END IF;
    END IF;
    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER ss_payout_lines_freeze_rows
    BEFORE INSERT OR UPDATE OR DELETE ON ss_payout_lines
    FOR EACH ROW EXECUTE FUNCTION ss_payout_lines_freeze();

CREATE FUNCTION ss_payout_runs_freeze() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.state <> 'draft' THEN
            RAISE EXCEPTION 'an approved payout run cannot be deleted'
                USING ERRCODE = 'restrict_violation';
        END IF;
        RETURN OLD;
    END IF;
    -- UPDATE. A draft may change freely, but it must be approved before it is paid (the checks on
    -- the table still apply, including "approved needs a signer, a time and a lines hash").
    IF OLD.state = 'draft' THEN
        IF NEW.state = 'paid' THEN
            RAISE EXCEPTION 'a payout run must be approved before it is paid'
                USING ERRCODE = 'restrict_violation';
        END IF;
        RETURN NEW;
    END IF;
    -- An approved run may only become paid, and only the payment time may differ.
    IF OLD.state = 'approved'
       AND NEW.state = 'paid'
       AND NEW.id = OLD.id
       AND NEW.month = OLD.month
       AND NEW.pay_date = OLD.pay_date
       AND NEW.total_cents = OLD.total_cents
       AND NEW.bank_missing = OLD.bank_missing
       AND NEW.drafted_at = OLD.drafted_at
       AND NEW.approved_by = OLD.approved_by
       AND NEW.approved_at = OLD.approved_at
       AND NEW.lines_hash = OLD.lines_hash
       AND NEW.created_at = OLD.created_at THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'an approved payout run is frozen: it can only be marked paid'
        USING ERRCODE = 'restrict_violation';
END;
$$;

CREATE TRIGGER ss_payout_runs_freeze_rows
    BEFORE UPDATE OR DELETE ON ss_payout_runs
    FOR EACH ROW EXECUTE FUNCTION ss_payout_runs_freeze();

REVOKE TRUNCATE ON TABLE ss_payout_runs, ss_payout_lines FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_payout_runs',  'Signal Story single community: one payout run a month'),
    ('ss_payout_lines', 'Signal Story single community: the lines of a payout run, frozen once approved');
