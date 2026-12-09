-- Signal Story Phase 4, going live and who may do what in the client portal.
--
--   ss_golive        one row per client website: the address, how we get it, and the step the
--                    work is on (step_since says how long it has been there, for "stuck").
--   ss_client_roles  the portal role of a signed-in person. A missing row means owner (Phase 3
--                    sessions carry no role), so only helpers need a row.
--
-- business_id and account_id point at other phases' tables, so they are plain uuids with no
-- foreign key. MIGRATION 1307 IS RESERVED for the cross-phase foreign keys (a later task owns it).
-- It must add, for this file:
--   ss_golive.business_id, ss_client_roles.business_id -> ss_businesses (id)            (Phase 2, 1101)
--   ss_client_roles.account_id -> ss_client_accounts (id)                              (Phase 3, 1201)
--
-- Nothing deletes a website or an address: the app role cannot delete ss_golive rows. The one
-- exception in all of Phase 4 is ss_client_roles, whose rows P4-T34 removes when an owner removes
-- a helper (the table has no removed_at column), so the app role keeps DELETE there only.
--
-- COST SHAPE: one golive row per client (500 at launch, 5,000 at 10x), one role row per helper (a
-- few hundred at most). Lists filter on (step, step_since), so each is one index range scan.
-- Renewals in the next 30 days are one range scan on renews_on. A helper lookup is a primary key
-- read, and "who are this client's helpers" is an index range on business_id.

CREATE TABLE ss_golive (
    business_id   UUID        PRIMARY KEY,
    address       TEXT,
    address_mode  TEXT        CHECK (address_mode IN ('we_buy', 'has_login', 'has_no_login',
                                                      'not_sure')),
    step          TEXT        NOT NULL DEFAULT 'waiting_to_start'
                  CHECK (step IN ('waiting_to_start', 'buying_address', 'waiting_login',
                                  'cannot_login', 'pointing', 'checks_before_live', 'live')),
    step_since    TIMESTAMPTZ NOT NULL DEFAULT now(),
    live_at       TIMESTAMPTZ,
    renews_on     DATE,
    nudged_at     TIMESTAMPTZ,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- The go-live list and the stuck tile: one step, longest in it first.
CREATE INDEX ss_golive_step_idx ON ss_golive (step, step_since);

-- Addresses that renew soon.
CREATE INDEX ss_golive_renews_idx ON ss_golive (renews_on) WHERE renews_on IS NOT NULL;

CREATE TABLE ss_client_roles (
    account_id   UUID        PRIMARY KEY,
    business_id  UUID        NOT NULL,
    role         TEXT        NOT NULL CHECK (role IN ('owner', 'helper')),
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- A client's own people.
CREATE INDEX ss_client_roles_business_idx ON ss_client_roles (business_id);

REVOKE DELETE, TRUNCATE ON TABLE ss_golive FROM ss_app;
REVOKE TRUNCATE ON TABLE ss_client_roles FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_golive',       'Signal Story single community: going live, one row per client website'),
    ('ss_client_roles', 'Signal Story single community: client portal roles (owner or helper)');
