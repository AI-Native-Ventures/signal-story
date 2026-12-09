-- Signal Story Phase 4 grants for the restricted relay role ss_app, stated once for every table
-- 1300 to 1306 create. The default privileges set by 1002 already hand a new table to ss_app, so
-- this file adds nothing by accident: it makes the whole Phase 4 set readable in one place and
-- stays right if a table was created by a role the defaults do not cover.
--
--   Read, insert and change rows (SELECT, INSERT, UPDATE, DELETE):
--     ss_posts, ss_post_weeks, ss_client_prefs, ss_requests, ss_request_files, ss_addons,
--     ss_client_access, ss_golive, ss_client_roles, ss_dunning, ss_site_serving, ss_buyouts
--   Read, insert and change, but never delete (SELECT, INSERT, UPDATE):
--     ss_charges, ss_cancellations
--   Append-only: read and insert only (SELECT, INSERT):
--     ss_subscription_events, ss_mrr_snapshots
--
-- No table gets TRUNCATE or any schema right. The append-only pair is also in the guard test's
-- APPEND_ONLY_LATER list (crates/buzz-relay/src/ss/settings_postgres_tests.rs).
--
-- Cost shape: catalog statements only, no table scans. Run once.

GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
    ss_posts,
    ss_post_weeks,
    ss_client_prefs,
    ss_requests,
    ss_request_files,
    ss_addons,
    ss_client_access,
    ss_golive,
    ss_client_roles,
    ss_dunning,
    ss_site_serving,
    ss_buyouts
TO ss_app;

GRANT SELECT, INSERT, UPDATE ON TABLE ss_charges, ss_cancellations TO ss_app;
REVOKE DELETE, TRUNCATE ON TABLE ss_charges, ss_cancellations FROM ss_app;

GRANT SELECT, INSERT ON TABLE ss_subscription_events, ss_mrr_snapshots TO ss_app;
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_subscription_events, ss_mrr_snapshots FROM ss_app;

-- The identity sequence of the events table: next value and read, no setval.
GRANT USAGE, SELECT ON SEQUENCE ss_subscription_events_id_seq TO ss_app;
REVOKE UPDATE ON SEQUENCE ss_subscription_events_id_seq FROM ss_app;
