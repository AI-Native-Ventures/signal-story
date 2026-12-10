-- Signal Story Phase 2, the per-business test clock: how far one business's calendar is moved
-- ahead, and whether its next payment is forced to decline. The only storage for per-business
-- clock offsets: Phase 4 does not create a clock table.
--
-- The table is created on every database, but it is only ever read or written when SS_ENV is dev
-- or canary: the clock code and its endpoints refuse to run anywhere else (the relay refuses to
-- start with the test endpoints on in production). business_id is a plain uuid so a stand-in
-- business can be moved in a test.
--
-- COST SHAPE: one row per business under test, a few at a time. Read and written by primary key.

CREATE TABLE ss_test_clock (
    business_id     UUID        PRIMARY KEY,
    offset_seconds  BIGINT      NOT NULL DEFAULT 0,
    force_decline   BOOLEAN     NOT NULL DEFAULT false,
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_test_clock', 'Signal Story single community: per-business test clock offsets (dev and canary only)');
