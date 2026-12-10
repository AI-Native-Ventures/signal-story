-- Signal Story Phase 2, the stop list and the owner's consent.
--
-- ss_stop_list is THE record of numbers we never message (ruling R8). Colony's sender does not
-- read it: its final claim reads whatsapp_suppressions. So a trigger writes every change through:
--
--   * a row inserted into ss_stop_list (by the API, by plain SQL, by anything) gets one active
--     opt_out row in whatsapp_suppressions for the same number. If Colony already holds an active
--     opt_out for that number (an inbound STOP it caught first) nothing is added and nothing fails.
--   * setting removed_at ends that opt_out row (undone_at = removed_at) and nothing else: a
--     never_contact entry the owner of the Colony account made by hand is left alone.
--
-- The trigger is the guard, so there is no path around it: the check at the sender's final claim
-- sees the number whether it came from a reply, a preview button, an entrepreneur or psql.
--
-- Rules the triggers also hold, so the write-through cannot be bypassed by an UPDATE or DELETE:
--   * wa_id never changes on a row (a different number is a different row);
--   * once removed_at is set the row never changes again (history, and a number is added again as a
--     new row, which the partial unique index allows only when no active row exists);
--   * a row is never deleted and the table is never truncated, by any role.
-- The write-through function runs with the rights of the caller. ss_app has the blanket grant of
-- migration 1002 on whatsapp_suppressions (the Colony sender writes there as ss_app too).
--
-- The Colony community id is the one migration 1000 creates (buzz_core::tenant::SS_COMMUNITY_ID).
-- whatsapp_suppressions.created_by and undone_by are 32 byte keys in Colony; here undone_by is the
-- sha256 of 'ss_admin:' and the admin id (or 'ss_admin:system'), which keeps the check
-- (undone_at IS NULL) = (undone_by IS NULL) true without a key. The said text is the owner's own
-- words and is NOT copied into Colony's table: the reason there is 'stop list: ' and the kind.
--
-- ss_notice_consents (Phase 3 reads it, Phase 2 records it): when an owner said Build it, or ticked
-- the box on the pay screen, they agreed to be messaged about their website. One active row per
-- business and source, so a replayed webhook cannot record the consent twice.
--
-- COST SHAPE (the stop list is 100,000 rows at 10 times launch; consents one per client):
--   ss_stop_list      the active-number check is one probe of the partial unique index on wa_id.
--                     An insert costs one probe plus one insert into whatsapp_suppressions (a
--                     probe of its active-identity index). A list page is keyset on
--                     (created_at, id) over the active partial index; the count is index only.
--   ss_notice_consents one probe of (business_id) per business.

CREATE TABLE ss_stop_list (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    wa_id            TEXT        NOT NULL CHECK (wa_id ~ '^[0-9]{6,15}$'),
    business_id      UUID        REFERENCES ss_businesses (id),
    said             TEXT        NOT NULL DEFAULT '' CHECK (char_length(said) <= 1000),
    reason_kind      TEXT        NOT NULL
                     CHECK (reason_kind IN ('stop_word', 'no_thanks', 'not_for_me_preview',
                                            'told_entrepreneur', 'manual')),
    source           TEXT        NOT NULL
                     CHECK (source IN ('inbound', 'owner', 'preview_button', 'entrepreneur')),
    campaign_id      UUID        REFERENCES ss_campaigns (id),
    added_by_kind    TEXT        NOT NULL
                     CHECK (added_by_kind IN ('admin', 'agent', 'owner', 'entrepreneur', 'system')),
    added_by_id      TEXT,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    removed_at       TIMESTAMPTZ,
    removed_by       UUID,
    remove_reason    TEXT        CHECK (remove_reason IS NULL OR char_length(remove_reason) <= 500),
    -- Who removed an entry and why only mean something on a removed entry.
    CONSTRAINT ss_stop_list_removal_needs_time
        CHECK (removed_at IS NOT NULL OR (removed_by IS NULL AND remove_reason IS NULL))
);

-- One active entry per number. A second active insert is refused, so two admins adding the same
-- number, or a reply racing an admin, leave exactly one row.
CREATE UNIQUE INDEX ss_stop_list_active_wa_id_idx ON ss_stop_list (wa_id) WHERE removed_at IS NULL;
-- The Stop list screen: newest first, keyset, active entries only.
CREATE INDEX ss_stop_list_active_recent_idx
    ON ss_stop_list (created_at DESC, id DESC) WHERE removed_at IS NULL;
-- A business's own entries (its card, its thread).
CREATE INDEX ss_stop_list_business_idx ON ss_stop_list (business_id) WHERE business_id IS NOT NULL;

CREATE FUNCTION ss_stop_list_guard_update() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    IF NEW.wa_id IS DISTINCT FROM OLD.wa_id THEN
        RAISE EXCEPTION 'a stop list entry keeps its number: add the new number as a new entry'
            USING ERRCODE = 'restrict_violation';
    END IF;
    IF OLD.removed_at IS NOT NULL AND NEW IS DISTINCT FROM OLD THEN
        RAISE EXCEPTION 'a removed stop list entry cannot be changed: add the number again as a new entry'
            USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE FUNCTION ss_stop_list_write_through() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.removed_at IS NULL THEN
            INSERT INTO public.whatsapp_suppressions
                (community_id, id, identity_kind, identity_value, scope, reason, source, created_at)
            VALUES
                ('5195e000-0000-4000-8000-000000000001', gen_random_uuid(), 'phone', NEW.wa_id,
                 'opt_out', 'stop list: ' || NEW.reason_kind,
                 CASE WHEN NEW.source IN ('inbound', 'preview_button', 'owner') THEN 'inbound' ELSE 'owner' END,
                 NEW.created_at)
            ON CONFLICT (community_id, identity_kind, identity_value, scope) WHERE undone_at IS NULL
            DO NOTHING;
        END IF;
    ELSIF OLD.removed_at IS NULL AND NEW.removed_at IS NOT NULL THEN
        UPDATE public.whatsapp_suppressions
           SET undone_at = NEW.removed_at,
               undone_by = sha256(convert_to('ss_admin:' || coalesce(NEW.removed_by::text, 'system'), 'UTF8')),
               undo_reason = left('stop list: removed' || coalesce(': ' || NEW.remove_reason, ''), 500)
         WHERE community_id = '5195e000-0000-4000-8000-000000000001'
           AND identity_kind = 'phone'
           AND identity_value = NEW.wa_id
           AND scope = 'opt_out'
           AND undone_at IS NULL;
    END IF;
    RETURN NULL;
END
$$;

CREATE TRIGGER ss_stop_list_guard_update
    BEFORE UPDATE ON ss_stop_list
    FOR EACH ROW EXECUTE FUNCTION ss_stop_list_guard_update();
CREATE TRIGGER ss_stop_list_write_through
    AFTER INSERT OR UPDATE ON ss_stop_list
    FOR EACH ROW EXECUTE FUNCTION ss_stop_list_write_through();
CREATE TRIGGER ss_stop_list_never_deleted_rows
    BEFORE DELETE ON ss_stop_list
    FOR EACH ROW EXECUTE FUNCTION ss_refuse_history_change('the stop list is never deleted from: set removed_at');
CREATE TRIGGER ss_stop_list_never_deleted_truncate
    BEFORE TRUNCATE ON ss_stop_list
    FOR EACH STATEMENT EXECUTE FUNCTION ss_refuse_history_change('the stop list is never deleted from: set removed_at');

-- The relay reads, adds and removes (sets removed_at); it never deletes a row.
REVOKE DELETE, TRUNCATE ON TABLE ss_stop_list FROM ss_app;

CREATE TABLE ss_notice_consents (
    id           UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id  UUID        NOT NULL REFERENCES ss_businesses (id),
    wa_id        TEXT        NOT NULL CHECK (wa_id ~ '^[0-9]{6,15}$'),
    source       TEXT        NOT NULL CHECK (source IN ('build_it_reply', 'pay_screen_tick')),
    message_id   UUID,
    granted_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    revoked_at   TIMESTAMPTZ
);

-- One live consent per business and source.
CREATE UNIQUE INDEX ss_notice_consents_active_idx
    ON ss_notice_consents (business_id, source) WHERE revoked_at IS NULL;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_stop_list',       'Signal Story single community: numbers we never message'),
    ('ss_notice_consents', 'Signal Story single community: an owner''s consent to be messaged about their website');
