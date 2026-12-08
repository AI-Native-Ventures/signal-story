-- The daily cap on new chats belongs to each WhatsApp number (30 Nov 2026).
--
-- Until now one cap covered the company and was spread over its numbers. Each number now has
-- its own cap, its own pacing and its own count for the day, so a number can say how many new
-- chats it has left. Every existing number starts at the cap its company had; a number added
-- later starts at 30.
ALTER TABLE whatsapp_connections
    ADD COLUMN daily_new_chat_cap INTEGER NOT NULL DEFAULT 30
        CHECK (daily_new_chat_cap BETWEEN 0 AND 1000);

UPDATE whatsapp_connections c
SET daily_new_chat_cap = s.daily_new_chat_cap
FROM whatsapp_settings s
WHERE s.community_id = c.community_id;
