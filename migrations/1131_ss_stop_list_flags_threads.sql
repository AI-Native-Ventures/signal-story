-- Signal Story Phase 2, fix round 1: the thread flag follows the stop list in the database.
--
-- ss_threads.flagged_by_stop used to be set by the relay's add and remove functions only, so a
-- plain SQL insert (or any other writer) left the thread unflagged. The trigger sets it for every
-- writer. The flag means "an active stop list entry exists for this business": by the entry's
-- business id or by the business's own number. It is display only; the sender is blocked by
-- migration 1102's write-through, not by this flag.
--
-- COST SHAPE: one entry changes at most the threads of one business (a probe of the business by
-- id and one by its unique wa_id) and checks the active entries of that business by the
-- business index and the unique number index.

CREATE FUNCTION ss_stop_list_flag_threads() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    UPDATE ss_threads t
       SET flagged_by_stop = EXISTS (
           SELECT 1 FROM ss_stop_list s
            WHERE s.removed_at IS NULL
              AND (s.business_id = t.business_id
                   OR s.wa_id = (SELECT b.wa_id FROM ss_businesses b WHERE b.id = t.business_id)))
     WHERE t.business_id IN (
               SELECT NEW.business_id WHERE NEW.business_id IS NOT NULL
               UNION
               SELECT b.id FROM ss_businesses b WHERE b.wa_id = NEW.wa_id);
    RETURN NULL;
END
$$;

CREATE TRIGGER ss_stop_list_flag_threads
    AFTER INSERT OR UPDATE ON ss_stop_list
    FOR EACH ROW EXECUTE FUNCTION ss_stop_list_flag_threads();

-- Threads of businesses that already have an active entry (driven from the stop list, joined by
-- equality on the unique number index).
UPDATE ss_threads t
   SET flagged_by_stop = true
 WHERE NOT t.flagged_by_stop
   AND t.business_id IN (
       SELECT s.business_id FROM ss_stop_list s
        WHERE s.removed_at IS NULL AND s.business_id IS NOT NULL
       UNION
       SELECT b.id FROM ss_stop_list s JOIN ss_businesses b ON b.wa_id = s.wa_id
        WHERE s.removed_at IS NULL);
