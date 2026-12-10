-- Signal Story Phase 6, the agent browser: the sites an agent may use, and what trust each site has
-- earned.
--
-- ss_browser_sites       one row per site on the Sites and sign-ins board. Seeded with the six sites
--                        the board draws. A site that needs a sign-in carries who it is signed in as and
--                        a health word the Mac reports; the Mac keeps the sign-in itself, on that
--                        computer, locked. NO table or column here may hold a secret (a password, a
--                        key, a code or a cookie): a schema test fails on any column of any
--                        ss_browser_* table whose name says so.
-- ss_browser_site_trust  what trust covers on a site, for every client (business_id NULL) or for one
--                        client. scope is what the board's "Only for" choice says. The count of clean
--                        approvals and when trust was earned live here too, so the board reads one row.
--
-- Narrowing trust narrows everything inside it (see the API); the table only stores the rows.
--
-- may_buy marks the one site (the address registrar) where an agent may buy from the prepaid
-- balance; it is set by this seed only, no API writes it.
--
-- COST SHAPE (10x: 60 sites, 60 site rows and at most 5,000 per-client trust rows):
--   GET sites      two small statements: all sites (tens of rows, ordered by position), then the
--                  site-level trust rows (business_id IS NULL, at most one per site). No per-site query.
--   PUT, POST health, trust-scope: primary key probes and writes on one or all of the tens of sites.
--   Per-client trust rows are read by (site_id, business_id) primary-key-style unique index only.

CREATE TABLE ss_browser_sites (
    id                TEXT        PRIMARY KEY CHECK (id ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND char_length(id) <= 60),
    label             TEXT        NOT NULL CHECK (char_length(btrim(label)) BETWEEN 1 AND 100),
    address           TEXT        CHECK (address IS NULL OR
                          (char_length(address) >= 1 AND char_length(address) <= 253 AND address = lower(btrim(address)))),
    needs_sign_in     BOOLEAN     NOT NULL,
    signed_in_as      TEXT        CHECK (signed_in_as IS NULL OR char_length(signed_in_as) BETWEEN 1 AND 100),
    sign_in           TEXT        CHECK (sign_in IN ('good', 'needs_attention', 'not_signed_in')),
    health_at         TIMESTAMPTZ,
    used_by           TEXT[]      NOT NULL DEFAULT '{}',
    agents_may        TEXT        NOT NULL CHECK (agents_may IN
                          ('read_only', 'prepare_you_approve', 'buy_from_balance')),
    may_buy           BOOLEAN     NOT NULL DEFAULT false,
    hourly_limit      INTEGER     CHECK (hourly_limit IS NULL OR hourly_limit BETWEEN 1 AND 10000),
    position          INTEGER     NOT NULL CHECK (position >= 0),
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_browser_sites_no_sign_in_is_read_only CHECK (needs_sign_in OR agents_may = 'read_only'),
    CONSTRAINT ss_browser_sites_only_a_buying_site_buys CHECK (agents_may <> 'buy_from_balance' OR may_buy),
    CONSTRAINT ss_browser_sites_no_sign_in_no_sign_in_state CHECK (needs_sign_in OR (signed_in_as IS NULL AND sign_in IS NULL))
);

CREATE UNIQUE INDEX ss_browser_sites_position_idx ON ss_browser_sites (position, id);

-- One row per host: two rows for one host could carry different hourly limits and the broker
-- could not tell which governs. Hosts are stored lower case (the CHECK above).
CREATE UNIQUE INDEX ss_browser_sites_address_idx ON ss_browser_sites (address) WHERE address IS NOT NULL;

-- The three signed-in sites and Google Maps have one host each. A lead's own website and our own
-- previews and live sites are families of hosts, so they have no single address (NULL).
INSERT INTO ss_browser_sites
    (id, label, address, needs_sign_in, signed_in_as, sign_in, used_by, agents_may, may_buy, hourly_limit, position)
VALUES
    ('meta',            'Meta Business Suite',                      'business.facebook.com', true,  'Signal Story', 'good',
        '{publisher}',          'prepare_you_approve', false, 20,   0),
    ('google-business', 'Google Business Profile',                  'business.google.com', true,  'Signal Story', 'good',
        '{success}',            'prepare_you_approve', false, 10,   1),
    ('registrar',       'Address registrar',                        'domains.co.za', true,  'Signal Story', 'good',
        '{designer}',           'buy_from_balance',    true,  5,    2),
    ('lead-pages',      'A lead''s website and public Facebook page', NULL, false, NULL, NULL,
        '{scout,designer}',     'read_only',           false, 60,   3),
    ('maps',            'Google Maps',                              'maps.google.com', false, NULL, NULL,
        '{scout}',              'read_only',           false, 60,   4),
    ('own-sites',       'Our own previews and live websites',       NULL, false, NULL, NULL,
        '{designer}',           'read_only',           false, NULL, 5);

CREATE TABLE ss_browser_site_trust (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    site_id          TEXT        NOT NULL REFERENCES ss_browser_sites (id),
    business_id      UUID,
    scope            TEXT        NOT NULL DEFAULT 'scheduling' CHECK (scope IN ('scheduling', 'anything')),
    clean_approvals  INTEGER     NOT NULL DEFAULT 0 CHECK (clean_approvals >= 0),
    trusted_at       TIMESTAMPTZ,
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- One row for the whole site, and at most one for each client on it.
CREATE UNIQUE INDEX ss_browser_site_trust_site_idx
    ON ss_browser_site_trust (site_id)
    WHERE business_id IS NULL;

CREATE UNIQUE INDEX ss_browser_site_trust_client_idx
    ON ss_browser_site_trust (site_id, business_id)
    WHERE business_id IS NOT NULL;

-- A site and its trust are history: changed, never deleted.
REVOKE DELETE ON TABLE ss_browser_sites, ss_browser_site_trust FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_browser_sites',      'Signal Story single community: the sites an agent may use in the browser'),
    ('ss_browser_site_trust', 'Signal Story single community: what trust covers on a site');
