-- Signal Story Phase 4, add-ons: what each client has bought on top of their plan, where its
-- setup stands and who it waits on, and which accounts we still need from the client.
--
-- kind is the same code as the subscription item code (Phase 3). ads is a valid kind but stays off
-- the shelf until a setting turns it on. Money is whole cents in bigint. part_month_charge_id
-- points at ss_charges (created in 1304), so its foreign key, and the rule that one charge pays for
-- at most one add-on, are added there.
--
-- A person_support add-on is with a person (with_party = 'person') but this table keeps no person
-- id: P4-T29 shows the person's name by reading the business's entrepreneur (Phase 5).
--
-- Ids that point at other phases' tables are plain uuids with no foreign key.
-- MIGRATION 1307 IS RESERVED for the cross-phase foreign keys (a later task owns it).
-- It must add, for this file:
--   ss_addons.business_id, ss_client_access.business_id -> ss_businesses (id)           (Phase 2, 1101)
--
-- COST SHAPE: about one add-on per 8 clients: 60 rows at launch, 625 at 10x (a few thousand rows at
-- most, ever). The 25th run reads the live add-ons of every client in one grouped pass. The admin
-- setup list reads the unfinished ones (partial index). Access rows: one per client, read by
-- primary key, and the nudge pass reads only the clients that still owe us something.

CREATE TABLE ss_addons (
    id                    UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id           UUID        NOT NULL,
    kind                  TEXT        NOT NULL
                          CHECK (kind IN ('posting', 'google_care', 'whatsapp_assistant',
                                          'menu_orders', 'person_support', 'ads')),
    price_cents           BIGINT      NOT NULL CHECK (price_cents >= 0),
    status                TEXT        NOT NULL DEFAULT 'setting_up'
                          CHECK (status IN ('setting_up', 'waiting_client', 'running', 'cancelled')),
    step                  TEXT,
    with_party            TEXT        NOT NULL
                          CHECK (with_party IN ('admin', 'designer', 'publisher', 'success',
                                                'client', 'person')),
    since                 TIMESTAMPTZ NOT NULL DEFAULT now(),
    started_on            DATE,
    part_month_charge_id  UUID,
    ended_on              DATE,
    created_at            TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- One active add-on of each kind per client (a cancelled one does not block buying it again).
-- The same index answers "which add-ons does this client have" and the 25th run's grouped pass.
CREATE UNIQUE INDEX ss_addons_one_active_idx
    ON ss_addons (business_id, kind)
    WHERE status <> 'cancelled';

-- The admin setup list: add-ons that are not running yet, longest wait first.
CREATE INDEX ss_addons_setup_idx
    ON ss_addons (since)
    WHERE status IN ('setting_up', 'waiting_client');

CREATE TABLE ss_client_access (
    business_id      UUID        PRIMARY KEY,
    facebook         TEXT        NOT NULL DEFAULT 'missing'
                     CHECK (facebook IN ('missing', 'have', 'claiming', 'pointing',
                                         'waiting_login', 'not_needed')),
    instagram        TEXT        NOT NULL DEFAULT 'missing'
                     CHECK (instagram IN ('missing', 'have', 'claiming', 'pointing',
                                          'waiting_login', 'not_needed')),
    google_profile   TEXT        NOT NULL DEFAULT 'missing'
                     CHECK (google_profile IN ('missing', 'have', 'claiming', 'pointing',
                                               'waiting_login', 'not_needed')),
    website_address  TEXT        NOT NULL DEFAULT 'missing'
                     CHECK (website_address IN ('missing', 'have', 'claiming', 'pointing',
                                                'waiting_login', 'not_needed')),
    nudged_at        TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Clients that still owe us access to something (the nudge pass), least recently nudged first.
CREATE INDEX ss_client_access_open_idx
    ON ss_client_access (nudged_at NULLS FIRST)
    WHERE facebook IN ('missing', 'claiming', 'waiting_login')
       OR instagram IN ('missing', 'claiming', 'waiting_login')
       OR google_profile IN ('missing', 'claiming', 'waiting_login')
       OR website_address IN ('missing', 'claiming', 'waiting_login');

-- The app role reads, inserts and changes these rows, and cannot delete or truncate them. An
-- add-on is ended by setting its status to cancelled, never by removing the row.
REVOKE DELETE, TRUNCATE ON TABLE ss_addons, ss_client_access FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_addons',        'Signal Story single community: add-ons a client has bought'),
    ('ss_client_access', 'Signal Story single community: which accounts we have from each client');
