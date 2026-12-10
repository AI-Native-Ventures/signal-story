-- Signal Story Phase 2, P2-T20: what the pipeline board reads to answer "how many entered this
-- column, how many moved on" without walking every stage event.
--
-- MEANING (ruling R148). The plan's move-on percent counts businesses: of those that entered a
-- stage, the share that entered the next one (buzz_core::ss::stage::move_on_percent). The rollup
-- keeps exactly that, per business:
--   entered   the businesses whose FIRST entry into the stage fell on this day (a business that
--             bounces through a stage again is not counted again);
--   moved_on  of those, the businesses that have entered the next board stage, booked on the day
--             of that first entry, not on the day they moved on.
-- So moved_on is at most entered in every row (a business is booked as moved on only in the row
-- where it was counted as entered), a business that entered before a period is in neither number
-- of that period, and "100 entered Offer sent, 15 later entered Said Build it" is 15 percent.
-- "Next" is the stage after it on the board (Not contacted, Offer sent, Said Build it, Preview
-- sent, Opened not paying, Paying), as the pure rule says. A move to Lost is not a board stage.
-- First entry is the entry with the lowest event id; the trigger and the rebuild agree on that.
-- A business no campaign found is counted under the nil uuid.
--
-- PROSPECTS. A business that is still a prospect (accepted_at IS NULL) is not counted, by the
-- trigger, by the rebuild and by the per-business funnel (the board filtered to an entrepreneur),
-- the same rule as the cards and the column counts. The only writer of stage events (a card move)
-- refuses a prospect, so this holds today; a stage event written for a prospect is not counted
-- when it is written, and a rebuild after the business is accepted would count it.
--
-- DAYS (ruling R149). A day is a Johannesburg day: (at AT TIME ZONE 'Africa/Johannesburg')::date.
--
-- GRAINS (ruling R150). grain 'd' is one row per day, campaign and stage; 'w' the same per week
-- (the Monday); 't' the all-time totals per campaign and stage (bucket 1970-01-01). The same
-- trigger writes all three, so a period reads its whole weeks from 'w' and only the days at its
-- two edges from 'd', and "all" reads 't'.
--
-- KEPT UP BY A TRIGGER, REBUILDABLE. An AFTER INSERT trigger on ss_stage_events keeps the table
-- up to date in the same transaction. The table is derived data: a trigger switched off for a bulk
-- load leaves it behind. So ss_stage_rollup_rebuild() recomputes every row from the stage events
-- in one statement (run it while no card is moving); a test proves a rebuild equals what the
-- trigger kept.
--
-- COST SHAPE. The trigger is per statement, not per row: for the events of one INSERT it does
-- one index probe per event for "first entry", one for the next stage and one for the previous
-- stage (a business has a handful of events), a primary key read of its business, one grouped
-- aggregate, and ONE upsert of at most (days + weeks + 1) x campaigns x stages rows in key
-- order. 5,000 events in one statement is one pass. Rebuild: one pass over the events, a hash
-- join of first entries by business, one aggregate. Board read: see buzz_db::ss_stage_rollup.
-- Backfill at the end: one pass over the events that exist when this runs (none or a handful on a
-- database that has not started Phase 2).
--
-- WHO MAY WRITE (ruling R166). The rollup is derived data, so the application role ss_app may
-- only read it: INSERT, UPDATE, DELETE and TRUNCATE are revoked. The trigger function and the
-- rebuild function are SECURITY DEFINER, owned by the table owner (the role that runs this
-- migration), with a pinned search_path (pg_catalog, public, pg_temp), so a stage event inserted
-- by ss_app still updates the rollup while a direct write by ss_app is refused. Nobody but the
-- owner may execute the two functions by hand (the trigger needs no EXECUTE grant to fire).
--
-- LOCKS. The trigger and the rebuild take one transaction advisory lock first, so writers
-- of stage events queue behind each other until commit (a move is one short transaction,
-- and moves already queue on the activity chain). Without it, two transactions writing
-- several events in opposite stage orders deadlock on the shared day, week and total rows
-- (a test proved it). A rebuild also waits for open writers and blocks new ones.
--
-- Also one partial index for the "stuck" counts and the card lists: the same columns as
-- ss_businesses_stage_changed_idx, but only for accepted businesses, so a count of the cards that
-- waited too long is an index-only range scan (the whole index never lists a prospect, and a
-- prospect heap fetch is what the full index forced). stage_changed_at is only written when a
-- card moves, so the index is cheap to keep. And the board filtered to one entrepreneur's
-- businesses: about 3 in 100 rows have an entrepreneur, so that index stays small.

-- The board's stages in order: the one definition in SQL. A test compares it with
-- buzz_core::ss::stage::Stage (the Rust order is the source).
CREATE FUNCTION ss_board_stages() RETURNS TEXT[]
LANGUAGE sql IMMUTABLE PARALLEL SAFE
AS $$
    SELECT ARRAY['not_contacted', 'offer_sent', 'said_build_it', 'preview_sent',
                 'opened_not_paying', 'paying']::text[]
$$;

-- 1 to 6 for a board stage, 0 for anything else (Lost, NULL). No search_path pin: it names no
-- table, and a pinned function cannot be inlined.
CREATE FUNCTION ss_stage_rank(stage TEXT) RETURNS INTEGER
LANGUAGE sql IMMUTABLE PARALLEL SAFE
AS $$
    SELECT coalesce(array_position(ss_board_stages(), stage), 0)
$$;

CREATE TABLE ss_stage_rollup (
    grain         CHAR(1) NOT NULL CHECK (grain IN ('d', 'w', 't')),
    bucket        DATE    NOT NULL,
    campaign_key  UUID    NOT NULL,
    stage         TEXT    NOT NULL CHECK (stage IN ('not_contacted', 'offer_sent', 'said_build_it',
                                                    'preview_sent', 'opened_not_paying', 'paying')),
    entered       BIGINT  NOT NULL DEFAULT 0 CHECK (entered >= 0),
    moved_on      BIGINT  NOT NULL DEFAULT 0 CHECK (moved_on >= 0),
    CONSTRAINT ss_stage_rollup_total_bucket CHECK (grain <> 't' OR bucket = DATE '1970-01-01'),
    PRIMARY KEY (grain, bucket, campaign_key, stage)
);

CREATE INDEX ss_stage_rollup_campaign_idx ON ss_stage_rollup (campaign_key, grain, bucket);

-- The application role reads the rollup; the trigger (running as the owner) writes it.
REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE ss_stage_rollup FROM ss_app;

-- Book the entries of one INSERT statement (any number of events) into the day, week and total
-- rows, set-based. A statement-level trigger sees all its rows at once (the transition table),
-- so 5,000 events cost one pass, not 5,000 trigger calls.
--
-- For each event that is the FIRST entry of its business into a board stage (no event of that
-- business and stage with a lower id):
--   entered:  one for its day.
--   case (a): the business already has an event into the NEXT stage with a lower id: moved_on
--             one for the same day (the move-on happened before this entry).
--   case (b): the business has an earlier first entry into the PREVIOUS stage (lower id):
--             moved_on one on that entry's day (this entry is the move-on).
-- A pair of first entries is booked exactly once, by whichever of the two has the higher id, so
-- the order the events arrive in does not matter.
CREATE FUNCTION ss_stage_rollup_add() RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    -- One writer at a time into the rollup rows until its transaction ends, so two
    -- transactions that write events in opposite stage orders cannot deadlock on the same rows.
    -- Card moves already serialize on the activity chain, so this adds nothing to them. The lock
    -- order of a move is: the card's row, then this lock (when the stage event is inserted),
    -- then whatever the hooks lock, then the activity chain (see move_with in the relay).
    -- A transaction that holds the activity chain lock or another card's row and then writes a
    -- stage event takes the locks in the other order and can deadlock with a move.
    PERFORM pg_advisory_xact_lock(hashtext('ss_stage_rollup'));
    WITH n AS (
        SELECT e.id, e.business_id, e.to_stage AS stage, e.at, ss_stage_rank(e.to_stage) AS rank
        FROM new_events e
        WHERE ss_stage_rank(e.to_stage) > 0
    ),
    f AS (
        SELECT n.id, n.business_id, n.stage, n.rank, n.at,
               coalesce(b.campaign_id, '00000000-0000-0000-0000-000000000000'::uuid) AS campaign
        FROM n
        JOIN ss_businesses b ON b.id = n.business_id AND b.accepted_at IS NOT NULL
        WHERE NOT EXISTS (SELECT 1 FROM ss_stage_events x
                          WHERE x.business_id = n.business_id AND x.to_stage = n.stage AND x.id < n.id)
    ),
    lines AS (
        SELECT (f.at AT TIME ZONE 'Africa/Johannesburg')::date AS day, f.campaign, f.stage,
               1 AS entered, 0 AS moved
        FROM f
        UNION ALL
        SELECT (f.at AT TIME ZONE 'Africa/Johannesburg')::date, f.campaign, f.stage, 0, 1
        FROM f
        WHERE f.rank < cardinality(ss_board_stages())
          AND EXISTS (SELECT 1 FROM ss_stage_events x
                      WHERE x.business_id = f.business_id
                        AND x.to_stage = (ss_board_stages())[f.rank + 1] AND x.id < f.id)
        UNION ALL
        SELECT (p.at AT TIME ZONE 'Africa/Johannesburg')::date, f.campaign,
               (ss_board_stages())[f.rank - 1], 0, 1
        FROM f
        CROSS JOIN LATERAL (SELECT x.at FROM ss_stage_events x
                            WHERE x.business_id = f.business_id
                              AND x.to_stage = (ss_board_stages())[f.rank - 1] AND x.id < f.id
                            ORDER BY x.id LIMIT 1) p
        WHERE f.rank > 1
    ),
    per_day AS (
        SELECT day, campaign, stage, sum(entered) AS entered, sum(moved) AS moved
        FROM lines GROUP BY day, campaign, stage
    ),
    grains AS (
        SELECT 'd'::char(1) AS grain, day AS bucket, campaign, stage, entered, moved FROM per_day
        UNION ALL
        SELECT 'w', date_trunc('week', day::timestamp)::date, campaign, stage, sum(entered), sum(moved)
        FROM per_day GROUP BY date_trunc('week', day::timestamp)::date, campaign, stage
        UNION ALL
        SELECT 't', DATE '1970-01-01', campaign, stage, sum(entered), sum(moved)
        FROM per_day GROUP BY campaign, stage
    )
    INSERT INTO ss_stage_rollup AS r (grain, bucket, campaign_key, stage, entered, moved_on)
    SELECT grain, bucket, campaign, stage, entered, moved FROM grains
    ORDER BY grain, bucket, campaign, stage
    ON CONFLICT (grain, bucket, campaign_key, stage)
    DO UPDATE SET entered = r.entered + EXCLUDED.entered, moved_on = r.moved_on + EXCLUDED.moved_on;
    RETURN NULL;
END
$$;

CREATE TRIGGER ss_stage_events_rollup
    AFTER INSERT ON ss_stage_events
    REFERENCING NEW TABLE AS new_events
    FOR EACH STATEMENT EXECUTE FUNCTION ss_stage_rollup_add();

-- Recompute every row from the stage events. Returns the number of rows written.
CREATE FUNCTION ss_stage_rollup_rebuild() RETURNS BIGINT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    written bigint;
BEGIN
    PERFORM pg_advisory_xact_lock(hashtext('ss_stage_rollup'));
    DELETE FROM ss_stage_rollup;
    WITH first_entry AS (
        SELECT DISTINCT ON (e.business_id, e.to_stage)
               e.business_id, e.to_stage AS stage, e.at
        FROM ss_stage_events e
        WHERE ss_stage_rank(e.to_stage) > 0
        ORDER BY e.business_id, e.to_stage, e.id
    ),
    cohort AS (
        SELECT (f.at AT TIME ZONE 'Africa/Johannesburg')::date AS day,
               coalesce(b.campaign_id, '00000000-0000-0000-0000-000000000000'::uuid) AS campaign_key,
               f.stage,
               (nx.business_id IS NOT NULL) AS moved
        FROM first_entry f
        JOIN ss_businesses b ON b.id = f.business_id AND b.accepted_at IS NOT NULL
        LEFT JOIN first_entry nx ON nx.business_id = f.business_id
                                AND ss_stage_rank(nx.stage) = ss_stage_rank(f.stage) + 1
    ),
    per_day AS (
        SELECT day, campaign_key, stage, count(*) AS entered, count(*) FILTER (WHERE moved) AS moved_on
        FROM cohort GROUP BY day, campaign_key, stage
    )
    INSERT INTO ss_stage_rollup (grain, bucket, campaign_key, stage, entered, moved_on)
    SELECT 'd', day, campaign_key, stage, entered, moved_on FROM per_day
    UNION ALL
    SELECT 'w', date_trunc('week', day::timestamp)::date, campaign_key, stage, sum(entered), sum(moved_on)
    FROM per_day GROUP BY date_trunc('week', day::timestamp)::date, campaign_key, stage
    UNION ALL
    SELECT 't', DATE '1970-01-01', campaign_key, stage, sum(entered), sum(moved_on)
    FROM per_day GROUP BY campaign_key, stage;
    GET DIAGNOSTICS written = ROW_COUNT;
    RETURN written;
END
$$;

REVOKE EXECUTE ON FUNCTION ss_stage_rollup_add() FROM PUBLIC, ss_app;
REVOKE EXECUTE ON FUNCTION ss_stage_rollup_rebuild() FROM PUBLIC, ss_app;

SELECT ss_stage_rollup_rebuild();

CREATE INDEX ss_businesses_accepted_stage_changed_idx
    ON ss_businesses (stage, stage_changed_at DESC, id DESC)
    WHERE accepted_at IS NOT NULL;

CREATE INDEX ss_businesses_entrepreneur_idx
    ON ss_businesses (entrepreneur_id, id) WHERE entrepreneur_id IS NOT NULL;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_stage_rollup', 'Signal Story single community: per day and campaign counts of stage events, for the pipeline board');
