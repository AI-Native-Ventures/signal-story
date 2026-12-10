-- Signal Story Phase 2, fix round 1: the stop list screen's held-back count.
--
-- The Stop list screen counts the list items held by the stop list on every page it loads. The count
-- was a scan of ss_daily_list_items, which only grows (one row per business per day's list). A
-- partial index over just the held rows makes it an index only count: it costs the held rows (a
-- tenth or fewer of the table), not the table.
--
-- COST SHAPE: 500,000 items at ten times launch, a tenth held: the count reads about 50,000 index
-- entries (measured in stop_list_scale_postgres_tests.rs, plan in the PR).

CREATE INDEX ss_daily_list_items_held_idx
    ON ss_daily_list_items (list_id) WHERE state = 'held_by_stop';
