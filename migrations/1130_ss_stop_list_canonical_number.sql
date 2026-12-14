-- Signal Story Phase 2, fix round 1 (ruling R160): one canonical spelling of a stop list number.
--
-- Migration 1102 only asked for 6 to 15 digits, so a number written "+27 (0)82 555 0144" was kept
-- as 270825550144 (a number nobody owns) and never matched the contact the sender claims
-- messages for. The canonical form is a full international number, digits only:
--
--   * South Africa (27): exactly 11 digits and the digit after 27 is not 0;
--   * any other country: 10 to 15 digits, the first not 0.
--
-- The relay normalises every spelling to it before the insert (stop_number.rs); this CHECK is the
-- guard for every other writer, plain SQL included. Active entries only: a removed entry is
-- history and is never read by the sender, so an old removed row keeps whatever it was stored as.
--
-- Entries already stored with a wrong spelling: a trunk zero after 27 (270...) is added again
-- under the real number, then every active entry that is not canonical is ended. Anything else
-- (a number that lost its country code) cannot be repaired from the text and is only ended: it
-- never matched a contact. The write-through trigger of 1102 keeps Colony's suppressions in step.

INSERT INTO ss_stop_list
    (wa_id, business_id, said, reason_kind, source, campaign_id, added_by_kind, added_by_id, created_at)
SELECT '27' || substr(wa_id, 4), business_id, said, reason_kind, source, campaign_id,
       added_by_kind, added_by_id, created_at
  FROM ss_stop_list
 WHERE removed_at IS NULL
   AND wa_id ~ '^270[1-9][0-9]{8}$'
ON CONFLICT (wa_id) WHERE removed_at IS NULL DO NOTHING;

UPDATE ss_stop_list
   SET removed_at = now(),
       remove_reason = 'spelled as a different number: replaced by migration 1130'
 WHERE removed_at IS NULL
   AND NOT (wa_id ~ '^27[1-9][0-9]{8}$' OR (wa_id ~ '^[1-9][0-9]{9,14}$' AND wa_id !~ '^27'));

ALTER TABLE ss_stop_list DROP CONSTRAINT ss_stop_list_wa_id_check;
ALTER TABLE ss_stop_list ADD CONSTRAINT ss_stop_list_wa_id_check CHECK (
    removed_at IS NOT NULL
    OR wa_id ~ '^27[1-9][0-9]{8}$'
    OR (wa_id ~ '^[1-9][0-9]{9,14}$' AND wa_id !~ '^27')
);
