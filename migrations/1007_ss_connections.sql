-- Signal Story connections: the 15 outside accounts Signal Story uses, their sealed keys and
-- how each one is doing, plus the alerts raised when one needs a person.
--
-- ss_connections: exactly 15 rows, one per kind, seeded here in board order (the kinds are a
-- CHECK, so a 16th row cannot exist; the order the list shows is fixed in code, not stored).
--   * status: not_connected (no key saved), checking (a key is saved and the last check passed
--     or has failed fewer times than connections.failures_before_attention), healthy (the last
--     check passed) or needs_attention (that many failures in a row).
--   * sealed_secret: the key sealed with AES-256-GCM under SS_SECRETS_KEK, stored as the 12 byte
--     nonce followed by the ciphertext and tag (see `ss::connections::seal_secret`). kek_id names
--     the key that sealed it. secret_last4 is the last four characters of the key, for the
--     screen, and is NULL for a key shorter than eight characters. The key itself is never
--     returned by any route and never logged.
--   * config: non-secret settings for the account (for example the Cloudflare zone).
--   * detail: what the last passing check reported (for example a balance). Never a secret.
--   * settings_version: bumped on every save of a key or config. A check that started before a
--     save has its outcome discarded, so an old key's failure never counts against a new key.
--   * last_checked_at is set when a check is claimed (so two machines, or a click and the
--     scheduler, do not check the same account at once) and again when its outcome is recorded.
--
-- ss_alerts: one open row per thing that needs a person (a connection that needs attention, a
-- computer that is offline). Opened and cleared by code; cleared rows stay as history. Another
-- task may create this table first (1006), so it is created only when missing.
--
-- Cost shape:
--   * The connections list reads all 15 rows (a scan of a 15 row table) and one grouped count
--     over the same 15 rows, in one read-only transaction. Constant work, whatever the history.
--   * The scheduler's due-scan reads the rows whose last check is older than the interval from
--     the partial index ss_connections_check_due (last_checked_at over connected rows) and claims
--     at most 50 of them in one statement. With 15 rows it is under a millisecond; the index keeps
--     it a range scan if the table ever grew.
--   * Recording an outcome is one row lock (primary key), one update and, on a change of state,
--     one alert write and one activity line.

CREATE TABLE ss_connections (
    kind                 TEXT        PRIMARY KEY CHECK (kind IN (
                             'whatsapp_business', 'email_sending', 'payfast', 'outscraper',
                             'logo_dev', 'ai_account', 'github', 'cloudflare',
                             'address_registrar', 'stock_photos', 'website_forms',
                             'facebook_instagram', 'google_business_profile',
                             'uptime_checks', 'file_storage')),
    status               TEXT        NOT NULL DEFAULT 'not_connected'
                             CHECK (status IN ('not_connected', 'checking', 'healthy', 'needs_attention')),
    sealed_secret        BYTEA,
    kek_id               TEXT,
    secret_last4         TEXT        CHECK (secret_last4 IS NULL OR char_length(secret_last4) = 4),
    config               JSONB       NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(config) = 'object'),
    detail               JSONB,
    settings_version     BIGINT      NOT NULL DEFAULT 0,
    last_checked_at      TIMESTAMPTZ,
    last_ok_at           TIMESTAMPTZ,
    consecutive_failures INTEGER     NOT NULL DEFAULT 0 CHECK (consecutive_failures >= 0),
    last_error_code      TEXT,
    connected_by         UUID        REFERENCES ss_admins(id),
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- A sealed key always comes with the id of the key that sealed it.
    CONSTRAINT ss_connections_secret_has_kek CHECK ((sealed_secret IS NULL) = (kek_id IS NULL))
);

-- The scheduler's due-scan: connected rows in order of last check (never checked first).
CREATE INDEX ss_connections_check_due
    ON ss_connections (last_checked_at NULLS FIRST)
    WHERE status <> 'not_connected';

-- A row is a standing record of an account: it is never deleted, only disconnected by a later task.
REVOKE DELETE ON TABLE ss_connections FROM ss_app;

INSERT INTO ss_connections (kind) VALUES
    ('whatsapp_business'), ('email_sending'), ('payfast'), ('outscraper'), ('logo_dev'),
    ('ai_account'), ('github'), ('cloudflare'), ('address_registrar'), ('stock_photos'),
    ('website_forms'), ('facebook_instagram'), ('google_business_profile'), ('uptime_checks'),
    ('file_storage');

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_connections', 'Signal Story is a single community; the 15 outside accounts and their sealed keys')
ON CONFLICT (table_name) DO NOTHING;

-- Ruling R121: the one definition of ss_alerts. Migrations 1006 (P1-T14) and 1007 (P1-T15) carry this
-- block byte for byte (both may run first on a database), and schema/schema.sql carries it once.
CREATE TABLE IF NOT EXISTS ss_alerts (
    id          UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    kind        TEXT        NOT NULL CHECK (char_length(kind) BETWEEN 1 AND 64),
    target      TEXT        NOT NULL CHECK (char_length(target) BETWEEN 1 AND 200),
    detail      JSONB       NOT NULL DEFAULT '{}'::jsonb,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    cleared_at  TIMESTAMPTZ
);

CREATE UNIQUE INDEX IF NOT EXISTS ss_alerts_one_open
    ON ss_alerts (kind, target)
    WHERE cleared_at IS NULL;

REVOKE DELETE ON TABLE ss_alerts FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_alerts', 'Signal Story is a single community; raised and cleared alerts')
ON CONFLICT (table_name) DO NOTHING;
