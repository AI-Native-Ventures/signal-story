-- Signal Story Phase 6, language: the English gloss of a message.
--
-- Nothing here stores who speaks French. A client's choice is ss_client_prefs.language (Phase 4)
-- and an entrepreneur's is ss_entrepreneurs.language (Phase 5); Phase 6 only reads them. The
-- server does no AI and does not detect a language: a message is taken to be written in its
-- sender's chosen language. A Support job (P6-T33) writes the English text, and the Messages
-- screen shows it with the original beside it.
--
-- One row per message at most. `english` is NULL while the job has not finished (the screen then
-- shows the original only), and stays NULL for a message written in English: the row only says
-- which language the message was taken to be in, and the original is the English.
--
-- The text is the agent's own words: it is stored and shown as text, never run. The relay does
-- not parse it.
--
-- COST SHAPE (launch is 300,000 messages, 10 times that is 3,000,000, and only French ones have
-- a row, so at most that many): a read is by message id, at most 50 ids a call, joined to
-- ss_messages by its primary key: 50 probes of two primary key indexes, whatever the table
-- sizes. A write is one upsert by primary key. Nothing scans either table.

CREATE TABLE ss_message_gloss (
    message_id  UUID        PRIMARY KEY REFERENCES ss_messages (id),
    lang        TEXT        NOT NULL CHECK (lang IN ('en', 'fr')),
    english     TEXT        CHECK (english IS NULL OR char_length(english) BETWEEN 1 AND 20000),
    job_id      UUID        REFERENCES ss_agent_jobs (id),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Rows can be rewritten (a gloss is run again) but never removed by the app role.
REVOKE DELETE, TRUNCATE ON TABLE ss_message_gloss FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_message_gloss', 'Signal Story single community: the English reading of a French message');
