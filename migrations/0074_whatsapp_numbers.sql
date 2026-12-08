-- Several WhatsApp numbers per company (29 Nov 2026).
--
-- Until now a company had exactly one row in `whatsapp_connections`. From here a company has
-- one row per number. Each number carries its own pause state, so one number going RED or
-- losing its token stops only that number. Contacts remember the number they talk to, every
-- message records the number that carried it, and templates belong to a WhatsApp account
-- (WABA), because numbers of different accounts do not share templates.

-- 1. Connections: one row per number.
ALTER TABLE whatsapp_connections DROP CONSTRAINT IF EXISTS whatsapp_connections_pkey;
ALTER TABLE whatsapp_connections DROP CONSTRAINT IF EXISTS whatsapp_connections_community_id_id_key;
ALTER TABLE whatsapp_connections
    ADD PRIMARY KEY (community_id, id),
    ADD UNIQUE (community_id, phone_number_id);

ALTER TABLE whatsapp_connections
    ADD COLUMN owner_paused BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN owner_paused_by BYTEA CHECK (
        owner_paused_by IS NULL OR octet_length(owner_paused_by) = 32
    ),
    ADD COLUMN owner_paused_at TIMESTAMPTZ,
    ADD COLUMN quality_paused BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN meta_paused BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN meta_pause_reason TEXT CHECK (
        meta_pause_reason IS NULL OR char_length(meta_pause_reason) <= 500
    ),
    ADD COLUMN meta_paused_at TIMESTAMPTZ,
    ADD COLUMN token_paused BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN account_health_code TEXT CHECK (
        account_health_code IS NULL OR char_length(account_health_code) BETWEEN 1 AND 64
    ),
    ADD COLUMN account_health_text TEXT CHECK (
        account_health_text IS NULL OR char_length(account_health_text) BETWEEN 1 AND 500
    ),
    ADD COLUMN account_health_at TIMESTAMPTZ,
    ADD COLUMN account_health_resume_requested_at TIMESTAMPTZ,
    ADD COLUMN health_payment BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN health_meta BOOLEAN NOT NULL DEFAULT false,
    ADD COLUMN health_detail TEXT CHECK (health_detail IS NULL OR char_length(health_detail) <= 500);

ALTER TABLE whatsapp_connections
    ADD CONSTRAINT whatsapp_connections_owner_pause_metadata_check
        CHECK (
            (owner_paused AND owner_paused_by IS NOT NULL AND owner_paused_at IS NOT NULL)
            OR (NOT owner_paused AND owner_paused_by IS NULL AND owner_paused_at IS NULL)
        );

-- 2. Move the company-wide quality and system pauses onto the company's single existing
-- number. A pause caused by an expired token (the `token_expired` issue, no account refusal)
-- becomes a token pause; every other automatic pause is a Meta pause and keeps its reason.
UPDATE whatsapp_connections c
SET quality_paused = s.quality_paused,
    meta_paused = s.system_paused
        AND (
            s.account_health_code IS NOT NULL
            OR NOT EXISTS (
                SELECT 1 FROM jsonb_array_elements(s.issues) AS i WHERE i->>'code' = 'token_expired'
            )
        ),
    meta_pause_reason = CASE
        WHEN s.system_paused
             AND (
                 s.account_health_code IS NOT NULL
                 OR NOT EXISTS (
                     SELECT 1 FROM jsonb_array_elements(s.issues) AS i
                     WHERE i->>'code' = 'token_expired'
                 )
             )
            THEN s.system_pause_reason
        ELSE NULL
    END,
    meta_paused_at = CASE
        WHEN s.system_paused AND s.account_health_code IS NOT NULL THEN s.account_health_at
        ELSE NULL
    END,
    token_paused = s.system_paused
        AND s.account_health_code IS NULL
        AND EXISTS (
            SELECT 1 FROM jsonb_array_elements(s.issues) AS i WHERE i->>'code' = 'token_expired'
        ),
    account_health_code = s.account_health_code,
    account_health_text = s.account_health_text,
    account_health_at = s.account_health_at,
    account_health_resume_requested_at = s.account_health_resume_requested_at
FROM whatsapp_settings s
WHERE s.community_id = c.community_id;

-- The number's own issues (quality, disconnected, token) now name their number.
UPDATE whatsapp_settings s
SET issues = (
    SELECT COALESCE(
        jsonb_agg(
            CASE
                WHEN i->>'code' IN
                     ('quality_red', 'quality_yellow', 'number_disconnected', 'token_expired')
                    THEN i || jsonb_build_object('connectionId', c.id::text)
                ELSE i
            END
        ),
        '[]'::jsonb
    )
    FROM jsonb_array_elements(s.issues) AS i
)
FROM whatsapp_connections c
WHERE c.community_id = s.community_id;

-- The company level flags keep only the owner's "pause all". The legacy columns stay in the
-- table (an older relay may still read them while a deploy rolls) but are never written again.
UPDATE whatsapp_settings
SET quality_paused = false,
    system_paused = false,
    system_pause_reason = NULL,
    account_health_code = NULL,
    account_health_text = NULL,
    account_health_at = NULL,
    account_health_resume_requested_at = NULL,
    send_paused = owner_paused,
    pause_reason = CASE WHEN owner_paused THEN 'owner paused' ELSE NULL END;

-- 3. Contacts and messages remember their number. Existing history belongs to the company's
-- single existing number. No foreign key: removing a number clears the contacts that point
-- at it and leaves the message history as it was.
ALTER TABLE whatsapp_contacts ADD COLUMN connection_id UUID;
ALTER TABLE whatsapp_messages ADD COLUMN connection_id UUID;

UPDATE whatsapp_contacts ct
SET connection_id = c.id
FROM whatsapp_connections c
WHERE c.community_id = ct.community_id;

UPDATE whatsapp_messages m
SET connection_id = c.id
FROM whatsapp_connections c
WHERE c.community_id = m.community_id;

-- 4. Templates belong to a WhatsApp account. A company with a connection takes the account of
-- that connection. Cached templates of a company with no connection are only a synced copy of
-- Meta's list; the next connect fetches them again, so they are dropped.
ALTER TABLE whatsapp_templates
    ADD COLUMN waba_id TEXT CHECK (length(waba_id) BETWEEN 1 AND 64);

UPDATE whatsapp_templates t
SET waba_id = c.waba_id
FROM (
    SELECT DISTINCT ON (community_id) community_id, waba_id
    FROM whatsapp_connections
    ORDER BY community_id, created_at, id
) c
WHERE c.community_id = t.community_id;

DELETE FROM whatsapp_templates WHERE waba_id IS NULL;

ALTER TABLE whatsapp_templates ALTER COLUMN waba_id SET NOT NULL;
ALTER TABLE whatsapp_templates DROP CONSTRAINT whatsapp_templates_pkey;
ALTER TABLE whatsapp_templates ADD PRIMARY KEY (community_id, waba_id, name, language);

-- Rows of one number: the pass that picks a number for a due row and the per number counts.
CREATE INDEX whatsapp_messages_connection_new_chat_day
    ON whatsapp_messages (community_id, connection_id, sent_at)
    WHERE new_chat AND sent_at IS NOT NULL;
