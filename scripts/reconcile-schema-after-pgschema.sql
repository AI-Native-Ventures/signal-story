-- Reconcile schema details that pgschema does not preserve.
--
-- pgschema reconciles DDL, but it does not execute seed DML or preserve every
-- table storage parameter from schema/schema.sql. It also currently emits
-- partition children as standalone CREATE TABLE statements. Every pgschema
-- apply caller must run this idempotent script so fresh bootstraps converge on
-- the same live database contract as migration-managed databases.

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'events'::regclass
          AND inhrelid = 'events_p_past'::regclass
    ) THEN
        -- pgschema may copy parent triggers onto standalone children. Drop
        -- those copies before ATTACH; PostgreSQL recreates inherited parent
        -- triggers while attaching and rejects same-named child triggers.
        DROP TRIGGER IF EXISTS events_enqueue_push_match ON events_p_past;
        DROP TRIGGER IF EXISTS events_refresh_channel_ttl ON events_p_past;
        DROP TRIGGER IF EXISTS events_created_at_floor ON events_p_past;
        DROP TRIGGER IF EXISTS community_write_fence_events ON events_p_past;
        DROP TRIGGER IF EXISTS trg_events_guard_channel_roster_snapshot ON events_p_past;
        ALTER TABLE events ATTACH PARTITION events_p_past
            FOR VALUES FROM (MINVALUE) TO ('2026-01-01');
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'events'::regclass
          AND inhrelid = 'events_p2026_01'::regclass
    ) THEN
        DROP TRIGGER IF EXISTS events_enqueue_push_match ON events_p2026_01;
        DROP TRIGGER IF EXISTS events_refresh_channel_ttl ON events_p2026_01;
        DROP TRIGGER IF EXISTS events_created_at_floor ON events_p2026_01;
        DROP TRIGGER IF EXISTS community_write_fence_events ON events_p2026_01;
        DROP TRIGGER IF EXISTS trg_events_guard_channel_roster_snapshot ON events_p2026_01;
        ALTER TABLE events ATTACH PARTITION events_p2026_01
            FOR VALUES FROM ('2026-01-01') TO ('2026-02-01');
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'events'::regclass
          AND inhrelid = 'events_p2026_02'::regclass
    ) THEN
        DROP TRIGGER IF EXISTS events_enqueue_push_match ON events_p2026_02;
        DROP TRIGGER IF EXISTS events_refresh_channel_ttl ON events_p2026_02;
        DROP TRIGGER IF EXISTS events_created_at_floor ON events_p2026_02;
        DROP TRIGGER IF EXISTS community_write_fence_events ON events_p2026_02;
        DROP TRIGGER IF EXISTS trg_events_guard_channel_roster_snapshot ON events_p2026_02;
        ALTER TABLE events ATTACH PARTITION events_p2026_02
            FOR VALUES FROM ('2026-02-01') TO ('2026-03-01');
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'events'::regclass
          AND inhrelid = 'events_p2026_03'::regclass
    ) THEN
        DROP TRIGGER IF EXISTS events_enqueue_push_match ON events_p2026_03;
        DROP TRIGGER IF EXISTS events_refresh_channel_ttl ON events_p2026_03;
        DROP TRIGGER IF EXISTS events_created_at_floor ON events_p2026_03;
        DROP TRIGGER IF EXISTS community_write_fence_events ON events_p2026_03;
        DROP TRIGGER IF EXISTS trg_events_guard_channel_roster_snapshot ON events_p2026_03;
        ALTER TABLE events ATTACH PARTITION events_p2026_03
            FOR VALUES FROM ('2026-03-01') TO ('2026-04-01');
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'events'::regclass
          AND inhrelid = 'events_p2026_04'::regclass
    ) THEN
        DROP TRIGGER IF EXISTS events_enqueue_push_match ON events_p2026_04;
        DROP TRIGGER IF EXISTS events_refresh_channel_ttl ON events_p2026_04;
        DROP TRIGGER IF EXISTS events_created_at_floor ON events_p2026_04;
        DROP TRIGGER IF EXISTS community_write_fence_events ON events_p2026_04;
        DROP TRIGGER IF EXISTS trg_events_guard_channel_roster_snapshot ON events_p2026_04;
        ALTER TABLE events ATTACH PARTITION events_p2026_04
            FOR VALUES FROM ('2026-04-01') TO ('2026-05-01');
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'events'::regclass
          AND inhrelid = 'events_p2026_05'::regclass
    ) THEN
        DROP TRIGGER IF EXISTS events_enqueue_push_match ON events_p2026_05;
        DROP TRIGGER IF EXISTS events_refresh_channel_ttl ON events_p2026_05;
        DROP TRIGGER IF EXISTS events_created_at_floor ON events_p2026_05;
        DROP TRIGGER IF EXISTS community_write_fence_events ON events_p2026_05;
        DROP TRIGGER IF EXISTS trg_events_guard_channel_roster_snapshot ON events_p2026_05;
        ALTER TABLE events ATTACH PARTITION events_p2026_05
            FOR VALUES FROM ('2026-05-01') TO ('2026-06-01');
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'events'::regclass
          AND inhrelid = 'events_p2026_06'::regclass
    ) THEN
        DROP TRIGGER IF EXISTS events_enqueue_push_match ON events_p2026_06;
        DROP TRIGGER IF EXISTS events_refresh_channel_ttl ON events_p2026_06;
        DROP TRIGGER IF EXISTS events_created_at_floor ON events_p2026_06;
        DROP TRIGGER IF EXISTS community_write_fence_events ON events_p2026_06;
        DROP TRIGGER IF EXISTS trg_events_guard_channel_roster_snapshot ON events_p2026_06;
        ALTER TABLE events ATTACH PARTITION events_p2026_06
            FOR VALUES FROM ('2026-06-01') TO ('2026-07-01');
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'events'::regclass
          AND inhrelid = 'events_p_future'::regclass
    ) THEN
        DROP TRIGGER IF EXISTS events_enqueue_push_match ON events_p_future;
        DROP TRIGGER IF EXISTS events_refresh_channel_ttl ON events_p_future;
        DROP TRIGGER IF EXISTS events_created_at_floor ON events_p_future;
        DROP TRIGGER IF EXISTS community_write_fence_events ON events_p_future;
        DROP TRIGGER IF EXISTS trg_events_guard_channel_roster_snapshot ON events_p_future;
        ALTER TABLE events ATTACH PARTITION events_p_future
            FOR VALUES FROM ('2026-07-01') TO (MAXVALUE);
    END IF;

    -- When pgschema creates partition children as standalone tables, it also
    -- preserves the parent's identity column on delivery_log children. PostgreSQL
    -- rejects attaching a child table that has its own identity column, so each
    -- delivery_log attach path drops that standalone identity first. Raw
    -- schema-created partitions are already attached, so these branches do not
    -- run against inherited partition columns.

    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'delivery_log'::regclass
          AND inhrelid = 'delivery_log_p_past'::regclass
    ) THEN
        ALTER TABLE delivery_log_p_past ALTER COLUMN id DROP IDENTITY IF EXISTS;
        DROP TRIGGER IF EXISTS community_write_fence_delivery_log ON delivery_log_p_past;
        ALTER TABLE delivery_log ATTACH PARTITION delivery_log_p_past
            FOR VALUES FROM (MINVALUE) TO ('2026-03-01');
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'delivery_log'::regclass
          AND inhrelid = 'delivery_log_p2026_03'::regclass
    ) THEN
        ALTER TABLE delivery_log_p2026_03 ALTER COLUMN id DROP IDENTITY IF EXISTS;
        DROP TRIGGER IF EXISTS community_write_fence_delivery_log ON delivery_log_p2026_03;
        ALTER TABLE delivery_log ATTACH PARTITION delivery_log_p2026_03
            FOR VALUES FROM ('2026-03-01') TO ('2026-04-01');
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'delivery_log'::regclass
          AND inhrelid = 'delivery_log_p2026_04'::regclass
    ) THEN
        ALTER TABLE delivery_log_p2026_04 ALTER COLUMN id DROP IDENTITY IF EXISTS;
        DROP TRIGGER IF EXISTS community_write_fence_delivery_log ON delivery_log_p2026_04;
        ALTER TABLE delivery_log ATTACH PARTITION delivery_log_p2026_04
            FOR VALUES FROM ('2026-04-01') TO ('2026-05-01');
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'delivery_log'::regclass
          AND inhrelid = 'delivery_log_p2026_05'::regclass
    ) THEN
        ALTER TABLE delivery_log_p2026_05 ALTER COLUMN id DROP IDENTITY IF EXISTS;
        DROP TRIGGER IF EXISTS community_write_fence_delivery_log ON delivery_log_p2026_05;
        ALTER TABLE delivery_log ATTACH PARTITION delivery_log_p2026_05
            FOR VALUES FROM ('2026-05-01') TO ('2026-06-01');
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'delivery_log'::regclass
          AND inhrelid = 'delivery_log_p2026_06'::regclass
    ) THEN
        ALTER TABLE delivery_log_p2026_06 ALTER COLUMN id DROP IDENTITY IF EXISTS;
        DROP TRIGGER IF EXISTS community_write_fence_delivery_log ON delivery_log_p2026_06;
        ALTER TABLE delivery_log ATTACH PARTITION delivery_log_p2026_06
            FOR VALUES FROM ('2026-06-01') TO ('2026-07-01');
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_inherits
        WHERE inhparent = 'delivery_log'::regclass
          AND inhrelid = 'delivery_log_p_future'::regclass
    ) THEN
        ALTER TABLE delivery_log_p_future ALTER COLUMN id DROP IDENTITY IF EXISTS;
        DROP TRIGGER IF EXISTS community_write_fence_delivery_log ON delivery_log_p_future;
        ALTER TABLE delivery_log ATTACH PARTITION delivery_log_p_future
            FOR VALUES FROM ('2026-07-01') TO (MAXVALUE);
    END IF;
END $$;

-- pgschema does not execute the write-fence attachment declaration for the
-- post-0029 conversion claim table. Attach it after desired-state DDL and fail
-- bootstrap if the live catalog does not contain the guard.
SELECT attach_community_write_fence('business_proposal_conversion_claims');
SELECT attach_community_write_fence('company_work_watchdog_deliveries');
SELECT attach_community_write_fence('cloud_agents');
SELECT attach_community_write_fence('cloud_agent_ops');
SELECT attach_community_write_fence('cofounder_wakes');
SELECT attach_community_write_fence('discovery_usage');

DO $$
DECLARE
    cloud_fenced TEXT;
BEGIN
    FOREACH cloud_fenced IN ARRAY ARRAY['cloud_agents', 'cloud_agent_ops'] LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_trigger
            WHERE tgrelid = cloud_fenced::regclass
              AND tgname = 'community_write_fence_' || cloud_fenced
              AND NOT tgisinternal
        ) THEN
            RAISE EXCEPTION '% must have its community write fence after pgschema apply', cloud_fenced;
        END IF;
    END LOOP;
END $$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_trigger
        WHERE tgrelid = 'cofounder_wakes'::regclass
          AND tgname = 'community_write_fence_cofounder_wakes'
          AND NOT tgisinternal
    ) THEN
        RAISE EXCEPTION 'cofounder_wakes must have its community write fence after pgschema apply';
    END IF;
END $$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_trigger
        WHERE tgrelid = 'discovery_usage'::regclass
          AND tgname = 'community_write_fence_discovery_usage'
          AND NOT tgisinternal
    ) THEN
        RAISE EXCEPTION 'discovery_usage must have its community write fence after pgschema apply';
    END IF;
END $$;

SELECT attach_community_write_fence('whatsapp_settings');
SELECT attach_community_write_fence('whatsapp_connections');
SELECT attach_community_write_fence('whatsapp_templates');
SELECT attach_community_write_fence('whatsapp_contacts');
SELECT attach_community_write_fence('whatsapp_suppressions');
SELECT attach_community_write_fence('whatsapp_business_stops');
SELECT attach_community_write_fence('whatsapp_batches');
SELECT attach_community_write_fence('whatsapp_messages');
SELECT attach_community_write_fence('whatsapp_unknown_send_recoveries');
SELECT attach_community_write_fence('money_rails_connections');
SELECT attach_community_write_fence('money_rails_recipients');
SELECT attach_community_write_fence('money_rails_jobs');
SELECT attach_community_write_fence('money_rails_notices');

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_trigger
        WHERE tgrelid = 'company_work_watchdog_deliveries'::regclass
          AND tgname = 'community_write_fence_company_work_watchdog_deliveries'
          AND NOT tgisinternal
    ) THEN
        RAISE EXCEPTION 'company_work_watchdog_deliveries must have its community write fence after pgschema apply';
    END IF;
END $$;

DO $$
DECLARE
    fenced TEXT;
BEGIN
    FOREACH fenced IN ARRAY ARRAY['whatsapp_settings', 'whatsapp_connections', 'whatsapp_templates', 'whatsapp_contacts', 'whatsapp_suppressions', 'whatsapp_business_stops', 'whatsapp_batches', 'whatsapp_messages', 'whatsapp_unknown_send_recoveries', 'money_rails_connections', 'money_rails_recipients', 'money_rails_jobs', 'money_rails_notices'] LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_trigger
            WHERE tgrelid = fenced::regclass
              AND tgname = 'community_write_fence_' || fenced
              AND NOT tgisinternal
        ) THEN
            RAISE EXCEPTION '% must have its community write fence after pgschema apply', fenced;
        END IF;
    END LOOP;
END $$;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_trigger
        WHERE tgrelid = 'business_proposal_conversion_claims'::regclass
          AND tgname = 'community_write_fence_business_proposal_conversion_claims'
          AND NOT tgisinternal
    ) THEN
        RAISE EXCEPTION 'business_proposal_conversion_claims must have its community write fence after pgschema apply';
    END IF;
END $$;

-- pgschema does not apply operator-global registry seed rows. These accounts
-- span all communities on a deployment and must never enter tenant deletion.
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('accounts', 'deployment-global identities and server-held signing-key custody'),
    ('account_google_identities', 'deployment-global provider links to account identities'),
    ('account_codes', 'deployment-global one-time account recovery and verification codes'),
    ('account_mail_outbox', 'deployment-global durable account email delivery retry queue'),
    ('account_test_mail', 'development and CI account mail sink; not tenant-visible'),
    ('account_credit_ledger', 'deployment-global account credit balance and server-confirmed usage'),
    ('account_payment_intents', 'deployment-global PayFast credit checkout and settlement state'),
    ('account_site_subscriptions', 'deployment-global PayFast website hosting subscriptions'),
    ('account_site_subscription_payments', 'deployment-global PayFast subscription payment history'),
    ('account_payment_notifications', 'deployment-global idempotent PayFast ITN processing journal')
ON CONFLICT (table_name) DO UPDATE SET reason = EXCLUDED.reason;

DO $$
DECLARE
    missing TEXT[];
BEGIN
    SELECT array_agg(table_name ORDER BY table_name)
    INTO missing
    FROM (VALUES
        ('accounts'),
        ('account_google_identities'),
        ('account_codes'),
        ('account_mail_outbox'),
        ('account_test_mail'),
        ('account_credit_ledger'),
        ('account_payment_intents'),
        ('account_site_subscriptions'),
        ('account_site_subscription_payments'),
        ('account_payment_notifications')
    ) AS required(table_name)
    WHERE to_regclass(format('%I.%I', current_schema(), required.table_name)) IS NULL
       OR NOT EXISTS (
            SELECT 1 FROM _operator_global_tables AS registry
            WHERE registry.table_name = required.table_name
       );

    IF missing IS NOT NULL THEN
        RAISE EXCEPTION 'account and payment tables must exist and be operator-global after pgschema apply: %', missing;
    END IF;
END $$;

-- pgschema reconciles DDL but does not apply seed DML or table storage
-- parameters from schema/schema.sql. Restore those parts of the desired-state
-- contract explicitly and fail the bootstrap if the live catalog disagrees.
ALTER TABLE replica_heartbeat SET (vacuum_truncate = false);

INSERT INTO replica_heartbeat (id) VALUES (1)
ON CONFLICT (id) DO NOTHING;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_class AS relation
        JOIN pg_namespace AS namespace ON namespace.oid = relation.relnamespace
        WHERE namespace.nspname = current_schema()
          AND relation.relname = 'replica_heartbeat'
          AND COALESCE(
              relation.reloptions @> ARRAY['vacuum_truncate=false']::text[],
              false
          )
    ) THEN
        RAISE EXCEPTION 'replica_heartbeat must disable vacuum truncation after pgschema apply';
    END IF;

    IF (SELECT count(*) FROM replica_heartbeat WHERE id = 1) <> 1 THEN
        RAISE EXCEPTION 'replica_heartbeat must contain its singleton row after pgschema apply';
    END IF;
END $$;

-- pgschema does not execute registry seed DML.
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('account_ai_sessions', 'deployment-global payer authorization bound to a managed agent and community'),
    ('account_ai_requests', 'deployment-global durable AI spend reservation and reconciliation journal')
ON CONFLICT (table_name) DO NOTHING;
DO $$ BEGIN
    IF (SELECT count(*) FROM _operator_global_tables WHERE table_name IN ('account_ai_sessions', 'account_ai_requests')) <> 2 THEN
        RAISE EXCEPTION 'AI gateway global-table registry is incomplete';
    END IF;
END $$;

-- The emailed operator-session audit is deployment-global as well. Restore
-- its registry row and verify both its table and registry entry after a fresh
-- desired-state bootstrap.
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('relay_operator_email_login_audit', 'deployment-global append-only audit for emailed operator-session attempts')
ON CONFLICT (table_name) DO UPDATE SET reason = EXCLUDED.reason;
DO $$
BEGIN
    IF to_regclass(format('%I.%I', current_schema(), 'relay_operator_email_login_audit')) IS NULL
       OR NOT EXISTS (
           SELECT 1 FROM _operator_global_tables
           WHERE table_name = 'relay_operator_email_login_audit'
       ) THEN
        RAISE EXCEPTION 'emailed operator-session audit must be operator-global after pgschema apply';
    END IF;
END $$;

-- Signal Story seed rows (migrations 1000 and 1001): pgschema does not run seed DML.
INSERT INTO communities (id, host)
VALUES ('5195e000-0000-4000-8000-000000000001', 'signalstory.co.za')
ON CONFLICT (id) DO NOTHING;
INSERT INTO ss_settings (key, version, value) VALUES
    ('computers.takeover_minutes',            1, '10'::jsonb),
    ('computers.offline_alert_minutes',       1, '15'::jsonb),
    ('computers.heartbeat_seconds',           1, '30'::jsonb),
    ('connections.check_interval_minutes',    1, '15'::jsonb),
    ('connections.failures_before_attention', 1, '2'::jsonb)
ON CONFLICT (key, version) DO NOTHING;
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_settings', 'Signal Story is a single community; versioned admin settings')
ON CONFLICT (table_name) DO NOTHING;

-- Signal Story admins (migration 1004): pgschema does not run seed DML.
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_admins',        'Signal Story is a single community; the people who run it'),
    ('ss_admin_devices', 'Signal Story is a single community; admin device keys'),
    ('ss_agents',        'Signal Story is a single community; the seven agents')
ON CONFLICT (table_name) DO NOTHING;

-- Signal Story activity log (migration 1003): pgschema drops the multi-branch CHECK on
-- audit_log (it parses it away), and extended statistics are not part of the desired state, so
-- converge both here. The statistics keep the planner right for "who and what together".
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'audit_log_activity_columns'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'audit_log'))
    ) THEN
        ALTER TABLE audit_log ADD CONSTRAINT audit_log_activity_columns CHECK (
            (actor_kind IS NULL AND actor_id IS NULL AND owner_admin_id IS NULL
                AND target_kind IS NULL AND target_id IS NULL)
            OR (actor_kind IS NOT NULL AND target_kind IS NOT NULL AND target_id IS NOT NULL AND (
                   (actor_kind = 'person' AND actor_id IS NOT NULL AND owner_admin_id IS NULL)
                OR (actor_kind = 'agent'  AND actor_id IS NOT NULL AND owner_admin_id IS NOT NULL)
                OR (actor_kind = 'system' AND actor_id IS NULL     AND owner_admin_id IS NULL)
            ))
        );
    END IF;
END $$;
CREATE STATISTICS IF NOT EXISTS audit_log_activity_actor_action_stats (dependencies, mcv)
    ON actor_kind, actor_id, action FROM audit_log;
-- A new statistics object is empty until the table is analysed; fill it at once.
ANALYZE audit_log;
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_statistic_ext
        WHERE stxname = 'audit_log_activity_actor_action_stats'
          AND stxrelid = to_regclass(format('%I.%I', current_schema(), 'audit_log'))
    ) THEN
        RAISE EXCEPTION 'audit_log activity statistics must exist after pgschema apply';
    END IF;
    -- pgschema writes the trigger function body without the `public.` prefix on communities, so
    -- the pinned search_path (pg_temp last) is what keeps a temporary table from shadowing it.
    IF NOT EXISTS (
        SELECT 1 FROM pg_proc
        WHERE proname = 'audit_log_refuse_change'
          AND proconfig = ARRAY['search_path=pg_catalog, public, pg_temp']
    ) THEN
        RAISE EXCEPTION 'audit_log_refuse_change must pin search_path with pg_temp last after pgschema apply';
    END IF;
END $$;

-- Signal Story admin invites (migration 1005): pgschema does not run seed DML.
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_admin_invites', 'Signal Story is a single community; invitations to become an admin')
ON CONFLICT (table_name) DO NOTHING;

-- Signal Story Phase 5 (migrations 1400 to 1406): pgschema does not run seed DML and does not
-- carry grants, REVOKEs or a function's pinned search_path. This block states the end state the
-- migrations leave, and is safe to run again.
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_entrepreneurs',        'Signal Story single community: the people who bring in and look after clients'),
    ('ss_applications',         'Signal Story single community: one application per entrepreneur'),
    ('ss_agreement_versions',   'Signal Story single community: the agreement text, one row per version'),
    ('ss_agreement_signatures', 'Signal Story single community: who signed which agreement version'),
    ('ss_team_sessions',        'Signal Story single community: entrepreneur portal sign-ins'),
    ('ss_entrepreneur_bank',    'Signal Story single community: sealed bank details for payouts'),
    ('ss_training_steps',    'Signal Story single community: the five training steps'),
    ('ss_training_progress', 'Signal Story single community: which training steps a person finished'),
    ('ss_quiz_attempts',     'Signal Story single community: quiz tries, never changed'),
    ('ss_practice_calls',    'Signal Story single community: practice calls with an agent playing the owner'),
    ('ss_guide_topics',      'Signal Story single community: the guide topics'),
    ('ss_calls',         'Signal Story single community: the call list'),
    ('ss_call_attempts', 'Signal Story single community: append-only record of every call attempt'),
    ('ss_call_helpful',  'Signal Story single community: the owner''s one tap on a call'),
    ('ss_business_entrepreneur', 'Signal Story single community: which entrepreneur owns which business, with history'),
    ('ss_step_credits',          'Signal Story single community: append-only commission step credits'),
    ('ss_commission_queries',    'Signal Story single community: an entrepreneur asks about a step credit'),
    ('ss_support_assignments', 'Signal Story single community: who looks after and who covers each client'),
    ('ss_absence_events',      'Signal Story single community: append-only breaks, pauses, returns and leavers'),
    ('ss_cover_days',          'Signal Story single community: append-only days one person covered for another'),
    ('ss_payout_runs',  'Signal Story single community: one payout run a month'),
    ('ss_payout_lines', 'Signal Story single community: the lines of a payout run, frozen once approved'),
    ('ss_entrepreneur_alerts', 'Signal Story single community: what the portal tells an entrepreneur'),
    ('ss_client_notes',        'Signal Story single community: an entrepreneur''s notes on a client')
ON CONFLICT (table_name) DO NOTHING;

-- The restricted relay role: full row rights first, then the REVOKEs each migration makes, so a
-- pgschema-built database ends with the same rights as a migrated one. The four ledgers
-- (ss_step_credits, ss_call_attempts, ss_absence_events, ss_cover_days) are read and insert only.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
            ss_entrepreneurs, ss_applications, ss_agreement_versions, ss_agreement_signatures,
            ss_team_sessions, ss_entrepreneur_bank, ss_training_steps, ss_training_progress,
            ss_quiz_attempts, ss_practice_calls, ss_guide_topics, ss_calls,
            ss_call_attempts, ss_call_helpful, ss_business_entrepreneur, ss_step_credits,
            ss_commission_queries, ss_support_assignments, ss_absence_events, ss_cover_days,
            ss_payout_runs, ss_payout_lines, ss_entrepreneur_alerts, ss_client_notes
        TO ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_entrepreneurs, ss_applications FROM ss_app;
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_agreement_versions, ss_agreement_signatures FROM ss_app;
        REVOKE TRUNCATE ON TABLE ss_team_sessions, ss_entrepreneur_bank FROM ss_app;
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_quiz_attempts FROM ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_training_steps, ss_practice_calls, ss_guide_topics FROM ss_app;
        REVOKE TRUNCATE ON TABLE ss_training_progress FROM ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_calls, ss_call_helpful FROM ss_app;
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_call_attempts FROM ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_business_entrepreneur, ss_commission_queries FROM ss_app;
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_step_credits FROM ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_support_assignments FROM ss_app;
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_absence_events, ss_cover_days FROM ss_app;
        REVOKE TRUNCATE ON TABLE ss_payout_runs, ss_payout_lines FROM ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_entrepreneur_alerts, ss_client_notes FROM ss_app;
    END IF;
END $$;

-- The trigger functions pin search_path with pg_temp last, so a temporary table cannot stand in
-- for a real one. State it again here and assert it.
ALTER FUNCTION ss_ledger_refuse_change() SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION ss_step_credits_check() SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION ss_cover_days_check() SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION ss_payout_lines_freeze() SET search_path = pg_catalog, public, pg_temp;
ALTER FUNCTION ss_payout_runs_freeze() SET search_path = pg_catalog, public, pg_temp;
DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM pg_proc
        WHERE proname IN ('ss_ledger_refuse_change', 'ss_step_credits_check', 'ss_cover_days_check',
                          'ss_payout_lines_freeze', 'ss_payout_runs_freeze')
          AND proconfig IS DISTINCT FROM ARRAY['search_path=pg_catalog, public, pg_temp']
    ) THEN
        RAISE EXCEPTION 'the Phase 5 trigger functions must pin search_path with pg_temp last';
    END IF;
END $$;
