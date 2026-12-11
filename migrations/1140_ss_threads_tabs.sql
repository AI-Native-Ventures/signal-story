-- Signal Story Phase 2, P2-T25 (its own migration block, 1140 to 1144): what the Messages tabs and
-- the message index need on top of migration 1105.
--
--   * ss_threads.last_heard_at: when the owner last wrote to us, or when the thread began while the
--     owner has not written yet. The Quiet tab is "nobody heard from the owner for N hours", read
--     against the Clock, so it is a time and not a flag; every other tab is a flag.
--   * ss_threads.with_entrepreneur: true while an entrepreneur is an active participant of the
--     thread. Kept in step with ss_thread_participants by threads::add_participant and
--     remove_participant, so the "With entrepreneurs" tab and its count never probe the
--     participants table per row.
--   * ss_messages: one row per WhatsApp message and per Nostr event. The sender and the inbound
--     adapter each index what they handle, so a retry or a replayed webhook must not index twice.
--   * ss_thread_participants: an entrepreneur's threads (Phase 5 "my clients") by participant.
--
-- The tabs partition every thread, first match wins:
--   Needs you         needs_you
--   With entrepreneurs  with_entrepreneur
--   Quiet             last_heard_at at or before now minus outreach.ignored_hours (72)
--   Agents answering  everything else
--
-- COST SHAPE (checked at 300,000 threads and 3,000,000 messages, ten times launch):
--   a tab page            keyset on (last_message_at DESC, id DESC) over the partial index of its tab,
--                         stops at LIMIT. Quiet and Agents answering share ss_threads_open_idx and
--                         filter on last_heard_at, which the index carries as its third key column, so the filter
--                         never touches the heap.
--   the four tab counts   one pass over ss_threads (one grouped query with FILTER clauses).
--   indexing one message  one probe of ss_threads_business_unique, one insert (two unique probes),
--                         one update of the thread row.

ALTER TABLE ss_threads
    ADD COLUMN last_heard_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    ADD COLUMN with_entrepreneur BOOLEAN     NOT NULL DEFAULT false;

-- Threads that exist already (dev and canary): the owner's last word is their latest incoming
-- message, or the start of the thread when they never wrote; the flag follows the active
-- entrepreneur participants. One pass over the messages and one over the participants, joined by
-- thread id (set based, no per-thread subquery).
UPDATE ss_threads SET last_heard_at = created_at;

UPDATE ss_threads t
   SET last_heard_at = m.last_in
  FROM (SELECT thread_id, max(created_at) AS last_in
          FROM ss_messages WHERE direction = 'in' GROUP BY thread_id) m
 WHERE m.thread_id = t.id;

UPDATE ss_threads
   SET with_entrepreneur = true
 WHERE id IN (SELECT thread_id FROM ss_thread_participants
               WHERE participant_kind = 'entrepreneur' AND removed_at IS NULL);

CREATE INDEX ss_threads_with_entrepreneur_idx
    ON ss_threads (last_message_at DESC, id DESC) WHERE with_entrepreneur AND NOT needs_you;
CREATE INDEX ss_threads_open_idx
    ON ss_threads (last_message_at DESC, id DESC, last_heard_at)
    WHERE NOT needs_you AND NOT with_entrepreneur;

CREATE UNIQUE INDEX ss_messages_whatsapp_message_idx
    ON ss_messages (whatsapp_message_id) WHERE whatsapp_message_id IS NOT NULL;
CREATE UNIQUE INDEX ss_messages_nostr_event_idx
    ON ss_messages (nostr_event_id) WHERE nostr_event_id IS NOT NULL;

CREATE INDEX ss_thread_participants_active_idx
    ON ss_thread_participants (participant_kind, participant_id) WHERE removed_at IS NULL;
