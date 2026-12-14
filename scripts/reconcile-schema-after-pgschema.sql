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

-- Signal Story Phase 4 registry rows (migrations 1300 to 1306): pgschema does not run seed DML.
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_posts',                'Signal Story single community: weekly posts'),
    ('ss_post_weeks',           'Signal Story single community: the week each set of posts belongs to'),
    ('ss_client_prefs',         'Signal Story single community: client choices about posts, notices and language'),
    ('ss_requests',             'Signal Story single community: client requests'),
    ('ss_request_files',        'Signal Story single community: photos that came with a request'),
    ('ss_addons',               'Signal Story single community: add-ons a client has bought'),
    ('ss_client_access',        'Signal Story single community: which accounts we have from each client'),
    ('ss_golive',               'Signal Story single community: going live, one row per client website'),
    ('ss_client_roles',         'Signal Story single community: client portal roles (owner or helper)'),
    ('ss_charges',              'Signal Story single community: every attempt to take money'),
    ('ss_dunning',              'Signal Story single community: the failed-payment ladder'),
    ('ss_site_serving',         'Signal Story single community: whether a website is serving'),
    ('ss_subscription_events',  'Signal Story single community: append-only subscription history'),
    ('ss_cancellations',        'Signal Story single community: requests to leave'),
    ('ss_buyouts',              'Signal Story single community: websites a client bought'),
    ('ss_mrr_snapshots',        'Signal Story single community: append-only daily revenue snapshots')
ON CONFLICT (table_name) DO NOTHING;

-- Signal Story Phase 3 registry rows (migration 1200): pgschema does not run seed DML.
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_websites',            'Signal Story single community: the website of each business'),
    ('ss_website_versions',    'Signal Story single community: the versions of a website the Designer built'),
    ('ss_previews',            'Signal Story single community: the preview an owner is shown before paying'),
    ('ss_preview_tokens',      'Signal Story single community: preview links, only the hash is kept'),
    ('ss_preview_events',      'Signal Story single community: append-only history of a preview'),
    ('ss_preview_change_asks', 'Signal Story single community: what an owner asked to change in a preview'),
    ('ss_website_outbox',      'Signal Story single community: publishing work waiting to run or retry'),
    ('ss_counters',            'Signal Story single community: named counters')
ON CONFLICT (table_name) DO NOTHING;

-- Signal Story Phase 3 (migration 1200): pgschema parses away the boolean-equality CHECK on
-- ss_previews, so converge it here and assert it.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_previews_held_reason_matches_state'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_previews'))
    ) THEN
        ALTER TABLE ss_previews ADD CONSTRAINT ss_previews_held_reason_matches_state
            CHECK ((state = 'held_back') = (held_reason IS NOT NULL));
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_previews_held_reason_matches_state'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_previews'))
          AND contype = 'c'
    ) THEN
        RAISE EXCEPTION 'ss_previews must have its held reason check after pgschema apply';
    END IF;
END $$;

-- The restricted relay role `ss_app` (migrations 1002, 1003 and 1300 to 1309). pgschema does not
-- carry roles, grants, REVOKEs or default privileges, so a pgschema-built database would have no
-- rights for the relay at all. This is the end state the migrations leave, stated once and safe
-- to run again (GRANT and REVOKE are idempotent). Keep it in step with those migrations: the
-- schema parity test in buzz-db compares every grant of both builds.
--
-- Append-only tables (ss_app keeps SELECT and INSERT): the list is the one in migration 1002 plus
-- every later append-only table. A new append-only table is added to it here AND to the guard
-- test's APPEND_ONLY_LATER list in crates/buzz-relay/src/ss/settings_postgres_tests.rs.
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        BEGIN
            CREATE ROLE ss_app NOLOGIN;
        EXCEPTION
            WHEN duplicate_object THEN NULL;
            WHEN insufficient_privilege THEN
                RAISE EXCEPTION 'role ss_app does not exist and this role cannot create it: run deploy/sql/create-roles.sql as an administrator first';
        END;
    END IF;
END
$$;

GRANT USAGE ON SCHEMA public TO ss_app;
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO ss_app;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO ss_app;
REVOKE UPDATE ON ALL SEQUENCES IN SCHEMA public FROM ss_app;

DO $$
DECLARE
    append_only CONSTANT text[] := ARRAY[
        -- begin append-only list
        'ss_settings',
        'audit_log',
        'relay_operator_audit',
        'relay_operator_read_audit',
        'relay_operator_email_login_audit',
        'ss_subscription_events',
        'ss_mrr_snapshots',
        'ss_stage_events',
        'ss_job_steps',
        'ss_preview_events'
        -- end append-only list
    ];
    named text;
    target regclass;
BEGIN
    FOREACH named IN ARRAY append_only LOOP
        FOR target IN
            SELECT named::regclass
            UNION
            SELECT relid FROM pg_partition_tree(named::regclass)
        LOOP
            EXECUTE format('REVOKE UPDATE, DELETE, TRUNCATE ON TABLE %s FROM ss_app', target);
        END LOOP;
    END LOOP;
END
$$;
GRANT SELECT, INSERT ON TABLE audit_log TO ss_app;

-- Phase 4 (1309): read, insert and change rows, no delete, no truncate. ss_client_roles is the one
-- table the relay may also delete from (a helper is removed by deleting the row).
REVOKE DELETE, TRUNCATE ON TABLE
    ss_posts, ss_post_weeks, ss_client_prefs, ss_requests, ss_request_files, ss_addons,
    ss_client_access, ss_golive, ss_charges, ss_dunning, ss_site_serving, ss_cancellations,
    ss_buyouts
FROM ss_app;
REVOKE TRUNCATE ON TABLE ss_client_roles FROM ss_app;

-- Phase 3 (1200): the app role reads, inserts and changes these rows, and cannot delete them.
-- ss_preview_events is append-only (listed above).
REVOKE DELETE ON TABLE ss_websites, ss_website_versions, ss_previews, ss_preview_tokens,
                       ss_preview_change_asks, ss_website_outbox, ss_counters FROM ss_app;

-- Admins (1004): the app role reads, inserts and changes these rows, and cannot delete them.
REVOKE DELETE ON TABLE ss_admins, ss_admin_devices, ss_agents FROM ss_app;
-- Invites (1005), computers (1006) and connections (1007) are protected the same way.
REVOKE DELETE ON TABLE ss_admin_invites, ss_computers, ss_connections FROM ss_app;
REVOKE UPDATE ON SEQUENCE ss_subscription_events_id_seq FROM ss_app;

ALTER DEFAULT PRIVILEGES IN SCHEMA public
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO ss_app;
ALTER DEFAULT PRIVILEGES IN SCHEMA public
    GRANT USAGE, SELECT ON SEQUENCES TO ss_app;

DO $$
DECLARE
    tbl text;
BEGIN
    FOREACH tbl IN ARRAY ARRAY['ss_posts', 'ss_post_weeks', 'ss_client_prefs', 'ss_requests',
                               'ss_request_files', 'ss_addons', 'ss_client_access', 'ss_golive',
                               'ss_charges', 'ss_dunning', 'ss_site_serving', 'ss_cancellations',
                               'ss_buyouts'] LOOP
        IF NOT has_table_privilege('ss_app', 'public.' || tbl, 'SELECT')
           OR NOT has_table_privilege('ss_app', 'public.' || tbl, 'INSERT')
           OR NOT has_table_privilege('ss_app', 'public.' || tbl, 'UPDATE')
           OR has_table_privilege('ss_app', 'public.' || tbl, 'DELETE')
           OR has_table_privilege('ss_app', 'public.' || tbl, 'TRUNCATE') THEN
            RAISE EXCEPTION '% must give ss_app select, insert and update only after pgschema apply', tbl;
        END IF;
    END LOOP;
    FOREACH tbl IN ARRAY ARRAY['ss_admins', 'ss_admin_devices', 'ss_agents', 'ss_admin_invites',
                              'ss_computers', 'ss_connections'] LOOP
        IF NOT has_table_privilege('ss_app', 'public.' || tbl, 'UPDATE')
           OR has_table_privilege('ss_app', 'public.' || tbl, 'DELETE') THEN
            RAISE EXCEPTION '% must not be deletable by ss_app after pgschema apply', tbl;
        END IF;
    END LOOP;
    IF NOT has_table_privilege('ss_app', 'public.ss_client_roles', 'DELETE')
       OR has_table_privilege('ss_app', 'public.ss_client_roles', 'TRUNCATE') THEN
        RAISE EXCEPTION 'ss_client_roles must give ss_app delete but not truncate after pgschema apply';
    END IF;
    FOREACH tbl IN ARRAY ARRAY['ss_settings', 'audit_log', 'ss_subscription_events',
                               'ss_mrr_snapshots', 'ss_stage_events', 'ss_job_steps'] LOOP
        IF NOT has_table_privilege('ss_app', 'public.' || tbl, 'SELECT')
           OR NOT has_table_privilege('ss_app', 'public.' || tbl, 'INSERT')
           OR has_table_privilege('ss_app', 'public.' || tbl, 'UPDATE')
           OR has_table_privilege('ss_app', 'public.' || tbl, 'DELETE')
           OR has_table_privilege('ss_app', 'public.' || tbl, 'TRUNCATE') THEN
            RAISE EXCEPTION '% must be append-only for ss_app after pgschema apply', tbl;
        END IF;
    END LOOP;
    FOREACH tbl IN ARRAY ARRAY['ss_websites', 'ss_website_versions', 'ss_previews',
                               'ss_preview_tokens', 'ss_preview_change_asks', 'ss_website_outbox',
                               'ss_counters'] LOOP
        IF NOT has_table_privilege('ss_app', 'public.' || tbl, 'UPDATE')
           OR has_table_privilege('ss_app', 'public.' || tbl, 'DELETE')
           OR has_table_privilege('ss_app', 'public.' || tbl, 'TRUNCATE') THEN
            RAISE EXCEPTION '% must give ss_app update but not delete or truncate after pgschema apply', tbl;
        END IF;
    END LOOP;
    IF NOT has_table_privilege('ss_app', 'public.ss_preview_events', 'SELECT')
       OR NOT has_table_privilege('ss_app', 'public.ss_preview_events', 'INSERT')
       OR has_table_privilege('ss_app', 'public.ss_preview_events', 'UPDATE')
       OR has_table_privilege('ss_app', 'public.ss_preview_events', 'DELETE')
       OR has_table_privilege('ss_app', 'public.ss_preview_events', 'TRUNCATE') THEN
        RAISE EXCEPTION 'ss_preview_events must be append-only for ss_app after pgschema apply';
    END IF;
    IF has_sequence_privilege('ss_app', 'public.ss_subscription_events_id_seq', 'UPDATE')
       OR NOT has_sequence_privilege('ss_app', 'public.ss_subscription_events_id_seq', 'USAGE') THEN
        RAISE EXCEPTION 'ss_subscription_events_id_seq must give ss_app usage but not update after pgschema apply';
    END IF;
    -- The grant itself: has_schema_privilege is also true through PUBLIC, so read the ACL of the
    -- schema for the ss_app entry.
    IF NOT EXISTS (SELECT 1 FROM pg_namespace n, aclexplode(n.nspacl) x
                   WHERE n.nspname = 'public' AND x.grantee = 'ss_app'::regrole::oid
                     AND x.privilege_type = 'USAGE')
       OR EXISTS (SELECT 1 FROM pg_namespace n, aclexplode(n.nspacl) x
                  WHERE n.nspname = 'public' AND x.grantee = 'ss_app'::regrole::oid
                    AND x.privilege_type = 'CREATE') THEN
        RAISE EXCEPTION 'ss_app must be granted usage but not create on schema public after pgschema apply';
    END IF;
    -- Default privileges of the role running this script (ALTER DEFAULT PRIVILEGES without FOR
    -- ROLE sets them for the current role): new tables get select, insert, update and delete; new
    -- sequences get usage and select and nothing else. Compared as a set, and only for this role,
    -- so another role's default privileges in the same schema do not matter.
    IF (SELECT array_agg(DISTINCT x.privilege_type ORDER BY x.privilege_type)
          FROM pg_default_acl d, aclexplode(d.defaclacl) x
         WHERE d.defaclnamespace = 'public'::regnamespace AND d.defaclobjtype = 'r'
           AND d.defaclrole = (SELECT r.oid FROM pg_roles r WHERE r.rolname = current_user)
           AND x.grantee = 'ss_app'::regrole::oid)
       IS DISTINCT FROM ARRAY['DELETE', 'INSERT', 'SELECT', 'UPDATE'] THEN
        RAISE EXCEPTION 'default table privileges for ss_app must be select, insert, update and delete after pgschema apply';
    END IF;
    IF (SELECT array_agg(DISTINCT x.privilege_type ORDER BY x.privilege_type)
          FROM pg_default_acl d, aclexplode(d.defaclacl) x
         WHERE d.defaclnamespace = 'public'::regnamespace AND d.defaclobjtype = 'S'
           AND d.defaclrole = (SELECT r.oid FROM pg_roles r WHERE r.rolname = current_user)
           AND x.grantee = 'ss_app'::regrole::oid)
       IS DISTINCT FROM ARRAY['SELECT', 'USAGE'] THEN
        RAISE EXCEPTION 'default sequence privileges for ss_app must be select and usage after pgschema apply';
    END IF;
    -- Every sequence: usage and select, never update (no setval).
    IF EXISTS (SELECT 1 FROM pg_class c
                WHERE c.relkind = 'S' AND c.relnamespace = 'public'::regnamespace
                  AND (NOT has_sequence_privilege('ss_app', c.oid, 'USAGE')
                       OR NOT has_sequence_privilege('ss_app', c.oid, 'SELECT')
                       OR has_sequence_privilege('ss_app', c.oid, 'UPDATE'))) THEN
        RAISE EXCEPTION 'every sequence must give ss_app usage and select but not update after pgschema apply';
    END IF;
    IF (SELECT count(*) FROM _operator_global_tables
         WHERE table_name = ANY (ARRAY['ss_posts', 'ss_post_weeks', 'ss_client_prefs', 'ss_requests',
                                       'ss_request_files', 'ss_addons', 'ss_client_access',
                                       'ss_golive', 'ss_client_roles', 'ss_charges', 'ss_dunning',
                                       'ss_site_serving', 'ss_subscription_events',
                                       'ss_cancellations', 'ss_buyouts', 'ss_mrr_snapshots']))
       <> 16 THEN
        RAISE EXCEPTION 'all 16 Phase 4 tables must be in the operator-global registry after pgschema apply';
    END IF;
END
$$;

-- Signal Story Phase 4 objects pgschema loses (migrations 1300, 1301 and 1302): it parses away the
-- two named table-level CHECKs below, and it drops NULLS FIRST from a partial index key. Converge
-- them here, then assert that they exist. The parity test in buzz-db compares them with the
-- migration-built database.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_posts_image_has_source'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_posts'))
    ) THEN
        ALTER TABLE ss_posts ADD CONSTRAINT ss_posts_image_has_source
            CHECK (image_media_id IS NULL OR image_source IS NOT NULL);
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_requests_person_is_named'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_requests'))
    ) THEN
        ALTER TABLE ss_requests ADD CONSTRAINT ss_requests_person_is_named
            CHECK ((with_party = 'person') = (with_person_id IS NOT NULL));
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_index i
        WHERE i.indexrelid = to_regclass(format('%I.%I', current_schema(), 'ss_client_access_open_idx'))
          AND i.indoption[0] = 2
    ) THEN
        DROP INDEX IF EXISTS ss_client_access_open_idx;
        CREATE INDEX ss_client_access_open_idx
            ON ss_client_access (nudged_at NULLS FIRST)
            WHERE facebook IN ('missing', 'claiming', 'waiting_login')
               OR instagram IN ('missing', 'claiming', 'waiting_login')
               OR google_profile IN ('missing', 'claiming', 'waiting_login')
               OR website_address IN ('missing', 'claiming', 'waiting_login');
    END IF;
    IF (SELECT count(*) FROM pg_constraint
        WHERE conname IN ('ss_posts_image_has_source', 'ss_requests_person_is_named')) <> 2 THEN
        RAISE EXCEPTION 'the Signal Story Phase 4 table CHECKs must exist after pgschema apply';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_index i
        WHERE i.indexrelid = to_regclass(format('%I.%I', current_schema(), 'ss_client_access_open_idx'))
          AND i.indoption[0] = 2
    ) THEN
        RAISE EXCEPTION 'ss_client_access_open_idx must sort NULLS FIRST after pgschema apply';
    END IF;
END $$;

-- Signal Story Phase 2 (migrations 1100 to 1106): pgschema does not run seed DML, grants or
-- REVOKEs, so state them here (idempotent).
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_campaigns',           'Signal Story single community: discovery campaigns'),
    ('ss_campaign_runs',       'Signal Story single community: one row per paid page of search results'),
    ('ss_businesses',          'Signal Story single community: prospects, leads and clients'),
    ('ss_prospect_scores',     'Signal Story single community: fit score per scoring version'),
    ('ss_stage_events',        'Signal Story single community: append-only pipeline stage history'),
    ('ss_stop_list',           'Signal Story single community: numbers we never message'),
    ('ss_notice_consents',     'Signal Story single community: an owner''s consent to be messaged about their website'),
    ('ss_agent_jobs',          'Signal Story single community: typed jobs the Mac app claims and runs'),
    ('ss_job_steps',           'Signal Story single community: append-only trail of what a job did'),
    ('ss_daily_lists',         'Signal Story single community: the day''s list of offers'),
    ('ss_daily_list_items',    'Signal Story single community: one business on a day''s list'),
    ('ss_threads',             'Signal Story single community: one conversation per business'),
    ('ss_thread_participants', 'Signal Story single community: who may see a thread besides the admins'),
    ('ss_messages',            'Signal Story single community: messages in a conversation'),
    ('ss_test_clock',          'Signal Story single community: per-business test clock offsets (dev and canary only)'),
    ('ss_stage_rollup',        'Signal Story single community: per day and campaign counts of stage events, for the pipeline board')
ON CONFLICT (table_name) DO NOTHING;

-- The restricted relay role, when it exists (a pgschema database that never ran the role
-- bootstrap has no ss_app and needs none): two append-only tables keep SELECT and INSERT only, and
-- the stop list is never deleted from.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_stage_events, ss_job_steps FROM ss_app;
        GRANT SELECT, INSERT ON TABLE ss_stage_events, ss_job_steps TO ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_stop_list FROM ss_app;
        -- The rollup is derived data: ss_app reads it, the SECURITY DEFINER trigger writes it.
        REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE ss_stage_rollup FROM ss_app;
        GRANT SELECT ON TABLE ss_stage_rollup TO ss_app;
        REVOKE EXECUTE ON FUNCTION ss_stage_rollup_add() FROM PUBLIC, ss_app;
        REVOKE EXECUTE ON FUNCTION ss_stage_rollup_rebuild() FROM PUBLIC, ss_app;
        -- The lead flags (migration 1110) are written by SECURITY DEFINER functions too.
        REVOKE EXECUTE ON FUNCTION ss_messages_set_wa_flags() FROM PUBLIC, ss_app;
        REVOKE EXECUTE ON FUNCTION ss_businesses_rebuild_wa_flags() FROM PUBLIC, ss_app;
    END IF;
END $$;

-- pgschema re-emits a trigger function body without the `public.` qualifier, which the schema parity
-- test accepts only for audit_log_refuse_change(). The stop list write-through is the migration's text
-- (migration 1102) byte for byte, so state it again here: same body, same pinned search_path.
CREATE OR REPLACE FUNCTION ss_stop_list_write_through() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.removed_at IS NULL THEN
            INSERT INTO public.whatsapp_suppressions
                (community_id, id, identity_kind, identity_value, scope, reason, source, created_at)
            VALUES
                ('5195e000-0000-4000-8000-000000000001', gen_random_uuid(), 'phone', NEW.wa_id,
                 'opt_out', 'stop list: ' || NEW.reason_kind,
                 CASE WHEN NEW.source IN ('inbound', 'preview_button', 'owner') THEN 'inbound' ELSE 'owner' END,
                 NEW.created_at)
            ON CONFLICT (community_id, identity_kind, identity_value, scope) WHERE undone_at IS NULL
            DO NOTHING;
            -- The same contact projection Colony's inbound STOP writes: the first opt-out time wins.
            UPDATE public.whatsapp_contacts
               SET opted_out_at = NEW.created_at,
                   opt_out_reason = left('stop list: ' || NEW.reason_kind, 200),
                   updated_at = now()
             WHERE community_id = '5195e000-0000-4000-8000-000000000001'
               AND wa_id = NEW.wa_id
               AND opted_out_at IS NULL;
            -- Rows already queued for the number do not wait for a later sender tick.
            UPDATE public.whatsapp_messages
               SET state = 'skipped', skip_reason = 'contact opted out', updated_at = now()
             WHERE community_id = '5195e000-0000-4000-8000-000000000001'
               AND wa_id = NEW.wa_id
               AND direction = 'out'
               AND state IN ('queued', 'ready');
        END IF;
    ELSIF OLD.removed_at IS NULL AND NEW.removed_at IS NOT NULL THEN
        UPDATE public.whatsapp_suppressions
           SET undone_at = NEW.removed_at,
               undone_by = sha256(convert_to('ss_admin:' || coalesce(NEW.removed_by::text, 'system'), 'UTF8')),
               undo_reason = left('stop list: removed' || coalesce(': ' || NEW.remove_reason, ''), 500)
         WHERE community_id = '5195e000-0000-4000-8000-000000000001'
           AND identity_kind = 'phone'
           AND identity_value = NEW.wa_id
           AND scope = 'opt_out'
           AND undone_at IS NULL;
        -- Colony's undo clears the contact projection only when it ended a suppression.
        IF FOUND THEN
            UPDATE public.whatsapp_contacts
               SET opted_out_at = NULL, opt_out_reason = NULL, updated_at = now()
             WHERE community_id = '5195e000-0000-4000-8000-000000000001'
               AND wa_id = NEW.wa_id;
        END IF;
    END IF;
    RETURN NULL;
END
$$;

-- The Phase 2 trigger functions pin their search_path (pg_temp last), so a temporary table cannot
-- stand in for whatsapp_suppressions or a pg_catalog function. Fail the bootstrap if pgschema
-- dropped the pin, and if the stop list write-through trigger is missing.
DO $$
DECLARE
    fn text;
BEGIN
    FOREACH fn IN ARRAY ARRAY['ss_refuse_history_change', 'ss_stop_list_guard_update', 'ss_stop_list_guard_removed_at', 'ss_stop_list_write_through', 'ss_stage_rollup_add', 'ss_stage_rollup_rebuild', 'ss_messages_set_wa_flags', 'ss_businesses_rebuild_wa_flags'] LOOP
        IF NOT EXISTS (
            SELECT 1 FROM pg_proc
            WHERE proname = fn
              AND pronamespace = to_regnamespace(current_schema())
              AND proconfig IS NOT NULL
              AND proconfig[array_upper(proconfig, 1)] LIKE 'search_path=%pg_temp'
        ) THEN
            RAISE EXCEPTION '% must pin search_path with pg_temp last after pgschema apply', fn;
        END IF;
    END LOOP;
    IF NOT EXISTS (
        SELECT 1 FROM pg_trigger
        WHERE tgrelid = to_regclass(format('%I.%I', current_schema(), 'ss_stop_list'))
          AND tgname = 'ss_stop_list_write_through' AND NOT tgisinternal
    ) THEN
        RAISE EXCEPTION 'ss_stop_list must write through to whatsapp_suppressions after pgschema apply';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_trigger
        WHERE tgrelid = to_regclass(format('%I.%I', current_schema(), 'ss_stop_list'))
          AND tgname = 'ss_stop_list_guard_removed_at' AND NOT tgisinternal
    ) THEN
        RAISE EXCEPTION 'ss_stop_list must refuse a future removed_at after pgschema apply';
    END IF;
    -- The stop list is never deleted from, and the write-through keeps the migration's `public.`
    -- qualifier (pgschema strips it; the schema parity test accepts that only for
    -- audit_log_refuse_change()).
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app')
       AND (has_table_privilege('ss_app', 'public.ss_stop_list', 'DELETE')
            OR has_table_privilege('ss_app', 'public.ss_stop_list', 'TRUNCATE')) THEN
        RAISE EXCEPTION 'ss_app must not be able to DELETE from or TRUNCATE ss_stop_list after pgschema apply';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_proc
        WHERE proname = 'ss_stop_list_write_through'
          AND pronamespace = to_regnamespace(current_schema())
          AND prosrc LIKE '%public.whatsapp_suppressions%'
          AND prosrc LIKE '%public.whatsapp_contacts%'
          AND prosrc LIKE '%public.whatsapp_messages%'
    ) THEN
        RAISE EXCEPTION 'ss_stop_list_write_through must keep the public. qualifier after pgschema apply';
    END IF;
    -- The write-through must still carry the Colony contact and message halves.
    IF NOT EXISTS (
        SELECT 1 FROM pg_proc
        WHERE proname = 'ss_stop_list_write_through'
          AND pronamespace = to_regnamespace(current_schema())
          AND prosrc LIKE '%whatsapp_contacts%' AND prosrc LIKE '%whatsapp_messages%'
    ) THEN
        RAISE EXCEPTION 'ss_stop_list write-through must mirror the Colony opt-out state after pgschema apply';
    END IF;
END $$;

-- The rollup and the lead flags are written only by SECURITY DEFINER trigger and rebuild functions
-- (ruling R166): each is owned by the owner of the table it keeps, pins search_path with pg_temp
-- last, and ss_app (when the role exists) cannot run it by hand. ss_app reads the rollup and
-- cannot write it.
DO $$
DECLARE
    fn text;
    kept regclass;
    table_owner oid;
    rollup regclass := to_regclass(format('%I.%I', current_schema(), 'ss_stage_rollup'));
BEGIN
    IF rollup IS NULL THEN
        RAISE EXCEPTION 'ss_stage_rollup is missing after pgschema apply';
    END IF;
    FOREACH fn IN ARRAY ARRAY['ss_stage_rollup_add', 'ss_stage_rollup_rebuild',
                              'ss_messages_set_wa_flags', 'ss_businesses_rebuild_wa_flags'] LOOP
        kept := CASE WHEN fn LIKE 'ss_stage_rollup%' THEN rollup
                     ELSE to_regclass(format('%I.%I', current_schema(), 'ss_businesses')) END;
        SELECT relowner INTO table_owner FROM pg_class WHERE oid = kept;
        IF NOT EXISTS (
            SELECT 1 FROM pg_proc
            WHERE proname = fn
              AND pronamespace = to_regnamespace(current_schema())
              AND prosecdef
              AND proowner = table_owner
              AND 'search_path=pg_catalog, public, pg_temp' = ANY (proconfig)
        ) THEN
            RAISE EXCEPTION '% must be SECURITY DEFINER, owned by the owner of the table it keeps, with search_path = pg_catalog, public, pg_temp after pgschema apply', fn;
        END IF;
        IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app')
           AND has_function_privilege('ss_app', format('%I.%I()', current_schema(), fn), 'EXECUTE') THEN
            RAISE EXCEPTION '% must not be executable by ss_app after pgschema apply', fn;
        END IF;
    END LOOP;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        IF NOT has_table_privilege('ss_app', rollup, 'SELECT')
           OR has_table_privilege('ss_app', rollup, 'INSERT')
           OR has_table_privilege('ss_app', rollup, 'UPDATE')
           OR has_table_privilege('ss_app', rollup, 'DELETE')
           OR has_table_privilege('ss_app', rollup, 'TRUNCATE') THEN
            RAISE EXCEPTION 'ss_stage_rollup must give ss_app select only after pgschema apply';
        END IF;
    END IF;
END $$;

-- pgschema parses away two things from the Phase 2 desired state, so converge both here: the
-- NULLS LAST of the next-to-offer index (an unscored prospect must come after the best fit, not
-- before it) and two CHECKs that have an OR between branches.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_indexes
        WHERE schemaname = current_schema()
          AND indexname = 'ss_businesses_next_to_offer_idx'
          AND indexdef LIKE '%fit_score DESC NULLS LAST%'
    ) THEN
        DROP INDEX IF EXISTS ss_businesses_next_to_offer_idx;
        CREATE INDEX ss_businesses_next_to_offer_idx
            ON ss_businesses (fit_score DESC NULLS LAST, id DESC)
            WHERE stage = 'not_contacted' AND accepted_at IS NOT NULL;
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_businesses_accepted_by_needs_time'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_businesses'))
    ) THEN
        ALTER TABLE ss_businesses ADD CONSTRAINT ss_businesses_accepted_by_needs_time
            CHECK (accepted_by IS NULL OR accepted_at IS NOT NULL);
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_stop_list_removal_needs_time'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_stop_list'))
    ) THEN
        ALTER TABLE ss_stop_list ADD CONSTRAINT ss_stop_list_removal_needs_time
            CHECK (removed_at IS NOT NULL OR (removed_by IS NULL AND remove_reason IS NULL));
    END IF;
    -- Migration 1130: an active stop list entry holds one canonical number (R160). The CHECK has
    -- an OR between branches, so pgschema parses it away.
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_stop_list_wa_id_check'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_stop_list'))
    ) THEN
        ALTER TABLE ss_stop_list ADD CONSTRAINT ss_stop_list_wa_id_check CHECK (
            removed_at IS NOT NULL
            OR wa_id ~ '^27[1-9][0-9]{8}$'
            OR (wa_id ~ '^[1-9][0-9]{9,14}$' AND wa_id !~ '^27')
        );
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_stop_list_wa_id_check'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_stop_list'))
          AND pg_get_constraintdef(oid) LIKE '%27[1-9][0-9]{8}%'
    ) THEN
        RAISE EXCEPTION 'ss_stop_list_wa_id_check must be the canonical number CHECK after pgschema apply';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_indexes
        WHERE schemaname = current_schema()
          AND indexname = 'ss_businesses_next_to_offer_idx'
          AND indexdef LIKE '%fit_score DESC NULLS LAST%'
    ) THEN
        RAISE EXCEPTION 'ss_businesses_next_to_offer_idx must sort NULLS LAST after pgschema apply';
    END IF;
END $$;

-- Signal Story connections (migration 1007): pgschema does not run seed DML. The 15 rows are the
-- list the Connections screen shows; the registry rows keep the migration lint's allowlist.
INSERT INTO ss_connections (kind) VALUES
    ('whatsapp_business'), ('email_sending'), ('payfast'), ('outscraper'), ('logo_dev'),
    ('ai_account'), ('github'), ('cloudflare'), ('address_registrar'), ('stock_photos'),
    ('website_forms'), ('facebook_instagram'), ('google_business_profile'), ('uptime_checks'),
    ('file_storage')
ON CONFLICT (kind) DO NOTHING;
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_connections', 'Signal Story is a single community; the 15 outside accounts and their sealed keys')
ON CONFLICT (table_name) DO NOTHING;

-- Ruling R121: the one definition of ss_alerts. Migrations 1006 (P1-T14) and 1007 (P1-T15) carry this
-- block byte for byte (both may run first on a database), and schema/schema.sql carries it once.
CREATE TABLE IF NOT EXISTS ss_alerts (
    id          UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    kind        TEXT        NOT NULL CHECK (char_length(kind) BETWEEN 1 AND 64),
    target      TEXT        NOT NULL CHECK (char_length(target) BETWEEN 1 AND 200),
    detail      JSONB       NOT NULL DEFAULT '{}'::jsonb,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    cleared_at  TIMESTAMPTZ
);

CREATE UNIQUE INDEX IF NOT EXISTS ss_alerts_one_open
    ON ss_alerts (kind, target)
    WHERE cleared_at IS NULL;

REVOKE DELETE ON TABLE ss_alerts FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_alerts', 'Signal Story is a single community; raised and cleared alerts')
ON CONFLICT (table_name) DO NOTHING;

-- ss_alerts (ruling R121): CREATE TABLE IF NOT EXISTS is a silent no-op when the table already exists
-- in an older shape, so assert the live catalog has what the canonical block above promises: both
-- length CHECKs, the one-open-alert partial unique index, and no DELETE for the app login.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conrelid = 'public.ss_alerts'::regclass AND contype = 'c'
          AND pg_get_constraintdef(oid) ~ 'char_length\(kind\) >= 1\).*char_length\(kind\) <= 64'
    ) THEN
        RAISE EXCEPTION 'ss_alerts must have its kind length CHECK (1 to 64) after pgschema apply';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conrelid = 'public.ss_alerts'::regclass AND contype = 'c'
          AND pg_get_constraintdef(oid) ~ 'char_length\(target\) >= 1\).*char_length\(target\) <= 200'
    ) THEN
        RAISE EXCEPTION 'ss_alerts must have its target length CHECK (1 to 200) after pgschema apply';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_indexes
        WHERE schemaname = 'public' AND tablename = 'ss_alerts' AND indexname = 'ss_alerts_one_open'
          AND indexdef LIKE 'CREATE UNIQUE INDEX%(kind, target)%WHERE (cleared_at IS NULL)'
    ) THEN
        RAISE EXCEPTION 'ss_alerts must have its one-open-alert partial unique index after pgschema apply';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app')
       AND has_table_privilege('ss_app', 'public.ss_alerts', 'DELETE') THEN
        RAISE EXCEPTION 'ss_app must not be able to DELETE from ss_alerts after pgschema apply';
    END IF;
END $$;

-- Signal Story computers and AI status (migration 1006; ss_alerts is seeded above, once): pgschema does not run seed DML.
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_computers',          'Signal Story is a single community; the computers that run the agents'),
    ('ss_computer_ai_status', 'Signal Story is a single community; each computer''s AI runner check')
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

-- pgschema drops a CHECK that has an OR and a per-key NULLS FIRST, so state them again (idempotent).
-- Phase 5 (migrations 1402 to 1405): five table CHECKs, each added back only when it is missing.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_calls_closed_matches_state'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_calls'))
    ) THEN
        ALTER TABLE ss_calls ADD CONSTRAINT ss_calls_closed_matches_state
            CHECK ((closed_at IS NOT NULL) = (state IN ('done', 'left_list')));
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_step_credits_reversal_has_reason'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_step_credits'))
    ) THEN
        ALTER TABLE ss_step_credits ADD CONSTRAINT ss_step_credits_reversal_has_reason
            CHECK (reverses_id IS NULL OR reason IS NOT NULL);
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_support_assignments_cover_names_who'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_support_assignments'))
    ) THEN
        ALTER TABLE ss_support_assignments ADD CONSTRAINT ss_support_assignments_cover_names_who
            CHECK ((kind = 'cover') = (covers_for IS NOT NULL));
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_payout_runs_approved_is_signed'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_payout_runs'))
    ) THEN
        ALTER TABLE ss_payout_runs ADD CONSTRAINT ss_payout_runs_approved_is_signed
            CHECK (state = 'draft' OR (approved_by IS NOT NULL AND approved_at IS NOT NULL
                                       AND lines_hash IS NOT NULL));
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_payout_runs_paid_is_dated'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_payout_runs'))
    ) THEN
        ALTER TABLE ss_payout_runs ADD CONSTRAINT ss_payout_runs_paid_is_dated
            CHECK ((state = 'paid') = (paid_at IS NOT NULL));
    END IF;
    IF (SELECT count(*) FROM pg_constraint
        WHERE connamespace = to_regnamespace(current_schema())
          AND conname IN ('ss_calls_closed_matches_state', 'ss_step_credits_reversal_has_reason',
                          'ss_support_assignments_cover_names_who', 'ss_payout_runs_approved_is_signed',
                          'ss_payout_runs_paid_is_dated')) <> 5 THEN
        RAISE EXCEPTION 'the Signal Story Phase 5 OR-style CHECKs must exist after pgschema apply';
    END IF;
END $$;

-- Connections (migration 1007): the due-for-a-check index sorts the never-checked rows first.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_index i
        WHERE i.indexrelid = to_regclass(format('%I.%I', current_schema(), 'ss_connections_check_due'))
          AND i.indoption[0] = 2
    ) THEN
        DROP INDEX IF EXISTS ss_connections_check_due;
        CREATE INDEX ss_connections_check_due
            ON ss_connections (last_checked_at NULLS FIRST)
            WHERE status <> 'not_connected';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_index i
        WHERE i.indexrelid = to_regclass(format('%I.%I', current_schema(), 'ss_connections_check_due'))
          AND i.indoption[0] = 2
    ) THEN
        RAISE EXCEPTION 'ss_connections_check_due must sort NULLS FIRST after pgschema apply';
    END IF;
END $$;

-- Signal Story Phase 3 (migration 1205): the notices ledger. pgschema runs no seed DML and no
-- REVOKE, so state both here (idempotent) and assert the result on the live catalog.
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_notices', 'Signal Story single community: every WhatsApp notice, its state, why it was held back or skipped, and when it was opened'),
    ('ss_notice_facts_health', 'Signal Story single community: how many scheduler ticks in a row the facts source failed')
ON CONFLICT (table_name) DO NOTHING;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM _operator_global_tables WHERE table_name = 'ss_notices') THEN
        RAISE EXCEPTION 'ss_notices must be registered in _operator_global_tables after pgschema apply';
    END IF;
    IF NOT EXISTS (SELECT 1 FROM _operator_global_tables WHERE table_name = 'ss_notice_facts_health') THEN
        RAISE EXCEPTION 'ss_notice_facts_health must be registered in _operator_global_tables after pgschema apply';
    END IF;
    -- pgschema drops a CHECK that compares two boolean expressions: state them again here.
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conrelid = to_regclass('ss_notices') AND conname = 'ss_notices_skip_has_reason'
    ) THEN
        ALTER TABLE ss_notices ADD CONSTRAINT ss_notices_skip_has_reason
            CHECK ((state IN ('skipped', 'failed')) = (skip_reason IS NOT NULL));
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conrelid = to_regclass('ss_notices') AND conname = 'ss_notices_sent_is_dated'
    ) THEN
        ALTER TABLE ss_notices ADD CONSTRAINT ss_notices_sent_is_dated
            CHECK ((state = 'sent') = (sent_at IS NOT NULL));
    END IF;
    IF (SELECT count(*) FROM pg_constraint
        WHERE conrelid = to_regclass('ss_notices')
          AND conname IN ('ss_notices_skip_has_reason', 'ss_notices_sent_is_dated')) <> 2 THEN
        RAISE EXCEPTION 'ss_notices must carry both state CHECK constraints after pgschema apply';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        REVOKE DELETE, TRUNCATE ON TABLE ss_notices FROM ss_app;
        IF has_table_privilege('ss_app', 'ss_notices', 'DELETE')
           OR has_table_privilege('ss_app', 'ss_notices', 'TRUNCATE') THEN
            RAISE EXCEPTION 'ss_app must not delete from or truncate ss_notices after pgschema apply';
        END IF;
        REVOKE DELETE, TRUNCATE ON TABLE ss_notice_facts_health FROM ss_app;
        IF has_table_privilege('ss_app', 'ss_notice_facts_health', 'DELETE')
           OR has_table_privilege('ss_app', 'ss_notice_facts_health', 'TRUNCATE') THEN
            RAISE EXCEPTION 'ss_app must not delete from or truncate ss_notice_facts_health after pgschema apply';
        END IF;
    END IF;
END $$;

-- Connections (migration 1009): the WhatsApp health check reads "a webhook event for this number in
-- the last 24 hours" through a partial index on the webhook states. pgschema creates the index from
-- schema.sql, but a database where the index is missing, invalid or not partial would make that read
-- scan the whole message log, so say so loudly instead of running slow.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_index i
        WHERE i.indexrelid = to_regclass(format('%I.%I', current_schema(), 'whatsapp_messages_connection_recent_event'))
          AND i.indisvalid
          AND i.indpred IS NOT NULL
    ) THEN
        DROP INDEX IF EXISTS whatsapp_messages_connection_recent_event;
        CREATE INDEX whatsapp_messages_connection_recent_event
            ON whatsapp_messages (community_id, connection_id, updated_at)
            WHERE state IN ('received', 'delivered', 'read');
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_index i
        WHERE i.indexrelid = to_regclass(format('%I.%I', current_schema(), 'whatsapp_messages_connection_recent_event'))
          AND i.indisvalid
          AND i.indpred IS NOT NULL
    ) THEN
        RAISE EXCEPTION 'whatsapp_messages_connection_recent_event must be a valid partial index after pgschema apply';
    END IF;
END $$;

-- Signal Story Phase 6 trust and stand-in (migrations 1502 and 1505): pgschema does not run seed
-- DML, grants or REVOKEs, so state them here (idempotent), then assert the end state.
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_approval_types',    'Signal Story single community: the 13 kinds of ask and which can be trusted'),
    ('ss_trust',             'Signal Story single community: how much each trustable kind of ask comes to an admin'),
    ('ss_trust_ledger',      'Signal Story single community: append-only record of how each approval went'),
    ('ss_approval_seen',     'Signal Story single community: when an admin first opened an approval'),
    ('ss_trust_hourly',      'Signal Story single community: the trust ledger folded by kind and hour'),
    ('ss_approval_stand_in', 'Signal Story single community: approvals handed to the named stand-in'),
    ('ss_stand_in_runs',     'Signal Story single community: one row each time a stand-in rule acted or held')
ON CONFLICT (table_name) DO NOTHING;

INSERT INTO ss_approval_types (key, label, always_admin, position, agent_slug) VALUES
    ('daily_list_send',           'Sending the daily list of offers',                         false,  1, 'messenger'),
    ('preview_send',              'Sending a preview to an owner',                            false,  2, 'designer'),
    ('posts_schedule',            'Scheduling a week of posts',                               false,  3, 'publisher'),
    ('review_reply',              'Answering a Google review',                                false,  4, 'success'),
    ('small_change',              'Small changes a client asked for',                         false,  5, 'designer'),
    ('address_buy',               'Buying a website address',                                 false,  6, 'designer'),
    ('refund_small',              'Refunds under R500',                                       false,  7, 'bookkeeper'),
    ('entrepreneur_accept',       'Accepting an entrepreneur with a strong voice note',       false,  8, 'support'),
    ('payout_run',                'The monthly payout run',                                   true,   9, 'bookkeeper'),
    ('refund_large',              'Refunds over R500',                                        true,  10, 'bookkeeper'),
    ('price_commission_change',   'Prices, commission and billing rules',                     true,  11, NULL),
    ('remove_person',             'Removing an entrepreneur or a client',                     true,  12, NULL),
    ('agent_instructions_budget', 'An agent''s instructions and budget',                      true,  13, NULL)
ON CONFLICT (key) DO NOTHING;

INSERT INTO ss_trust (approval_type, mode) VALUES
    ('daily_list_send',     'ask'),
    ('preview_send',        'spot_check'),
    ('posts_schedule',      'ask'),
    ('review_reply',        'ask'),
    ('small_change',        'ask'),
    ('address_buy',         'trusted'),
    ('refund_small',        'ask'),
    ('entrepreneur_accept', 'ask')
ON CONFLICT (approval_type) DO NOTHING;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
            ss_approval_types, ss_trust, ss_trust_ledger, ss_approval_seen,
            ss_approval_stand_in, ss_stand_in_runs
        TO ss_app;
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_trust_ledger FROM ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_approval_types, ss_trust FROM ss_app;
        REVOKE UPDATE ON TABLE ss_approval_types FROM ss_app;
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_approval_seen FROM ss_app;
        REVOKE INSERT, UPDATE, DELETE, TRUNCATE ON TABLE ss_trust_hourly FROM ss_app;
        GRANT SELECT ON TABLE ss_trust_hourly TO ss_app;
        REVOKE EXECUTE ON FUNCTION ss_trust_hourly_add(), ss_trust_hourly_rebuild() FROM PUBLIC;
        REVOKE DELETE, TRUNCATE ON TABLE ss_approval_stand_in FROM ss_app;
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_stand_in_runs FROM ss_app;
    END IF;
END $$;

DO $$
BEGIN
    IF (SELECT count(*) FROM ss_approval_types) < 13
       OR (SELECT count(*) FROM ss_approval_types WHERE always_admin) <> 5
       OR (SELECT count(*) FROM ss_trust) < 8 THEN
        RAISE EXCEPTION 'the 13 approval types (5 always admin) and 8 trust rows must exist after pgschema apply';
    END IF;
    IF (SELECT count(*) FROM pg_trigger
        WHERE tgrelid = to_regclass(format('%I.%I', current_schema(), 'ss_trust_ledger'))
          AND tgname IN ('ss_trust_ledger_append_only_rows', 'ss_trust_ledger_append_only_truncate')) <> 2 THEN
        RAISE EXCEPTION 'the trust ledger must refuse UPDATE, DELETE and TRUNCATE after pgschema apply';
    END IF;
    IF (SELECT count(*) FROM pg_trigger
        WHERE tgrelid = to_regclass(format('%I.%I', current_schema(), 'ss_trust_ledger'))
          AND tgname = 'ss_trust_ledger_hourly') <> 1 THEN
        RAISE EXCEPTION 'the trust ledger must keep ss_trust_hourly up to date after pgschema apply';
    END IF;
    IF (SELECT count(*) FROM pg_proc p
        WHERE p.oid IN (to_regprocedure('ss_trust_hourly_add()'), to_regprocedure('ss_trust_hourly_rebuild()'))
          AND p.prosecdef
          AND EXISTS (SELECT 1 FROM unnest(p.proconfig) c WHERE c = 'search_path=pg_catalog, public, pg_temp')) <> 2 THEN
        RAISE EXCEPTION 'the ss_trust_hourly functions must be SECURITY DEFINER with a pinned search_path after pgschema apply';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        IF NOT has_table_privilege('ss_app', 'ss_trust_hourly', 'SELECT')
           OR has_table_privilege('ss_app', 'ss_trust_hourly', 'INSERT')
           OR has_table_privilege('ss_app', 'ss_trust_hourly', 'UPDATE')
           OR has_table_privilege('ss_app', 'ss_trust_hourly', 'DELETE')
           OR has_table_privilege('ss_app', 'ss_trust_hourly', 'TRUNCATE') THEN
            RAISE EXCEPTION 'ss_app must have SELECT only on ss_trust_hourly after pgschema apply';
        END IF;
        IF has_function_privilege('ss_app', 'ss_trust_hourly_add()', 'EXECUTE')
           OR has_function_privilege('ss_app', 'ss_trust_hourly_rebuild()', 'EXECUTE') THEN
            RAISE EXCEPTION 'ss_app must not execute the ss_trust_hourly functions after pgschema apply';
        END IF;
    END IF;
END $$;

-- Phase 6 budgets and browser sites (migrations 1503 and 1506): pgschema parses away the OR-style
-- CHECKs below, does not run the seed rows and does not carry REVOKEs. Converge them here, then assert
-- that they exist. The parity test in buzz-db compares them with the migration-built database.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_agent_schedules_shape'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_agent_schedules'))
    ) THEN
        ALTER TABLE ss_agent_schedules ADD CONSTRAINT ss_agent_schedules_shape CHECK (
            (kind IN ('weekdays', 'every_day') AND weekday IS NULL
                AND from_minute IS NOT NULL AND to_minute IS NOT NULL)
            OR (kind = 'weekly' AND weekday IS NOT NULL AND from_minute IS NOT NULL)
            OR (kind IN ('day_and_night', 'on_trigger') AND weekday IS NULL
                AND from_minute IS NULL AND to_minute IS NULL)
        );
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_browser_sites_no_sign_in_is_read_only'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_browser_sites'))
    ) THEN
        ALTER TABLE ss_browser_sites ADD CONSTRAINT ss_browser_sites_no_sign_in_is_read_only
            CHECK (needs_sign_in OR agents_may = 'read_only');
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_browser_sites_only_a_buying_site_buys'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_browser_sites'))
    ) THEN
        ALTER TABLE ss_browser_sites ADD CONSTRAINT ss_browser_sites_only_a_buying_site_buys
            CHECK (agents_may <> 'buy_from_balance' OR may_buy);
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_browser_sites_no_sign_in_no_sign_in_state'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_browser_sites'))
    ) THEN
        ALTER TABLE ss_browser_sites ADD CONSTRAINT ss_browser_sites_no_sign_in_no_sign_in_state
            CHECK (needs_sign_in OR (signed_in_as IS NULL AND sign_in IS NULL));
    END IF;
END $$;

INSERT INTO ss_agent_schedules (agent, kind, weekday, from_minute, to_minute, label) VALUES
    ('scout',      'weekdays',      NULL, 360,  480,  'Weekdays, 06:00 to 08:00'),
    ('messenger',  'every_day',     NULL, 480,  1080, 'Every day, 08:00 to 18:00'),
    ('designer',   'on_trigger',    NULL, NULL, NULL, 'When an owner says Build it'),
    ('support',    'day_and_night', NULL, NULL, NULL, 'Day and night'),
    ('success',    'day_and_night', NULL, NULL, NULL, 'Day and night'),
    ('publisher',  'weekly',        0,    1080, NULL, 'Sundays, 18:00'),
    ('bookkeeper', 'day_and_night', NULL, NULL, NULL, 'Day and night')
ON CONFLICT (agent) DO NOTHING;

INSERT INTO ss_browser_sites
    (id, label, address, needs_sign_in, signed_in_as, sign_in, used_by, agents_may, may_buy, hourly_limit, position)
VALUES
    ('meta',            'Meta Business Suite',                      'business.facebook.com', true,  'Signal Story', 'good',
        '{publisher}',          'prepare_you_approve', false, 20,   0),
    ('google-business', 'Google Business Profile',                  'business.google.com', true,  'Signal Story', 'good',
        '{success}',            'prepare_you_approve', false, 10,   1),
    ('registrar',       'Address registrar',                        'domains.co.za', true,  'Signal Story', 'good',
        '{designer}',           'buy_from_balance',    true,  5,    2),
    ('lead-pages',      'A lead''s website and public Facebook page', NULL, false, NULL, NULL,
        '{scout,designer}',     'read_only',           false, 60,   3),
    ('maps',            'Google Maps',                              'maps.google.com', false, NULL, NULL,
        '{scout}',              'read_only',           false, 60,   4),
    ('own-sites',       'Our own previews and live websites',       NULL, false, NULL, NULL,
        '{designer}',           'read_only',           false, NULL, 5)
ON CONFLICT (id) DO NOTHING;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_agent_schedules',          'Signal Story single community: the seven agent work windows and On switches'),
    ('ss_agent_usage_daily',        'Signal Story single community: jobs each agent ran per Johannesburg day'),
    ('ss_agent_usage_client_daily', 'Signal Story single community: jobs run for each client per Johannesburg day'),
    ('ss_browser_sites',            'Signal Story single community: the sites an agent may use in the browser'),
    ('ss_browser_site_trust',       'Signal Story single community: what trust covers on a site')
ON CONFLICT (table_name) DO NOTHING;

-- Signal Story Phase 3 (migration 1201): client accounts, portal sessions and custodial keys.
-- pgschema runs no seed DML and no REVOKE, so state both here (idempotent) and assert the result.
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_client_accounts', 'Signal Story single community: the owner portal accounts, one per business with a preview'),
    ('ss_portal_sessions', 'Signal Story single community: signed-in portal browsers, stored as a hash of the cookie'),
    ('ss_portal_keys', 'Signal Story single community: each account''s sealed custodial Nostr key')
ON CONFLICT (table_name) DO NOTHING;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        REVOKE DELETE, TRUNCATE ON TABLE ss_agent_schedules, ss_agent_usage_daily,
            ss_browser_sites, ss_browser_site_trust FROM ss_app;
        REVOKE TRUNCATE ON TABLE ss_agent_usage_client_daily FROM ss_app;
    END IF;
    IF (SELECT count(*) FROM pg_constraint
        WHERE conname IN ('ss_agent_schedules_shape', 'ss_browser_sites_no_sign_in_is_read_only',
                          'ss_browser_sites_only_a_buying_site_buys',
                          'ss_browser_sites_no_sign_in_no_sign_in_state')) <> 4 THEN
        RAISE EXCEPTION 'the Signal Story Phase 6 budget and browser site CHECKs must exist after pgschema apply';
    END IF;
    IF (SELECT count(*) FROM ss_agent_schedules) <> 7 THEN
        RAISE EXCEPTION 'ss_agent_schedules must hold the seven agent windows after pgschema apply';
    END IF;
    IF (SELECT count(*) FROM ss_browser_sites WHERE id IN
            ('meta', 'google-business', 'registrar', 'lead-pages', 'maps', 'own-sites')) <> 6 THEN
        RAISE EXCEPTION 'ss_browser_sites must hold the six seeded sites after pgschema apply';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') AND (
           has_table_privilege('ss_app', 'public.ss_agent_schedules', 'DELETE')
        OR has_table_privilege('ss_app', 'public.ss_agent_usage_daily', 'DELETE')
        OR has_table_privilege('ss_app', 'public.ss_browser_sites', 'DELETE')
        OR has_table_privilege('ss_app', 'public.ss_browser_site_trust', 'DELETE')
        OR NOT has_table_privilege('ss_app', 'public.ss_agent_usage_client_daily', 'DELETE')
        OR NOT has_table_privilege('ss_app', 'public.ss_agent_schedules', 'UPDATE')
        OR NOT has_table_privilege('ss_app', 'public.ss_browser_sites', 'UPDATE')
    ) THEN
        RAISE EXCEPTION 'Phase 6 budget and browser site tables must keep their ss_app rights after pgschema apply';
    END IF;
END $$;

-- Signal Story Phase 6, language and agent rules (migrations 1510 and 1511): pgschema does not run
-- seed DML and does not carry grants or REVOKEs. This block states the end state the migrations
-- leave, and is safe to run again. ss_agent_instructions is append only for the relay role (and
-- is in APPEND_ONLY_LATER in crates/buzz-relay/src/ss/settings_postgres_tests.rs).
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_message_gloss',      'Signal Story single community: the English reading of a French message'),
    ('ss_agent_instructions', 'Signal Story single community: append-only versions of an agent''s instructions'),
    ('ss_agent_permissions',  'Signal Story single community: what each agent may do alone, ask first or never'),
    ('ss_agent_limits',       'Signal Story single community: the numbers each agent works within')
ON CONFLICT (table_name) DO NOTHING;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
            ss_message_gloss, ss_agent_instructions, ss_agent_permissions, ss_agent_limits
        TO ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_message_gloss FROM ss_app;
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_agent_instructions FROM ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_agent_permissions, ss_agent_limits FROM ss_app;
    END IF;
END $$;

DO $$
DECLARE
    tbl text;
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        FOREACH tbl IN ARRAY ARRAY['ss_message_gloss', 'ss_agent_permissions', 'ss_agent_limits'] LOOP
            IF NOT has_table_privilege('ss_app', 'public.' || tbl, 'SELECT')
               OR NOT has_table_privilege('ss_app', 'public.' || tbl, 'INSERT')
               OR NOT has_table_privilege('ss_app', 'public.' || tbl, 'UPDATE')
               OR has_table_privilege('ss_app', 'public.' || tbl, 'DELETE')
               OR has_table_privilege('ss_app', 'public.' || tbl, 'TRUNCATE') THEN
                RAISE EXCEPTION '% must give ss_app select, insert and update only after pgschema apply', tbl;
            END IF;
        END LOOP;
        IF NOT has_table_privilege('ss_app', 'public.ss_agent_instructions', 'SELECT')
           OR NOT has_table_privilege('ss_app', 'public.ss_agent_instructions', 'INSERT')
           OR has_table_privilege('ss_app', 'public.ss_agent_instructions', 'UPDATE')
           OR has_table_privilege('ss_app', 'public.ss_agent_instructions', 'DELETE')
           OR has_table_privilege('ss_app', 'public.ss_agent_instructions', 'TRUNCATE') THEN
            RAISE EXCEPTION 'ss_agent_instructions must be append-only for ss_app after pgschema apply';
        END IF;
    END IF;
    IF (SELECT count(*) FROM _operator_global_tables
         WHERE table_name IN ('ss_message_gloss', 'ss_agent_instructions', 'ss_agent_permissions',
                              'ss_agent_limits')) <> 4 THEN
        RAISE EXCEPTION 'the four Phase 6 language and agent rules tables must be operator-global after pgschema apply';
    END IF;
END $$;

-- Laptop takeover (migration 1206): pgschema does not run seed DML and does not carry REVOKEs.
-- State the end state the migration leaves, and assert it (idempotent).
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_agent_placements',  'Signal Story is a single community; which computer runs the seven agents, with its generation'),
    ('ss_computer_presence', 'Signal Story is a single community; how long each computer has been online without a gap')
ON CONFLICT (table_name) DO NOTHING;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE ss_agent_placements, ss_computer_presence TO ss_app;
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_agent_placements FROM ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_computer_presence FROM ss_app;
        IF NOT has_table_privilege('ss_app', 'public.ss_agent_placements', 'SELECT')
           OR NOT has_table_privilege('ss_app', 'public.ss_agent_placements', 'INSERT')
           OR has_table_privilege('ss_app', 'public.ss_agent_placements', 'UPDATE')
           OR has_table_privilege('ss_app', 'public.ss_agent_placements', 'DELETE')
           OR has_table_privilege('ss_app', 'public.ss_agent_placements', 'TRUNCATE') THEN
            RAISE EXCEPTION 'ss_agent_placements must be read and insert only for ss_app after pgschema apply';
        END IF;
        IF NOT has_table_privilege('ss_app', 'public.ss_computer_presence', 'UPDATE')
           OR has_table_privilege('ss_app', 'public.ss_computer_presence', 'DELETE')
           OR has_table_privilege('ss_app', 'public.ss_computer_presence', 'TRUNCATE') THEN
            RAISE EXCEPTION 'ss_computer_presence must give ss_app select, insert and update only after pgschema apply';
        END IF;
    END IF;
    IF (SELECT count(*) FROM _operator_global_tables
        WHERE table_name IN ('ss_agent_placements', 'ss_computer_presence')) <> 2 THEN
        RAISE EXCEPTION 'the takeover tables must be in the operator-global list after pgschema apply';
    END IF;
    IF (SELECT count(*) FROM _operator_global_tables
         WHERE table_name IN ('ss_client_accounts', 'ss_portal_sessions', 'ss_portal_keys')) <> 3 THEN
        RAISE EXCEPTION 'the three client account tables must be registered in _operator_global_tables after pgschema apply';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        REVOKE DELETE, TRUNCATE ON TABLE ss_client_accounts FROM ss_app;
        REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_portal_keys FROM ss_app;
        IF has_table_privilege('ss_app', 'ss_client_accounts', 'DELETE')
           OR has_table_privilege('ss_app', 'ss_client_accounts', 'TRUNCATE') THEN
            RAISE EXCEPTION 'ss_app must not delete from or truncate ss_client_accounts after pgschema apply';
        END IF;
        IF has_table_privilege('ss_app', 'ss_portal_keys', 'UPDATE')
           OR has_table_privilege('ss_app', 'ss_portal_keys', 'DELETE')
           OR has_table_privilege('ss_app', 'ss_portal_keys', 'TRUNCATE') THEN
            RAISE EXCEPTION 'ss_app must not change, delete from or truncate ss_portal_keys after pgschema apply';
        END IF;
    END IF;
END $$;

    END IF;
END $$;

-- Signal Story Phase 6 channels and inbox (migrations 1500 and 1501): pgschema does not run seed
-- DML and does not carry grants or REVOKEs. This block states the end state the migrations leave,
-- and is safe to run again.
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_channels',            'Signal Story single community: the registry of channels'),
    ('ss_channel_agents',      'Signal Story single community: which agents are in which channel'),
    ('ss_channel_post_rules',  'Signal Story single community: when agents post in a channel'),
    ('ss_channel_admin_prefs', 'Signal Story single community: how much each admin hears about a channel'),
    ('ss_inbox_threads',       'Signal Story single community: the inbox read model, one row per thread'),
    ('ss_inbox_open_asks',     'Signal Story single community: the asks that are open in each inbox thread'),
    ('ss_inbox_follows',       'Signal Story single community: which admin follows which thread'),
    ('ss_inbox_checkpoint',    'Signal Story single community: how far the inbox projector has read')
ON CONFLICT (table_name) DO NOTHING;

-- The seven default channels, in board order, each with its default agents and post rules.
INSERT INTO ss_channels (slug, name, purpose, is_default, position) VALUES
    ('today',         'today',         'What needs doing today.',               true, 1),
    ('outreach',      'outreach',      'Finding and writing to new businesses.', true, 2),
    ('previews',      'previews',      'Previews being built and checked.',      true, 3),
    ('going-live',    'going-live',    'Sites going live.',                      true, 4),
    ('posts',         'posts',         'Posts for clients.',                     true, 5),
    ('money',         'money',         'Payments, refunds and the books.',       true, 6),
    ('entrepreneurs', 'entrepreneurs', 'Entrepreneurs and their clients.',       true, 7)
ON CONFLICT (slug) DO NOTHING;

INSERT INTO ss_channel_post_rules (channel_slug)
SELECT slug FROM ss_channels WHERE is_default
ON CONFLICT (channel_slug) DO NOTHING;

INSERT INTO ss_channel_agents (channel_slug, agent_slug) VALUES
    ('today',         'designer'),
    ('today',         'publisher'),
    ('today',         'success'),
    ('today',         'bookkeeper'),
    ('today',         'scout'),
    ('today',         'messenger'),
    ('today',         'support'),
    ('outreach',      'scout'),
    ('outreach',      'messenger'),
    ('previews',      'designer'),
    ('previews',      'scout'),
    ('previews',      'support'),
    ('going-live',    'designer'),
    ('going-live',    'success'),
    ('posts',         'publisher'),
    ('posts',         'success'),
    ('money',         'bookkeeper'),
    ('money',         'support'),
    ('entrepreneurs', 'support'),
    ('entrepreneurs', 'success')
ON CONFLICT (channel_slug, agent_slug) DO NOTHING;

DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
            ss_channels, ss_channel_agents, ss_channel_post_rules, ss_channel_admin_prefs,
            ss_inbox_threads, ss_inbox_open_asks, ss_inbox_follows, ss_inbox_checkpoint
        TO ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_channels FROM ss_app;
        REVOKE TRUNCATE ON TABLE ss_channel_agents FROM ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_channel_post_rules, ss_channel_admin_prefs FROM ss_app;
        REVOKE DELETE, TRUNCATE ON TABLE ss_inbox_threads, ss_inbox_checkpoint FROM ss_app;
        REVOKE TRUNCATE ON TABLE ss_inbox_open_asks, ss_inbox_follows FROM ss_app;
    END IF;
END $$;

-- Catalog assertions: the seven channels are in board order with their agents, the two unique
-- indexes exist (the position and the case-blind name), and the app role keeps no DELETE on the
-- channel registry or the inbox rows.
DO $$
BEGIN
    IF (SELECT string_agg(slug, ',' ORDER BY position) FROM ss_channels WHERE is_default)
       IS DISTINCT FROM 'today,outreach,previews,going-live,posts,money,entrepreneurs' THEN
        RAISE EXCEPTION 'the seven default channels must be seeded in board order after pgschema apply';
    END IF;
    IF (SELECT count(*) FROM ss_channel_agents) < 20 THEN
        RAISE EXCEPTION 'the default channel agents must be seeded after pgschema apply';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_indexes
        WHERE schemaname = 'public' AND tablename = 'ss_channels' AND indexname = 'ss_channels_name_idx'
          AND indexdef LIKE 'CREATE UNIQUE INDEX%lower(btrim(name))%'
    ) THEN
        RAISE EXCEPTION 'ss_channels must have its case-blind unique name index after pgschema apply';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_indexes
        WHERE schemaname = 'public' AND tablename = 'ss_inbox_threads'
          AND indexname = 'ss_inbox_threads_waiting_idx'
          AND indexdef LIKE '%(waiting_since, thread_id)%WHERE (state = ''waiting''::text)'
    ) THEN
        RAISE EXCEPTION 'ss_inbox_threads must have its partial waiting index after pgschema apply';
    END IF;
    IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app')
       AND (has_table_privilege('ss_app', 'public.ss_channels', 'DELETE')
            OR has_table_privilege('ss_app', 'public.ss_inbox_threads', 'DELETE')) THEN
        RAISE EXCEPTION 'ss_app must not be able to DELETE channels or inbox threads after pgschema apply';
    END IF;
END $$;

-- pgschema drops a table CHECK that compares two boolean expressions, so state the three of
-- ss_inbox_threads again (idempotent), each added back only when it is missing.
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_inbox_threads_waiting_has_since'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_inbox_threads'))
    ) THEN
        ALTER TABLE ss_inbox_threads ADD CONSTRAINT ss_inbox_threads_waiting_has_since
            CHECK ((state = 'waiting') = (waiting_since IS NOT NULL));
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_inbox_threads_waiting_has_ask'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_inbox_threads'))
    ) THEN
        ALTER TABLE ss_inbox_threads ADD CONSTRAINT ss_inbox_threads_waiting_has_ask
            CHECK ((state = 'waiting') <= (ask_id IS NOT NULL));
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint
        WHERE conname = 'ss_inbox_threads_entrepreneur_has_id'
          AND conrelid = to_regclass(format('%I.%I', current_schema(), 'ss_inbox_threads'))
    ) THEN
        ALTER TABLE ss_inbox_threads ADD CONSTRAINT ss_inbox_threads_entrepreneur_has_id
            CHECK ((with_kind = 'entrepreneur') = (with_entrepreneur_id IS NOT NULL));
    END IF;
    IF (SELECT count(*) FROM pg_constraint
        WHERE conname IN ('ss_inbox_threads_waiting_has_since', 'ss_inbox_threads_waiting_has_ask',
                          'ss_inbox_threads_entrepreneur_has_id')) <> 3 THEN
        RAISE EXCEPTION 'the ss_inbox_threads boolean CHECKs must exist after pgschema apply';
    END IF;
END $$;
