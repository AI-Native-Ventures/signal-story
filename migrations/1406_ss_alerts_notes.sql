-- Signal Story Phase 5, alerts and notes: what the portal tells an entrepreneur (an alert), and
-- the private notes an entrepreneur keeps on a client.
--
-- business_id on a note is a plain uuid with no foreign key. MIGRATION 1407 IS RESERVED for the
-- cross-phase foreign keys.
--
-- COST SHAPE (200 entrepreneurs, 5,000 businesses at ten times the expected size):
--   ss_entrepreneur_alerts  a few a week per person: about 10,000 rows a year at 10x. Read by
--                           person, newest first, keyset paged (ss_entrepreneur_alerts_person_idx),
--                           and the unread count by the partial index.
--   ss_client_notes         a few per client: under 20,000 rows. Read by business, newest first,
--                           keyset paged.
-- Neither is ever deleted by the app role.

CREATE TABLE ss_entrepreneur_alerts (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    kind             TEXT        NOT NULL,
    title            TEXT        NOT NULL,
    detail           JSONB       NOT NULL DEFAULT '{}'::jsonb,
    link             TEXT,
    read_at          TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_entrepreneur_alerts_person_idx
    ON ss_entrepreneur_alerts (entrepreneur_id, created_at DESC, id DESC);

CREATE INDEX ss_entrepreneur_alerts_unread_idx
    ON ss_entrepreneur_alerts (entrepreneur_id)
    WHERE read_at IS NULL;

CREATE TABLE ss_client_notes (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id      UUID        NOT NULL,
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    body             TEXT        NOT NULL CHECK (char_length(btrim(body)) BETWEEN 1 AND 4000),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_client_notes_business_idx
    ON ss_client_notes (business_id, created_at DESC, id DESC);

CREATE INDEX ss_client_notes_person_idx
    ON ss_client_notes (entrepreneur_id, created_at DESC, id DESC);

REVOKE DELETE, TRUNCATE ON TABLE ss_entrepreneur_alerts, ss_client_notes FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_entrepreneur_alerts', 'Signal Story single community: what the portal tells an entrepreneur'),
    ('ss_client_notes',        'Signal Story single community: an entrepreneur''s notes on a client');
