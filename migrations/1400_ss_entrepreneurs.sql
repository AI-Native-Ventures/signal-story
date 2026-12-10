-- Signal Story Phase 5, entrepreneurs: who they are, how they applied, what they signed, how they
-- sign in to the portal and the bank details they give before their first payout.
--
-- business_id columns in migrations 1400 to 1406 are plain uuids with no foreign key: Phase 2's
-- ss_businesses may not exist on every branch these files are built on. MIGRATION 1407 IS
-- RESERVED for the cross-phase foreign keys (a later task, P5-T36, adds them NOT VALID and then
-- validates them). Ids that point at Phase 5's own tables (entrepreneurs, applications,
-- calls) do have keys. Ids of admins (who approved, who decided) point at ss_admins.
--
-- Every enum is text with a check. Times are timestamptz; calendar days are date and mean the
-- Africa/Johannesburg day. Money does not appear in this file.
--
-- COST SHAPE (launch is 50 entrepreneurs; the checks run at 200, ten times the 20 we expect to
-- be active):
--   ss_entrepreneurs   one row per person who ever applied: a few hundred. Read by primary key,
--                      by cell (unique, portal sign-in), by link_slug (unique, every client start
--                      link) and in keyset pages by status (ss_entrepreneurs_status_idx).
--   ss_applications    one row per entrepreneur, read by entrepreneur_id (unique).
--   ss_team_sessions   a few live rows per person; read by token_hash (unique, every portal
--                      request: one index probe) and listed by entrepreneur_id.
--   ss_entrepreneur_bank  one row per person who has reached a payout, read by primary key.
--
-- The app role (ss_app) reads, inserts and changes these rows. It cannot delete people,
-- applications or agreement texts, and cannot change or delete a signature or an agreement
-- version (what a person signed must stay exactly what they saw). 1002's default privileges
-- would give it more, so the REVOKEs below state the rule for each table.

CREATE TABLE ss_entrepreneurs (
    id                      UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    name                    TEXT        NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 100),
    -- E.164, with the plus sign. The one sign-in identity of the portal.
    cell                    TEXT        NOT NULL UNIQUE CHECK (cell ~ '^\+[1-9][0-9]{6,14}$'),
    cell_confirmed_at       TIMESTAMPTZ,
    area                    TEXT,
    speaks                  TEXT[]      NOT NULL DEFAULT '{}',
    hours_per_week          TEXT        CHECK (hours_per_week IN ('under_10', '10_to_20', 'over_20')),
    -- 1 is Monday and 7 is Sunday.
    work_days               SMALLINT[]  NOT NULL DEFAULT '{}'
                            CHECK (work_days <@ ARRAY[1, 2, 3, 4, 5, 6, 7]::SMALLINT[]),
    day_parts               TEXT[]      NOT NULL DEFAULT '{}',
    language                TEXT        NOT NULL DEFAULT 'en' CHECK (language IN ('en', 'fr')),
    photo_media_id          UUID,
    -- The slug in the start link a client opens (attribution reads it).
    link_slug               TEXT        UNIQUE CHECK (char_length(link_slug) BETWEEN 1 AND 64),
    status                  TEXT        NOT NULL DEFAULT 'applied'
                            CHECK (status IN ('applied', 'waiting', 'declined', 'approved', 'trial',
                                              'active', 'on_break', 'paused', 'left')),
    source                  TEXT        NOT NULL DEFAULT 'apply_page'
                            CHECK (source IN ('apply_page', 'invite', 'entrepreneur')),
    source_entrepreneur_id  UUID        REFERENCES ss_entrepreneurs (id),
    invited_by              UUID        REFERENCES ss_admins (id),
    skip_voice              BOOLEAN     NOT NULL DEFAULT false,
    skip_waiting            BOOLEAN     NOT NULL DEFAULT false,
    approved_by             UUID        REFERENCES ss_admins (id),
    approved_at             TIMESTAMPTZ,
    active_from             TIMESTAMPTZ,
    left_at                 TIMESTAMPTZ,
    leave_reason            TEXT,
    apply_again_from        DATE,
    notify_whatsapp         BOOLEAN     NOT NULL DEFAULT true,
    tips_seen               TEXT[]      NOT NULL DEFAULT '{}',
    created_at              TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- The People list and the Applications list: one status, newest first, keyset paged.
CREATE INDEX ss_entrepreneurs_status_idx
    ON ss_entrepreneurs (status, created_at DESC, id DESC);

CREATE TABLE ss_applications (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL UNIQUE REFERENCES ss_entrepreneurs (id),
    voice_media_id   UUID,
    voice_seconds    INTEGER     CHECK (voice_seconds >= 0),
    peaks            JSONB,
    -- The words the phone's speech recognition produced. Null means "not scored yet".
    transcript       TEXT,
    rating           TEXT        CHECK (rating IN ('strong', 'fair', 'weak')),
    checks           JSONB,
    answers          JSONB       NOT NULL DEFAULT '{}'::jsonb,
    decision         TEXT        CHECK (decision IN ('approve', 'waiting_list', 'decline')),
    decided_by       UUID        REFERENCES ss_admins (id),
    decided_at       TIMESTAMPTZ,
    decline_reason   TEXT,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_applications_decision_is_dated CHECK ((decision IS NULL) = (decided_at IS NULL))
);

CREATE TABLE ss_agreement_versions (
    version     INTEGER     PRIMARY KEY CHECK (version >= 1),
    lines       JSONB       NOT NULL,
    changed_by  UUID        REFERENCES ss_admins (id),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE ss_agreement_signatures (
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    version          INTEGER     NOT NULL REFERENCES ss_agreement_versions (version),
    signed_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- What proved it was them: the id of the confirmed code check, never the code.
    evidence         JSONB       NOT NULL,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (entrepreneur_id, version)
);

CREATE TABLE ss_team_sessions (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    -- SHA-256 of the cookie token. The token itself is never stored.
    token_hash       BYTEA       NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    last_seen_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at       TIMESTAMPTZ NOT NULL,
    revoked_at       TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_team_sessions_live_idx
    ON ss_team_sessions (entrepreneur_id)
    WHERE revoked_at IS NULL;

-- Bank and ID details are sealed (AES-256-GCM, key id in kek_id) before they reach this table and
-- are never logged or returned; screens show account_last4 at most.
CREATE TABLE ss_entrepreneur_bank (
    entrepreneur_id    UUID        PRIMARY KEY REFERENCES ss_entrepreneurs (id),
    name_on_id_sealed  BYTEA       NOT NULL,
    id_number_sealed   BYTEA       NOT NULL,
    bank               TEXT        NOT NULL,
    account_sealed     BYTEA       NOT NULL,
    account_last4      TEXT        NOT NULL CHECK (char_length(account_last4) BETWEEN 1 AND 4),
    kek_id             TEXT        NOT NULL,
    saved_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);

REVOKE DELETE, TRUNCATE ON TABLE ss_entrepreneurs, ss_applications FROM ss_app;
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_agreement_versions, ss_agreement_signatures FROM ss_app;
REVOKE TRUNCATE ON TABLE ss_team_sessions, ss_entrepreneur_bank FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_entrepreneurs',        'Signal Story single community: the people who bring in and look after clients'),
    ('ss_applications',         'Signal Story single community: one application per entrepreneur'),
    ('ss_agreement_versions',   'Signal Story single community: the agreement text, one row per version'),
    ('ss_agreement_signatures', 'Signal Story single community: who signed which agreement version'),
    ('ss_team_sessions',        'Signal Story single community: entrepreneur portal sign-ins'),
    ('ss_entrepreneur_bank',    'Signal Story single community: sealed bank details for payouts');
