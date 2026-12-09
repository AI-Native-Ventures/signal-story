-- Signal Story Phase 4, revenue: one row per day with the monthly recurring revenue and how it
-- moved. Written once a day, never changed: the app role can insert and read, not update or delete
-- (a second write for the same day hits the primary key and is ignored by the writer).
--
-- All money is whole cents in bigint, zero or more. The moves are magnitudes: new_cents,
-- addon_cents and upgraded_cents are added, cancelled_cents is taken away.
--
-- COST SHAPE: one row a day: 365 a year. The overview reads at most 400 rows by primary key range
-- (13 months of days plus year ends). Writing a snapshot is one insert.

CREATE TABLE ss_mrr_snapshots (
    day              DATE        PRIMARY KEY,
    mrr_cents        BIGINT      NOT NULL CHECK (mrr_cents >= 0),
    clients          INTEGER     NOT NULL CHECK (clients >= 0),
    plan1_clients    INTEGER     NOT NULL CHECK (plan1_clients >= 0),
    plan2_clients    INTEGER     NOT NULL CHECK (plan2_clients >= 0),
    addon_clients    INTEGER     NOT NULL CHECK (addon_clients >= 0),
    new_cents        BIGINT      NOT NULL CHECK (new_cents >= 0),
    addon_cents      BIGINT      NOT NULL CHECK (addon_cents >= 0),
    upgraded_cents   BIGINT      NOT NULL CHECK (upgraded_cents >= 0),
    cancelled_cents  BIGINT      NOT NULL CHECK (cancelled_cents >= 0),
    joined           INTEGER     NOT NULL CHECK (joined >= 0),
    left_count       INTEGER     NOT NULL CHECK (left_count >= 0),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Append-only (the rule 1002 sets for tables created later). 1309 states the whole set.
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_mrr_snapshots FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_mrr_snapshots', 'Signal Story single community: append-only daily revenue snapshots');
