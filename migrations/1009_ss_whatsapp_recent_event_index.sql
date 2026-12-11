-- Signal Story connections: the WhatsApp health check asks "did a verified webhook event arrive for
-- this number in the last 24 hours" (an inbound message or a delivery status).
--
-- COST SHAPE. whatsapp_messages is Colony's message log: one row per message, written by the
-- webhook handler and the sender, shared by every part of the product. It is the biggest table in
-- the database (3,000,000 rows is the size this was measured at). The check runs every 15 minutes
-- for each connected number and asks one question per number. Without an index that question reads
-- the whole company's message log once per silent number (a silent number is the case that matters:
-- nothing stops the scan early).
--
-- This index holds only the rows that count as webhook events (state received, delivered or read),
-- ordered by (company, number, updated_at), so the question is one index probe per number: the
-- newest event of that number is the first entry past the 24 hour mark, or there is none. The
-- query shape that uses it (set-based, all numbers in one statement) is in
-- crates/buzz-relay/src/ss/connections/whatsapp.rs (RECENT_EVENTS_SQL).
--
-- WRITE COST. Only the rows that reach one of the three states enter the index, and the sender's
-- own queue states (queued, sending, sent, failed) never touch it. An inbound message is one extra
-- index entry; a status update that moves a row into delivered or read is one more.
--
-- LOCKING. A plain CREATE INDEX blocks writes to whatsapp_messages while it builds. The partial
-- index is small (it skips every outbound queue state) and builds in seconds at 3,000,000 rows, but
-- the live row count was not read for this change: run it in a quiet minute.

CREATE INDEX IF NOT EXISTS whatsapp_messages_connection_recent_event
    ON whatsapp_messages (community_id, connection_id, updated_at)
    WHERE state IN ('received', 'delivered', 'read');
