-- Signal Story Phase 3, client accounts: who may sign in to the owner portal, their sessions, and
-- the custodial Nostr key each account posts with.
--
-- ss_client_accounts: one row per business that has a preview. status preview_only is the
-- account a preview created; it becomes active on the first paid payment. A sign-in code goes only
-- to an active account's number. wa_id is the number as WhatsApp digits (27825550142), the spelling
-- ss_stop_list and ss_notices use, so 082 555 0142 and +27825550142 are one account. business_id has
-- no foreign key until the Phase 3 foreign key migration (1290), like ss_notices.business_id.
--   signed_in_at         when the owner first signed in.
--   previews_revoked_at  when the preview links were revoked because of that first sign-in. It is
--                        set only after the revoke succeeded, so a failed revoke is tried again
--                        at the next sign-in.
--
-- ss_portal_sessions: a signed-in browser. token_hash is the sha256 of the 256-bit random cookie
-- value; the value itself is never stored. idle_seconds is the idle expiry in force when the session
-- was made (setting portal.session_idle_minutes); expires_at is the absolute end (setting
-- portal.session_hours). A session is live while revoked_at is null, now < expires_at and now <
-- last_seen_at + idle_seconds.
--
-- ss_portal_keys: the account's custodial Nostr key, made when the account is made. sealed_nsec is
-- the secret key sealed with SS_SECRETS_KEK (nonce then ciphertext, bound to the account id);
-- kek_id says which key sealed it. It is read only to post to the Messages thread, no route returns
-- it, and ss_app can neither change nor delete it.
--
-- COST SHAPE (launch is 5,000 clients; checked at 10 times that, 50,000 accounts, 500,000 sessions):
--   code request   one unique-index probe on ss_client_accounts_wa_id_idx.
--   verify         one probe of that index, one insert into ss_portal_sessions, one update of the
--                  account by primary key, one audit line.
--   every request  ONE statement: an update of ss_portal_sessions by ss_portal_sessions_token_idx
--                  (unique, one row) joined to its account by primary key.
--   sign out       one update by the same index.

CREATE TABLE ss_client_accounts (
    id                   UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id          UUID        NOT NULL,
    wa_id                TEXT        NOT NULL CHECK (wa_id ~ '^[0-9]{6,15}$'),
    status               TEXT        NOT NULL DEFAULT 'preview_only'
                         CHECK (status IN ('preview_only', 'active')),
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    activated_at         TIMESTAMPTZ,
    signed_in_at         TIMESTAMPTZ,
    previews_revoked_at  TIMESTAMPTZ
);

CREATE UNIQUE INDEX ss_client_accounts_business_idx ON ss_client_accounts (business_id);
CREATE UNIQUE INDEX ss_client_accounts_wa_id_idx ON ss_client_accounts (wa_id);

CREATE TABLE ss_portal_sessions (
    id            UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    account_id    UUID        NOT NULL REFERENCES ss_client_accounts (id),
    token_hash    BYTEA       NOT NULL CHECK (octet_length(token_hash) = 32),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_seen_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    idle_seconds  INTEGER     NOT NULL CHECK (idle_seconds > 0),
    expires_at    TIMESTAMPTZ NOT NULL,
    revoked_at    TIMESTAMPTZ
);

CREATE UNIQUE INDEX ss_portal_sessions_token_idx ON ss_portal_sessions (token_hash);
-- Sign an account out everywhere, and find an account's live sessions.
CREATE INDEX ss_portal_sessions_account_idx ON ss_portal_sessions (account_id) WHERE revoked_at IS NULL;

CREATE TABLE ss_portal_keys (
    account_id   UUID        PRIMARY KEY REFERENCES ss_client_accounts (id),
    public_key   TEXT        NOT NULL CHECK (public_key ~ '^[0-9a-f]{64}$'),
    sealed_nsec  BYTEA       NOT NULL CHECK (octet_length(sealed_nsec) > 12),
    kek_id       TEXT        NOT NULL CHECK (char_length(kek_id) BETWEEN 1 AND 64),
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX ss_portal_keys_public_key_idx ON ss_portal_keys (public_key);

-- Accounts and keys are never deleted by the relay; a key never changes.
REVOKE DELETE, TRUNCATE ON TABLE ss_client_accounts FROM ss_app;
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_portal_keys FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_client_accounts', 'Signal Story single community: the owner portal accounts, one per business with a preview'),
    ('ss_portal_sessions', 'Signal Story single community: signed-in portal browsers, stored as a hash of the cookie'),
    ('ss_portal_keys', 'Signal Story single community: each account''s sealed custodial Nostr key');
