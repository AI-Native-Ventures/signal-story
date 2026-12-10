-- Signal Story Phase 5, support, absence and cover.
--
-- ss_support_assignments: who looks after a client (primary) and who covers while that person is
-- away (cover). At most one open primary and one open cover per business (partial unique
-- indexes). entrepreneur_id null means Success, the agent, looks after the client.
--
-- ss_absence_events: an append-only ledger of breaks, pauses, returns and leaving. Absent days in
-- a month are worked out from these rows by the pure engine, never stored.
--
-- ss_cover_days: an append-only ledger of the days a person covered a client for someone away,
-- one row per (day, business, cover) with evidence. Like step credits, a correction is a reversing
-- row, a row is LIVE when nothing reverses it, and there is at most one live row per
-- (day, business, cover): a trigger takes an advisory lock on that key, so two inserts at the same
-- moment are served one after the other and the second fails; after a reversing row a new row is
-- accepted.
--
-- The ledger guard (ss_ledger_refuse_change) is created in 1402.
--
-- business_id is a plain uuid with no foreign key. MIGRATION 1407 IS RESERVED for the cross-phase
-- foreign keys.
--
-- COST SHAPE (5,000 businesses, 200 entrepreneurs at ten times the expected size):
--   ss_support_assignments  one open primary per supported client (at most 5 per person: 1,000
--                           open rows) plus history. Read by business (the unique partial
--                           indexes) and by person (ss_support_assignments_person_idx).
--   ss_absence_events       a few per person per year: under 5,000 rows. Read by person in date order.
--   ss_cover_days           at most one row per cover person, client and day: a month of cover for
--                           200 people and 5 clients is about 30,000 rows at 10x. The insert
--                           trigger reads one (day, business, cover) key through
--                           ss_cover_days_live_idx. A month's cover for one person is a range
--                           read on ss_cover_days_cover_idx.

CREATE TABLE ss_support_assignments (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id      UUID        NOT NULL,
    entrepreneur_id  UUID        REFERENCES ss_entrepreneurs (id),
    kind             TEXT        NOT NULL DEFAULT 'primary' CHECK (kind IN ('primary', 'cover')),
    covers_for       UUID        REFERENCES ss_entrepreneurs (id),
    from_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    to_at            TIMESTAMPTZ,
    reason           TEXT,
    created_by       UUID,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- A cover row says whom it covers for; a primary row does not.
    CONSTRAINT ss_support_assignments_cover_names_who CHECK ((kind = 'cover') = (covers_for IS NOT NULL)),
    CONSTRAINT ss_support_assignments_ends_after_it_starts CHECK (to_at IS NULL OR to_at >= from_at)
);

CREATE UNIQUE INDEX ss_support_assignments_one_open_primary
    ON ss_support_assignments (business_id)
    WHERE to_at IS NULL AND kind = 'primary';

CREATE UNIQUE INDEX ss_support_assignments_one_open_cover
    ON ss_support_assignments (business_id)
    WHERE to_at IS NULL AND kind = 'cover';

-- The clients a person looks after, or covers, right now.
CREATE INDEX ss_support_assignments_person_idx
    ON ss_support_assignments (entrepreneur_id, kind, business_id)
    WHERE to_at IS NULL AND entrepreneur_id IS NOT NULL;

-- Who is being covered for (a person coming back closes these).
CREATE INDEX ss_support_assignments_covers_for_idx
    ON ss_support_assignments (covers_for)
    WHERE to_at IS NULL AND covers_for IS NOT NULL;

-- A business's support history.
CREATE INDEX ss_support_assignments_history_idx
    ON ss_support_assignments (business_id, from_at DESC, id DESC);

CREATE TABLE ss_absence_events (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    kind             TEXT        NOT NULL CHECK (kind IN ('break_start', 'pause_start', 'resume', 'left')),
    -- The Johannesburg day it counts from.
    at               DATE        NOT NULL,
    -- For a break: the first day back. Null means "until I say".
    until            DATE,
    evidence         JSONB       NOT NULL DEFAULT '{}'::jsonb,
    created_by       UUID,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_absence_events_until_is_after_start CHECK (until IS NULL OR until > at)
);

CREATE INDEX ss_absence_events_person_idx
    ON ss_absence_events (entrepreneur_id, at, id);

CREATE TRIGGER ss_absence_events_append_only_rows
    BEFORE UPDATE OR DELETE ON ss_absence_events
    FOR EACH ROW EXECUTE FUNCTION ss_ledger_refuse_change();
CREATE TRIGGER ss_absence_events_append_only_truncate
    BEFORE TRUNCATE ON ss_absence_events
    FOR EACH STATEMENT EXECUTE FUNCTION ss_ledger_refuse_change();

CREATE TABLE ss_cover_days (
    id                            UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    day                           DATE        NOT NULL,
    business_id                   UUID        NOT NULL,
    cover_entrepreneur_id         UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    covers_for_entrepreneur_id    UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    kind                          TEXT        NOT NULL CHECK (kind IN ('call', 'change', 'question')),
    -- The call attempt, change or chat message that is the evidence.
    evidence_ref                  UUID        NOT NULL,
    reverses_id                   UUID        REFERENCES ss_cover_days (id),
    created_at                    TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_cover_days_nobody_covers_themselves
        CHECK (cover_entrepreneur_id <> covers_for_entrepreneur_id)
);

-- The rows of one (day, business, cover) key, which the one-live-row check reads.
CREATE INDEX ss_cover_days_live_idx
    ON ss_cover_days (day, business_id, cover_entrepreneur_id)
    WHERE reverses_id IS NULL;

-- A row is reversed at most once.
CREATE UNIQUE INDEX ss_cover_days_reverses_once
    ON ss_cover_days (reverses_id)
    WHERE reverses_id IS NOT NULL;

-- A month of cover for one person (what they earn) and a month covered for one person (what is
-- taken from them).
CREATE INDEX ss_cover_days_cover_idx
    ON ss_cover_days (cover_entrepreneur_id, day);
CREATE INDEX ss_cover_days_covers_for_idx
    ON ss_cover_days (covers_for_entrepreneur_id, day);

CREATE FUNCTION ss_cover_days_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    target RECORD;
BEGIN
    PERFORM pg_advisory_xact_lock(hashtextextended(
        'ss_cover_days:' || NEW.day::text || ':' || NEW.business_id::text || ':'
            || NEW.cover_entrepreneur_id::text, 0));

    IF NEW.reverses_id IS NULL THEN
        IF EXISTS (
            SELECT 1
              FROM ss_cover_days c
             WHERE c.day = NEW.day
               AND c.business_id = NEW.business_id
               AND c.cover_entrepreneur_id = NEW.cover_entrepreneur_id
               AND c.reverses_id IS NULL
               AND NOT EXISTS (SELECT 1 FROM ss_cover_days r WHERE r.reverses_id = c.id)
        ) THEN
            RAISE EXCEPTION 'a live cover day already exists for this day, business and person'
                USING ERRCODE = 'unique_violation',
                      CONSTRAINT = 'ss_cover_days_one_live_per_day_business_cover';
        END IF;
    ELSE
        SELECT c.day, c.business_id, c.cover_entrepreneur_id, c.reverses_id INTO target
          FROM ss_cover_days c
         WHERE c.id = NEW.reverses_id;
        IF NOT FOUND
           OR target.reverses_id IS NOT NULL
           OR target.day <> NEW.day
           OR target.business_id <> NEW.business_id
           OR target.cover_entrepreneur_id <> NEW.cover_entrepreneur_id THEN
            RAISE EXCEPTION 'a reversal must point at a cover day of the same day, business and person'
                USING ERRCODE = 'check_violation',
                      CONSTRAINT = 'ss_cover_days_reversal_matches_row';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER ss_cover_days_check_insert
    BEFORE INSERT ON ss_cover_days
    FOR EACH ROW EXECUTE FUNCTION ss_cover_days_check();
CREATE TRIGGER ss_cover_days_append_only_rows
    BEFORE UPDATE OR DELETE ON ss_cover_days
    FOR EACH ROW EXECUTE FUNCTION ss_ledger_refuse_change();
CREATE TRIGGER ss_cover_days_append_only_truncate
    BEFORE TRUNCATE ON ss_cover_days
    FOR EACH STATEMENT EXECUTE FUNCTION ss_ledger_refuse_change();

REVOKE DELETE, TRUNCATE ON TABLE ss_support_assignments FROM ss_app;
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_absence_events, ss_cover_days FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_support_assignments', 'Signal Story single community: who looks after and who covers each client'),
    ('ss_absence_events',      'Signal Story single community: append-only breaks, pauses, returns and leavers'),
    ('ss_cover_days',          'Signal Story single community: append-only days one person covered for another');
