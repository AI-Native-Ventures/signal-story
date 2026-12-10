-- Signal Story admin invites: one row per person an admin has invited.
--
-- email is stored lower case (a CHECK refuses anything else; no citext, see 1004) and is unique,
-- so there is one invite row per address: inviting the same person again replaces the row's token
-- and expiry (the invite routes do that in one upsert). token_hash is the SHA-256 of the 32 byte
-- invite token; only the hash is stored, so a database reader cannot accept an invite. An invite
-- lives 7 days (expires_at) and is single use (accepted_at is set when it is accepted).
-- role is the role the new admin gets (see `buzz_core::ss::roles`).
--
-- ss_app cannot DELETE these rows (an invite is history: who invited whom, and when). 1002's
-- default privileges grant DELETE on every new table; take it back here, as 1004 does.
--
-- Cost shape: the invite routes look a row up by token_hash (unique index) or by email (unique
-- index): one index probe each. A handful of invites a year.

CREATE TABLE ss_admin_invites (
    id           UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    email        TEXT        NOT NULL UNIQUE CHECK (email = lower(email) AND char_length(email) <= 254),
    role         TEXT        NOT NULL CHECK (role IN ('everything', 'run_the_day', 'see_money')),
    token_hash   BYTEA       NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    invited_by   UUID        NOT NULL REFERENCES ss_admins(id),
    expires_at   TIMESTAMPTZ NOT NULL,
    accepted_at  TIMESTAMPTZ,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

REVOKE DELETE ON TABLE ss_admin_invites FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_admin_invites', 'Signal Story is a single community; invitations to become an admin');
