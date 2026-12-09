-- Signal Story Phase 4 grants for the restricted relay role ss_app, stated once for every table
-- 1300 to 1306 create. The default privileges set by 1002 hand a new table SELECT, INSERT, UPDATE
-- and DELETE, and each creating migration already revokes what its tables must not have. This file
-- states the whole set in one place and makes it right even if a table was created by a role the
-- defaults do not cover.
--
--   Read, insert and change rows (SELECT, INSERT, UPDATE), no delete, no truncate:
--     ss_posts, ss_post_weeks, ss_client_prefs, ss_requests, ss_request_files, ss_addons,
--     ss_client_access, ss_golive, ss_charges, ss_dunning, ss_site_serving, ss_cancellations,
--     ss_buyouts
--   Read, insert, change AND delete (SELECT, INSERT, UPDATE, DELETE), no truncate:
--     ss_client_roles   the one exception: P4-T34 removes a helper by deleting their row, and the
--                       table has no removed_at column.
--   Append-only: read and insert only (SELECT, INSERT):
--     ss_subscription_events, ss_mrr_snapshots
--
-- No table gets TRUNCATE or any schema right. The append-only pair is also in the guard test's
-- APPEND_ONLY_LATER list (crates/buzz-relay/src/ss/settings_postgres_tests.rs).
--
-- Cost shape: catalog statements only, no table scans. Run once.

GRANT SELECT, INSERT, UPDATE ON TABLE
    ss_posts,
    ss_post_weeks,
    ss_client_prefs,
    ss_requests,
    ss_request_files,
    ss_addons,
    ss_client_access,
    ss_golive,
    ss_charges,
    ss_dunning,
    ss_site_serving,
    ss_cancellations,
    ss_buyouts
TO ss_app;
REVOKE DELETE, TRUNCATE ON TABLE
    ss_posts,
    ss_post_weeks,
    ss_client_prefs,
    ss_requests,
    ss_request_files,
    ss_addons,
    ss_client_access,
    ss_golive,
    ss_charges,
    ss_dunning,
    ss_site_serving,
    ss_cancellations,
    ss_buyouts
FROM ss_app;

GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE ss_client_roles TO ss_app;
REVOKE TRUNCATE ON TABLE ss_client_roles FROM ss_app;

GRANT SELECT, INSERT ON TABLE ss_subscription_events, ss_mrr_snapshots TO ss_app;
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_subscription_events, ss_mrr_snapshots FROM ss_app;

-- The identity sequence of the events table: next value and read, no setval.
GRANT USAGE, SELECT ON SEQUENCE ss_subscription_events_id_seq TO ss_app;
REVOKE UPDATE ON SEQUENCE ss_subscription_events_id_seq FROM ss_app;
