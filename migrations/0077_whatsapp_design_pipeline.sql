-- Design pipeline (30 Nov 2026): four pipeline stages a person or the designer agent sets, and
-- the brief and run state that goes with them. All additive; apps and rows that predate it keep
-- working.
--
-- manual_stage gains 'approved_for_design', 'design_ready', 'ready_to_show' and 'shown'.
--
-- The brief (written with the stage in ONE statement):
--   design_note, design_links (0 to 8 addresses), design_designer (the agent that designs).
-- The design run:
--   design_requested_at, design_started_at (the claim), design_attempts (claims so far),
--   design_failed_reason, design_notified_at and design_mentions (how often the designer was
--   told, so the relay stops after three tries), design_canvas_url, design_ready_at.
-- The approval and hosting run:
--   design_approved_at/by, design_host_started_at (the claim), design_host_attempts,
--   design_host_failed_reason, design_host_notified_at, design_host_mentions, design_site_url,
--   design_hosted_at.
-- A notice that still has to reach Outreach (so a failed post is retried, never lost):
--   design_notice, design_notice_tries, design_notice_at.
ALTER TABLE whatsapp_contacts
    DROP CONSTRAINT whatsapp_contacts_manual_stage_check;

ALTER TABLE whatsapp_contacts
    ADD CONSTRAINT whatsapp_contacts_manual_stage_check CHECK (
        manual_stage IS NULL OR manual_stage IN
            ('contacted', 'replied', 'wants_call', 'approved_for_design', 'design_ready',
             'ready_to_show', 'shown', 'ready_to_call', 'call_booked', 'quote_sent', 'client',
             'no_thanks')
    ),
    ADD COLUMN design_note TEXT CHECK (
        design_note IS NULL OR char_length(design_note) BETWEEN 1 AND 4000
    ),
    ADD COLUMN design_links TEXT[] NOT NULL DEFAULT '{}' CHECK (
        cardinality(design_links) <= 8
    ),
    ADD COLUMN design_designer BYTEA CHECK (
        design_designer IS NULL OR octet_length(design_designer) = 32
    ),
    ADD COLUMN design_requested_at TIMESTAMPTZ,
    ADD COLUMN design_started_at TIMESTAMPTZ,
    ADD COLUMN design_attempts INTEGER NOT NULL DEFAULT 0 CHECK (design_attempts >= 0),
    ADD COLUMN design_failed_reason TEXT CHECK (
        design_failed_reason IS NULL OR char_length(design_failed_reason) BETWEEN 1 AND 500
    ),
    ADD COLUMN design_notified_at TIMESTAMPTZ,
    ADD COLUMN design_mentions INTEGER NOT NULL DEFAULT 0 CHECK (design_mentions >= 0),
    ADD COLUMN design_canvas_url TEXT CHECK (
        design_canvas_url IS NULL OR char_length(design_canvas_url) BETWEEN 1 AND 500
    ),
    ADD COLUMN design_ready_at TIMESTAMPTZ,
    ADD COLUMN design_approved_at TIMESTAMPTZ,
    ADD COLUMN design_approved_by BYTEA CHECK (
        design_approved_by IS NULL OR octet_length(design_approved_by) = 32
    ),
    ADD COLUMN design_host_started_at TIMESTAMPTZ,
    ADD COLUMN design_host_attempts INTEGER NOT NULL DEFAULT 0 CHECK (design_host_attempts >= 0),
    ADD COLUMN design_host_failed_reason TEXT CHECK (
        design_host_failed_reason IS NULL OR char_length(design_host_failed_reason) BETWEEN 1 AND 500
    ),
    ADD COLUMN design_host_notified_at TIMESTAMPTZ,
    ADD COLUMN design_host_mentions INTEGER NOT NULL DEFAULT 0 CHECK (design_host_mentions >= 0),
    ADD COLUMN design_site_url TEXT CHECK (
        design_site_url IS NULL OR char_length(design_site_url) BETWEEN 1 AND 500
    ),
    ADD COLUMN design_hosted_at TIMESTAMPTZ,
    ADD COLUMN design_notice TEXT CHECK (
        design_notice IS NULL OR design_notice IN
            ('design_ready', 'design_failed', 'site_live', 'design_host_failed')
    ),
    ADD COLUMN design_notice_tries INTEGER NOT NULL DEFAULT 0 CHECK (design_notice_tries >= 0),
    ADD COLUMN design_notice_at TIMESTAMPTZ;

-- The reconciler looks for runs that wait on the designer or on a notice. Both are tiny
-- partial indexes: almost every contact is in neither state.
CREATE INDEX whatsapp_contacts_design_open_idx
    ON whatsapp_contacts (design_requested_at, wa_id)
    WHERE manual_stage = 'approved_for_design' AND design_failed_reason IS NULL;
CREATE INDEX whatsapp_contacts_design_host_open_idx
    ON whatsapp_contacts (design_approved_at, wa_id)
    WHERE manual_stage = 'design_ready' AND design_approved_at IS NOT NULL
      AND design_host_failed_reason IS NULL;
CREATE INDEX whatsapp_contacts_design_notice_idx
    ON whatsapp_contacts (design_notice_at, wa_id)
    WHERE design_notice IS NOT NULL;
