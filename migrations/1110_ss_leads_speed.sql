-- Signal Story Phase 2, P2-T19 fix round 1: what the Leads list and its counts need to meet their
-- budgets at 500,000 leads and 3,000,000 messages (list under 50 ms, counts under 100 ms).
--
-- 1. Two partial counting indexes, one for the leads with no entrepreneur and one for those with
--    one (the brief's "partial index on accepted businesses"). The counts are a GROUP BY stage
--    over each; with one key column and a handful of distinct values the btree deduplicates, so
--    each is a few megabytes and an index only scan, instead of a scan of a 340 MB table.
-- 2. ss_businesses_entrepreneur_activity_idx lists the leads an entrepreneur has newest activity
--    first (the With entrepreneur tab: 3 percent of the leads), so that tab reads one page.
--    ss_businesses_location_activity_idx: the location filter compares lower(location); this
--    index lists one place's leads newest activity first, so the list reads one page and the
--    counts read that place's rows only.
-- 3. WhatsApp state of a lead. "Replied" and "Sent" were EXISTS probes into ss_messages for every
--    lead of the tab, which a count cannot stop early (248 ms and 297 ms for the counts at
--    3,000,000 messages). The business row now carries wa_has_inbound and wa_has_outbound, set by
--    a trigger on ss_messages the first time a message of that direction arrives, so the filter
--    and its counts read the leads and never the messages. Two partial covering indexes (stage,
--    entrepreneur, number) hold the leads concerned (those that replied, and those written to that
--    never replied; the sent one also holds the id, which the in-a-batch test joins on), so the
--    counts are index only scans.
--    ss_businesses_rebuild_wa_flags() recomputes both flags from the messages (a repair, and
--    what a bulk load that switched the trigger off runs afterwards).
--
-- WHO MAY RUN THEM. Like every trigger-kept derived column (ruling R166), the two functions are
-- SECURITY DEFINER, owned by the table owner, with a pinned search_path (pg_catalog, public,
-- pg_temp). Nobody but the owner may execute them by hand (the trigger needs no EXECUTE grant to
-- fire), so the application role ss_app cannot run the rebuild; a message it inserts still sets
-- the flags.
--
-- COST SHAPE. Indexes: one write per lead insert; a flag flips at most twice in a lead's life
-- (the first message of each direction), an UPDATE that rewrites the lead row once. Trigger: one
-- primary key probe per message, which finds the flag already set and writes nothing for every
-- message but the first of its direction. Backfill: one pass over the messages (a hash aggregate
-- by business) and one update of the businesses whose flags differ.

ALTER TABLE ss_businesses
    ADD COLUMN wa_has_inbound  BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN wa_has_outbound BOOLEAN NOT NULL DEFAULT false;

CREATE INDEX ss_businesses_accepted_counts_idx
    ON ss_businesses (stage)
    WHERE accepted_at IS NOT NULL AND entrepreneur_id IS NULL;
CREATE INDEX ss_businesses_accepted_counts_entrepreneur_idx
    ON ss_businesses (stage)
    WHERE accepted_at IS NOT NULL AND entrepreneur_id IS NOT NULL;

CREATE INDEX ss_businesses_location_activity_idx
    ON ss_businesses (lower(location), last_activity_at DESC, id DESC)
    WHERE accepted_at IS NOT NULL;

CREATE INDEX ss_businesses_replied_idx
    ON ss_businesses (stage, entrepreneur_id, wa_id)
    WHERE accepted_at IS NOT NULL AND wa_has_inbound;
CREATE INDEX ss_businesses_sent_idx
    ON ss_businesses (stage, entrepreneur_id, wa_id, id)
    WHERE accepted_at IS NOT NULL AND wa_has_outbound AND NOT wa_has_inbound;
CREATE INDEX ss_businesses_entrepreneur_activity_idx
    ON ss_businesses (last_activity_at DESC, id DESC)
    WHERE accepted_at IS NOT NULL AND entrepreneur_id IS NOT NULL;

CREATE FUNCTION ss_messages_set_wa_flags() RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    IF NEW.direction = 'in' THEN
        UPDATE ss_businesses SET wa_has_inbound = true WHERE id = NEW.business_id AND NOT wa_has_inbound;
    ELSE
        UPDATE ss_businesses SET wa_has_outbound = true WHERE id = NEW.business_id AND NOT wa_has_outbound;
    END IF;
    RETURN NULL;
END
$$;

CREATE TRIGGER ss_messages_wa_flags
    AFTER INSERT ON ss_messages
    FOR EACH ROW EXECUTE FUNCTION ss_messages_set_wa_flags();

-- Recompute both flags of every business from its messages. Returns the businesses changed.
CREATE FUNCTION ss_businesses_rebuild_wa_flags() RETURNS BIGINT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    changed bigint;
BEGIN
    UPDATE ss_businesses b
       SET wa_has_inbound = x.has_in, wa_has_outbound = x.has_out
      FROM (SELECT b2.id,
                   coalesce(m.has_in, false) AS has_in,
                   coalesce(m.has_out, false) AS has_out
            FROM ss_businesses b2
            LEFT JOIN (SELECT business_id,
                              bool_or(direction = 'in') AS has_in,
                              bool_or(direction = 'out') AS has_out
                       FROM ss_messages GROUP BY business_id) m ON m.business_id = b2.id) x
     WHERE x.id = b.id
       AND (b.wa_has_inbound, b.wa_has_outbound) IS DISTINCT FROM (x.has_in, x.has_out);
    GET DIAGNOSTICS changed = ROW_COUNT;
    RETURN changed;
END
$$;

REVOKE EXECUTE ON FUNCTION ss_messages_set_wa_flags() FROM PUBLIC, ss_app;
REVOKE EXECUTE ON FUNCTION ss_businesses_rebuild_wa_flags() FROM PUBLIC, ss_app;

SELECT ss_businesses_rebuild_wa_flags();
