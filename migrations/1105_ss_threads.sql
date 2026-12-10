-- Signal Story Phase 2, conversations: one thread per business (ss_threads), who may see it besides
-- the admins who read every thread (ss_thread_participants), and every message in it (ss_messages).
--
-- A message here is the record the Messages screen reads. The WhatsApp row Colony sends or receives
-- is whatsapp_messages; whatsapp_message_id points at it (a plain uuid, Colony's key is composite).
-- nostr_event_id is the event of the same message in the relay, when there is one. A body is the
-- owner's or an admin's own words: it is stored as text and shown as text, never run.
--
-- Admins with the SeeHomePipelineNeeds permission read every thread without a participant row.
-- Participants are the people and agents added to one thread on top of that. A removed participant
-- keeps its row (removed_at), so re-adding is an update of the same key.
--
-- COST SHAPE (launch is 50,000 threads and 300,000 messages; checked at 10 times that, with
-- 3,000,000 messages):
--   ss_threads              one row per business. The inbox is keyset on (last_message_at, id), the
--                           "needs you" and "unanswered" tabs each read their own partial index, and
--                           the tab counts are index only.
--   ss_messages             one thread page is a range of (thread_id, created_at DESC, id DESC) that
--                           stops at LIMIT whatever the table size.
--   ss_thread_participants  a handful per thread, read by primary key range (thread_id).

CREATE TABLE ss_threads (
    id                    UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id           UUID        NOT NULL REFERENCES ss_businesses (id),
    nostr_root_event_id   TEXT,
    last_message_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    unanswered            BOOLEAN     NOT NULL DEFAULT false,
    needs_you             BOOLEAN     NOT NULL DEFAULT false,
    flagged_by_stop       BOOLEAN     NOT NULL DEFAULT false,
    created_at            TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- One thread per business.
    CONSTRAINT ss_threads_business_unique UNIQUE (business_id)
);

-- The inbox, newest message first, keyset.
CREATE INDEX ss_threads_recent_idx ON ss_threads (last_message_at DESC, id DESC);
-- The tabs: threads that need an admin, and threads waiting for an answer.
CREATE INDEX ss_threads_needs_you_idx ON ss_threads (last_message_at DESC, id DESC) WHERE needs_you;
CREATE INDEX ss_threads_unanswered_idx ON ss_threads (last_message_at DESC, id DESC) WHERE unanswered;

CREATE TABLE ss_thread_participants (
    thread_id         UUID        NOT NULL REFERENCES ss_threads (id),
    participant_kind  TEXT        NOT NULL CHECK (participant_kind IN ('agent', 'entrepreneur', 'client_owner')),
    participant_id    TEXT        NOT NULL CHECK (participant_id <> ''),
    added_by          TEXT,
    added_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    removed_at        TIMESTAMPTZ,
    PRIMARY KEY (thread_id, participant_kind, participant_id)
);

CREATE TABLE ss_messages (
    id                    UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    thread_id             UUID        NOT NULL REFERENCES ss_threads (id),
    business_id           UUID        NOT NULL REFERENCES ss_businesses (id),
    direction             TEXT        NOT NULL CHECK (direction IN ('out', 'in')),
    channel               TEXT        NOT NULL CHECK (channel IN ('whatsapp', 'app', 'notice')),
    sender_kind           TEXT        NOT NULL
                          CHECK (sender_kind IN ('agent', 'admin', 'owner', 'entrepreneur', 'system')),
    sender_id             TEXT,
    body                  TEXT        NOT NULL,
    template_name         TEXT,
    whatsapp_message_id   UUID,
    nostr_event_id        TEXT,
    intent                TEXT,
    summary               TEXT,
    created_at            TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- One thread page, newest first, keyset.
CREATE INDEX ss_messages_thread_idx ON ss_messages (thread_id, created_at DESC, id DESC);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_threads',             'Signal Story single community: one conversation per business'),
    ('ss_thread_participants', 'Signal Story single community: who may see a thread besides the admins'),
    ('ss_messages',            'Signal Story single community: messages in a conversation');
