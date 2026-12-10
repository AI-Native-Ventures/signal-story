-- Signal Story admin invites carry the invited person's name (Invite a person board: Name).
--
-- The name the inviting admin types becomes ss_admins.name when the invite is accepted (the
-- person can correct it on the accept screen). The CHECK is the one on ss_admins.name: trimmed,
-- 1 to 100 characters. The column is nullable at the database level (rows made before this
-- migration have no name, and the invite routes always require one); an accept with no name
-- from either side is refused by the route.
--
-- Cost shape: catalog change only. ADD COLUMN with no default does not rewrite the table, and
-- the CHECK on a nullable column with no rows to prove is instant.

ALTER TABLE ss_admin_invites
    ADD COLUMN name TEXT CHECK (char_length(btrim(name)) BETWEEN 1 AND 100);
