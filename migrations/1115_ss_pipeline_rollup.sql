-- Signal Story Phase 2, P2-T20: what the pipeline board reads to answer "how many entered this
-- column, how many moved on" without walking every stage event.
--
-- ss_stage_rollup holds one row per (UTC day, campaign, board stage): how many stage events
-- entered that stage that day (`entered`) and how many moved a business on from it to a later
-- board stage (`moved_on`). An AFTER INSERT trigger on ss_stage_events adds to it in the same
-- transaction, so it cannot drift from the history it summarises. A move to Lost is neither
-- entering a board column nor moving on. A business no campaign found is counted under the nil
-- uuid. A business that is still a prospect (accepted_at IS NULL) is not counted.
--
-- Also one partial index for the "stuck" counts and the card lists: the same columns as
-- ss_businesses_stage_changed_idx, but only for accepted businesses, so a count of the cards that
-- waited too long is an index-only range scan (the whole index never lists a prospect, and a
-- prospect heap fetch is what the full index forced). stage_changed_at is only written when a
-- card moves, so the index is cheap to keep.
--
-- COST SHAPE
--   Trigger: one primary key probe on ss_businesses and one upsert on a row keyed by
--   (day, campaign, stage) per event. A statement that inserts N events does N of them.
--   Board read: the rows of the period, at most days x active campaigns x 6 (6 x 30 x 1000 =
--   180,000 rows at ten times launch, an index range scan), instead of one pass over every event
--   in the period (2,000,000 events at ten times launch: 1.5 s for 30 days, 9 s for all time).
--   Backfill below: one pass over the events that exist when this runs (none or a handful on a
--   database that has not started Phase 2).

CREATE TABLE ss_stage_rollup (
    day           DATE   NOT NULL,
    campaign_key  UUID   NOT NULL,
    stage         TEXT   NOT NULL CHECK (stage IN ('not_contacted', 'offer_sent', 'said_build_it',
                                                   'preview_sent', 'opened_not_paying', 'paying')),
    entered       BIGINT NOT NULL DEFAULT 0 CHECK (entered >= 0),
    moved_on      BIGINT NOT NULL DEFAULT 0 CHECK (moved_on >= 0),
    PRIMARY KEY (day, campaign_key, stage)
);

CREATE INDEX ss_stage_rollup_campaign_idx ON ss_stage_rollup (campaign_key, day);

-- The board order of a stage, 0 for anything that is not a board column (Lost).
CREATE FUNCTION ss_stage_rank(stage TEXT) RETURNS integer
LANGUAGE sql IMMUTABLE PARALLEL SAFE
SET search_path = pg_catalog, pg_temp
AS $$
    SELECT CASE stage
        WHEN 'not_contacted' THEN 1
        WHEN 'offer_sent' THEN 2
        WHEN 'said_build_it' THEN 3
        WHEN 'preview_sent' THEN 4
        WHEN 'opened_not_paying' THEN 5
        WHEN 'paying' THEN 6
        ELSE 0
    END
$$;

CREATE FUNCTION ss_stage_rollup_add() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    campaign uuid;
    event_day date := (NEW.at AT TIME ZONE 'UTC')::date;
BEGIN
    SELECT coalesce(b.campaign_id, '00000000-0000-0000-0000-000000000000'::uuid)
      INTO campaign
      FROM ss_businesses b
     WHERE b.id = NEW.business_id AND b.accepted_at IS NOT NULL;
    IF NOT FOUND THEN
        RETURN NULL;
    END IF;
    IF ss_stage_rank(NEW.to_stage) > 0 THEN
        INSERT INTO ss_stage_rollup AS r (day, campaign_key, stage, entered)
        VALUES (event_day, campaign, NEW.to_stage, 1)
        ON CONFLICT (day, campaign_key, stage) DO UPDATE SET entered = r.entered + 1;
        IF ss_stage_rank(NEW.from_stage) > 0 AND ss_stage_rank(NEW.to_stage) > ss_stage_rank(NEW.from_stage) THEN
            INSERT INTO ss_stage_rollup AS r (day, campaign_key, stage, moved_on)
            VALUES (event_day, campaign, NEW.from_stage, 1)
            ON CONFLICT (day, campaign_key, stage) DO UPDATE SET moved_on = r.moved_on + 1;
        END IF;
    END IF;
    RETURN NULL;
END
$$;

CREATE TRIGGER ss_stage_events_rollup
    AFTER INSERT ON ss_stage_events
    FOR EACH ROW EXECUTE FUNCTION ss_stage_rollup_add();

-- The events that exist now, counted the same way (set based, one pass).
INSERT INTO ss_stage_rollup (day, campaign_key, stage, entered, moved_on)
SELECT x.day, x.campaign_key, x.stage, sum(x.entered), sum(x.moved_on)
FROM (
    SELECT (e.at AT TIME ZONE 'UTC')::date AS day,
           coalesce(b.campaign_id, '00000000-0000-0000-0000-000000000000'::uuid) AS campaign_key,
           e.to_stage AS stage, 1 AS entered, 0 AS moved_on
    FROM ss_stage_events e
    JOIN ss_businesses b ON b.id = e.business_id AND b.accepted_at IS NOT NULL
    WHERE ss_stage_rank(e.to_stage) > 0
    UNION ALL
    SELECT (e.at AT TIME ZONE 'UTC')::date,
           coalesce(b.campaign_id, '00000000-0000-0000-0000-000000000000'::uuid),
           e.from_stage, 0, 1
    FROM ss_stage_events e
    JOIN ss_businesses b ON b.id = e.business_id AND b.accepted_at IS NOT NULL
    WHERE ss_stage_rank(e.from_stage) > 0 AND ss_stage_rank(e.to_stage) > ss_stage_rank(e.from_stage)
) x
GROUP BY x.day, x.campaign_key, x.stage;

CREATE INDEX ss_businesses_accepted_stage_changed_idx
    ON ss_businesses (stage, stage_changed_at DESC, id DESC)
    WHERE accepted_at IS NOT NULL;

-- The board filtered to one entrepreneur's businesses, and the Leads tab of businesses that have
-- one: about 3 in 100 rows have an entrepreneur, so this stays small.
CREATE INDEX ss_businesses_entrepreneur_idx
    ON ss_businesses (entrepreneur_id, id) WHERE entrepreneur_id IS NOT NULL;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_stage_rollup', 'Signal Story single community: per day and campaign counts of stage events, for the pipeline board');
