-- Signal Story runs exactly one community. Every request host resolves to it in code
-- (`buzz_core::tenant::SS_COMMUNITY_ID`), so this row is what every community-scoped table
-- points at. The id is fixed so code, tests and other environments agree on it.
--
-- Cost shape: one insert of one row, run once.

INSERT INTO communities (id, host)
VALUES ('5195e000-0000-4000-8000-000000000001', 'signalstory.co.za')
ON CONFLICT (id) DO NOTHING;
