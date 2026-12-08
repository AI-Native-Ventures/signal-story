-- Free contacts that have no conversation from the number migration 0074 gave them.
--
-- A contact keeps one number so that replies come from the number the business last used
-- with that person, and a row for a contact that has a number waits while that number is
-- paused. Migration 0074 gave EVERY existing contact the company's then-only number,
-- including contacts nobody had written to yet. When that number is paused, the first
-- message to each of those contacts waits forever while the company's other numbers sit
-- idle with nothing to send.
--
-- A contact has a conversation when a message came in from it, or when a message to it was
-- handed to WhatsApp and may have arrived (sending, sent, delivered, read, unconfirmed).
-- A message that failed never reached the person, so it does not make a conversation.
--
-- Contacts without a conversation lose their number, and so do their rows that are still
-- waiting to go out. The sender then gives each of them the sending number with the fewest
-- new chats today, exactly as it does for a contact that was added after 0074. Rows that
-- were already attempted keep the number they were attempted from: history stays as it was.
--
-- Data only: no column, constraint or index changes, so the desired-state schema is unchanged.

WITH freed AS (
    UPDATE whatsapp_contacts ct
    SET connection_id = NULL
    WHERE ct.connection_id IS NOT NULL
      AND NOT EXISTS (
          SELECT 1
          FROM whatsapp_messages m
          WHERE m.community_id = ct.community_id
            AND m.wa_id = ct.wa_id
            AND (
                m.direction = 'in'
                OR m.state IN ('sending', 'sent', 'delivered', 'read', 'unconfirmed', 'received')
            )
      )
    RETURNING ct.community_id, ct.wa_id
)
UPDATE whatsapp_messages m
SET connection_id = NULL
FROM freed
WHERE m.community_id = freed.community_id
  AND m.wa_id = freed.wa_id
  AND m.connection_id IS NOT NULL
  AND m.direction = 'out'
  AND m.state IN ('held', 'ready', 'queued', 'draft');
