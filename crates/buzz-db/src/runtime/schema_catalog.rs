//! Catalog snapshot and diff used by the schema parity test.
//!
//! `schema/schema.sql` (applied by `pgschema`, then `scripts/reconcile-schema-after-pgschema.sql`)
//! and the migrations in `migrations/` are two independent sources of one schema. The parity test
//! builds a database each way and compares the two catalogs with [`snapshot`] and [`diff`].
//!
//! The snapshot reads the PostgreSQL catalogs of the `public` schema (the only schema any
//! migration creates objects in; the extension-owned objects of `pgcrypto` are left out) and
//! returns one text line per object, per category:
//!
//! - `extension`, `type` (enums and domains), `sequence`
//! - `table` (kind, persistence, owner, row security, replica identity, storage options,
//!   partition key and bound, parent)
//! - `column` (type, nullability, default, identity, generated, non-default collation), keyed by
//!   name because migrations append columns while desired state declares them inline
//! - `constraint` (primary key, unique, CHECK, foreign key, exclusion, with `pg_get_constraintdef`
//!   and deferrability); constraints a partition inherits from its parent are left out, and so
//!   are the NOT NULL constraints PostgreSQL 18 lists (nullability is compared on the column)
//! - `index` (full definition and `indoption`), `view` (definition), `statistics`
//! - `function` (signature, result, language, security definer, volatility, parallel safety,
//!   strictness, owner and `proconfig`) and `function_body` (the source with whitespace collapsed
//!   outside string literals, quoted identifiers and dollar-quoted text, which stay byte-exact; see
//!   [`normalise_body`])
//! - `trigger` (full definition and enabled state), `policy` (row-level security policies)
//! - `grant` (table, view and sequence privileges, column privileges, function privileges, the
//!   schema's privileges and the default privileges, one line per grantee)
//! - `seed` (the rows the migrations insert: the community, the settings defaults and the
//!   operator-global table registry)
//!
//! The snapshot does not compare comments, ownership of the schema itself, or the data of any
//! other table.
//!
//! The snapshot is independent of the role that ran the migrations: wherever a catalog names the
//! connecting role (an owner, a grantee, a default-privilege role) it is shown as `<owner>`, so the
//! test does not need a role named `buzz`. It does need a role that can create databases and roles
//! (a superuser in CI), because it builds two probe databases and creates `ss_app` when absent.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::{AssertSqlSafe, PgPool};

/// One `(category, object)` key and its definition text.
pub(crate) type Snapshot = BTreeMap<(String, String), String>;

const EXTENSIONS: &str = "SELECT e.extname, 'schema=' || e.extnamespace::regnamespace::text \
     FROM pg_extension e";

const TYPES: &str = "\
SELECT t.typname, 'enum ' || string_agg(e.enumlabel, ',' ORDER BY e.enumsortorder)
  FROM pg_type t
  JOIN pg_enum e ON e.enumtypid = t.oid
  JOIN pg_namespace n ON n.oid = t.typnamespace
 WHERE n.nspname = 'public'
 GROUP BY t.typname
UNION ALL
SELECT t.typname, concat_ws(' ', 'domain', format_type(t.typbasetype, t.typtypmod),
       CASE WHEN t.typnotnull THEN 'NOT NULL' END, 'default=' || t.typdefault)
  FROM pg_type t
  JOIN pg_namespace n ON n.oid = t.typnamespace
 WHERE n.nspname = 'public' AND t.typtype = 'd'";

const SEQUENCES: &str = "\
SELECT c.relname,
       concat_ws(' ', format_type(s.seqtypid, NULL), 'start=' || s.seqstart,
                 'increment=' || s.seqincrement, 'min=' || s.seqmin, 'max=' || s.seqmax,
                 'cache=' || s.seqcache, 'cycle=' || s.seqcycle::text,
                 'owned_by=' || coalesce((
                     SELECT oc.relname || '.' || oa.attname
                       FROM pg_depend d
                       JOIN pg_class oc ON oc.oid = d.refobjid
                       JOIN pg_attribute oa ON oa.attrelid = d.refobjid
                                           AND oa.attnum = d.refobjsubid
                      WHERE d.classid = 'pg_class'::regclass
                        AND d.refclassid = 'pg_class'::regclass
                        AND d.objid = c.oid AND d.deptype IN ('a', 'i')), '-'))
  FROM pg_sequence s
  JOIN pg_class c ON c.oid = s.seqrelid
  JOIN pg_namespace n ON n.oid = c.relnamespace
 WHERE n.nspname = 'public'";

const TABLES: &str = "\
SELECT c.relname,
       concat_ws(' ', 'kind=' || c.relkind::text, 'persistence=' || c.relpersistence::text,
                 'owner=' || ROLE(c.relowner),
                 'rls=' || c.relrowsecurity::text || '/' || c.relforcerowsecurity::text,
                 'replident=' || c.relreplident::text,
                 'options=' || coalesce(c.reloptions::text, '-'),
                 'partkey=' || coalesce(pg_get_partkeydef(c.oid), '-'),
                 'bound=' || coalesce(pg_get_expr(c.relpartbound, c.oid), '-'),
                 'parent=' || coalesce((SELECT p.relname FROM pg_inherits i
                                          JOIN pg_class p ON p.oid = i.inhparent
                                         WHERE i.inhrelid = c.oid), '-'))
  FROM pg_class c
  JOIN pg_namespace n ON n.oid = c.relnamespace
 WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p')";

const COLUMNS: &str = "\
SELECT c.relname || '.' || a.attname,
       concat_ws(' ', format_type(a.atttypid, a.atttypmod),
                 CASE WHEN a.attnotnull THEN 'NOT NULL' ELSE 'NULL' END,
                 'default=' || coalesce(pg_get_expr(d.adbin, d.adrelid), '-'),
                 'identity=' || nullif(a.attidentity::text, ''),
                 'generated=' || nullif(a.attgenerated::text, ''),
                 'collation=' || CASE WHEN a.attcollation <> 0 AND a.attcollation <> t.typcollation
                                      THEN co.collname END)
  FROM pg_attribute a
  JOIN pg_class c ON c.oid = a.attrelid
  JOIN pg_namespace n ON n.oid = c.relnamespace
  JOIN pg_type t ON t.oid = a.atttypid
  LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum
  LEFT JOIN pg_collation co ON co.oid = a.attcollation
 WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p', 'v', 'm')
   AND a.attnum > 0 AND NOT a.attisdropped";

const CONSTRAINTS: &str = "\
SELECT c.relname::text || '.' || (CASE WHEN k.contype = 'c' AND k.conname ~ '_check[0-9]*$'
                                THEN 'check:' || regexp_replace(pg_get_constraintdef(k.oid), '\\s+', ' ', 'g')
                                ELSE k.conname::text END),
       concat_ws(' ', k.contype::text, pg_get_constraintdef(k.oid),
                 CASE WHEN k.condeferrable THEN 'deferrable' END,
                 CASE WHEN k.condeferred THEN 'initially-deferred' END,
                 CASE WHEN NOT k.convalidated THEN 'NOT VALID' END)
  FROM pg_constraint k
  JOIN pg_class c ON c.oid = k.conrelid
  JOIN pg_namespace n ON n.oid = c.relnamespace
 WHERE n.nspname = 'public' AND k.contype IN ('p', 'u', 'c', 'f', 'x', 't')
   AND k.conparentid = 0";

const INDEXES: &str = "\
SELECT t.relname || '.' || ic.relname,
       pg_get_indexdef(i.indexrelid) || ' indoption=' || i.indoption::int2[]::text
           || CASE WHEN i.indisvalid THEN '' ELSE ' INVALID' END
  FROM pg_index i
  JOIN pg_class ic ON ic.oid = i.indexrelid
  JOIN pg_class t ON t.oid = i.indrelid
  JOIN pg_namespace n ON n.oid = t.relnamespace
 WHERE n.nspname = 'public'";

const VIEWS: &str = "\
SELECT c.relname, c.relkind::text || ' ' || pg_get_viewdef(c.oid)
  FROM pg_class c
  JOIN pg_namespace n ON n.oid = c.relnamespace
 WHERE n.nspname = 'public' AND c.relkind IN ('v', 'm')";

const STATISTICS: &str = "\
SELECT s.stxname, pg_get_statisticsobjdef(s.oid)
  FROM pg_statistic_ext s
  JOIN pg_namespace n ON n.oid = s.stxnamespace
 WHERE n.nspname = 'public'";

const FUNCTIONS: &str = "\
SELECT p.proname || '(' || pg_get_function_identity_arguments(p.oid) || ')',
       concat_ws(' ', 'kind=' || p.prokind::text, 'returns=' || pg_get_function_result(p.oid),
                 'lang=' || l.lanname, 'secdef=' || p.prosecdef::text,
                 'volatility=' || p.provolatile::text, 'parallel=' || p.proparallel::text,
                 'strict=' || p.proisstrict::text, 'leakproof=' || p.proleakproof::text,
                 'owner=' || ROLE(p.proowner),
                 'config=' || coalesce(p.proconfig::text, '-'))
  FROM pg_proc p
  JOIN pg_namespace n ON n.oid = p.pronamespace
  JOIN pg_language l ON l.oid = p.prolang
 WHERE n.nspname = 'public'
   AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_proc'::regclass
                      AND d.objid = p.oid AND d.deptype = 'e')";

/// The raw source of each function; [`snapshot`] normalises it with [`normalise_body`].
const FUNCTION_BODIES: &str = "\
SELECT p.proname || '(' || pg_get_function_identity_arguments(p.oid) || ')',
       coalesce(p.prosrc, '')
  FROM pg_proc p
  JOIN pg_namespace n ON n.oid = p.pronamespace
 WHERE n.nspname = 'public'
   AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_proc'::regclass
                      AND d.objid = p.oid AND d.deptype = 'e')";

const TRIGGERS: &str = "\
SELECT c.relname || '.' || t.tgname, pg_get_triggerdef(t.oid) || ' enabled=' || t.tgenabled::text
  FROM pg_trigger t
  JOIN pg_class c ON c.oid = t.tgrelid
  JOIN pg_namespace n ON n.oid = c.relnamespace
 WHERE n.nspname = 'public' AND NOT t.tgisinternal";

const POLICIES: &str = "\
SELECT c.relname || '.' || p.polname,
       concat_ws(' ', 'cmd=' || p.polcmd::text, 'permissive=' || p.polpermissive::text,
                 'roles=' || coalesce((SELECT string_agg(
                         CASE WHEN r = 0 THEN 'public' ELSE ROLE(r) END, ',' ORDER BY r)
                       FROM unnest(p.polroles) AS r), '-'),
                 'using=' || coalesce(pg_get_expr(p.polqual, p.polrelid), '-'),
                 'check=' || coalesce(pg_get_expr(p.polwithcheck, p.polrelid), '-'))
  FROM pg_policy p
  JOIN pg_class c ON c.oid = p.polrelid
  JOIN pg_namespace n ON n.oid = c.relnamespace
 WHERE n.nspname = 'public'";

/// One line per object and grantee. A NULL ACL is the owner-only default, expanded with
/// `acldefault` so an object that was never granted anything compares equal to one whose ACL
/// was rewritten to the same thing.
const GRANTS: &str = "\
SELECT 'relation:' || c.relname || ':' || CASE WHEN x.grantee = 0 THEN 'PUBLIC'
                                              ELSE ROLE(x.grantee) END,
       string_agg(x.privilege_type || CASE WHEN x.is_grantable THEN '*' ELSE '' END, ','
                  ORDER BY x.privilege_type)
  FROM pg_class c
  JOIN pg_namespace n ON n.oid = c.relnamespace
  CROSS JOIN LATERAL aclexplode(coalesce(c.relacl,
       acldefault((CASE WHEN c.relkind = 'S' THEN 's' ELSE 'r' END)::\"char\", c.relowner))) x
 WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p', 'v', 'm', 'S', 'f')
 GROUP BY c.relname, x.grantee
UNION ALL
SELECT 'column:' || c.relname || '.' || a.attname || ':' || CASE WHEN x.grantee = 0 THEN 'PUBLIC'
                                                                ELSE ROLE(x.grantee) END,
       string_agg(x.privilege_type || CASE WHEN x.is_grantable THEN '*' ELSE '' END, ','
                  ORDER BY x.privilege_type)
  FROM pg_attribute a
  JOIN pg_class c ON c.oid = a.attrelid
  JOIN pg_namespace n ON n.oid = c.relnamespace
  CROSS JOIN LATERAL aclexplode(a.attacl) x
 WHERE n.nspname = 'public' AND a.attacl IS NOT NULL AND NOT a.attisdropped
 GROUP BY c.relname, a.attname, x.grantee
UNION ALL
SELECT 'function:' || p.proname || '(' || pg_get_function_identity_arguments(p.oid) || '):'
           || CASE WHEN x.grantee = 0 THEN 'PUBLIC' ELSE ROLE(x.grantee) END,
       string_agg(x.privilege_type || CASE WHEN x.is_grantable THEN '*' ELSE '' END, ','
                  ORDER BY x.privilege_type)
  FROM pg_proc p
  JOIN pg_namespace n ON n.oid = p.pronamespace
  CROSS JOIN LATERAL aclexplode(coalesce(p.proacl, acldefault('f'::\"char\", p.proowner))) x
 WHERE n.nspname = 'public'
   AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_proc'::regclass
                      AND d.objid = p.oid AND d.deptype = 'e')
 GROUP BY p.oid, p.proname, x.grantee
UNION ALL
SELECT 'schema:public:' || CASE WHEN x.grantee = 0 THEN 'PUBLIC' ELSE ROLE(x.grantee) END,
       string_agg(x.privilege_type || CASE WHEN x.is_grantable THEN '*' ELSE '' END, ','
                  ORDER BY x.privilege_type)
  FROM pg_namespace n
  CROSS JOIN LATERAL aclexplode(coalesce(n.nspacl, acldefault('n'::\"char\", n.nspowner))) x
 WHERE n.nspname = 'public'
 GROUP BY x.grantee
UNION ALL
SELECT 'default:' || ROLE(d.defaclrole) || ':' || d.defaclobjtype::text || ':'
           || coalesce(d.defaclnamespace::regnamespace::text, 'all-schemas') || ':'
           || CASE WHEN x.grantee = 0 THEN 'PUBLIC' ELSE ROLE(x.grantee) END,
       string_agg(x.privilege_type || CASE WHEN x.is_grantable THEN '*' ELSE '' END, ','
                  ORDER BY x.privilege_type)
  FROM pg_default_acl d
  CROSS JOIN LATERAL aclexplode(d.defaclacl) x
 WHERE d.defaclnamespace = 0 OR d.defaclnamespace = 'public'::regnamespace
 GROUP BY d.oid, d.defaclrole, d.defaclobjtype, d.defaclnamespace, x.grantee";

const SEEDS: &str = "\
SELECT 'communities:' || id::text, host FROM communities
UNION ALL
SELECT 'ss_settings:' || key || ':' || version::text, value::text FROM ss_settings
UNION ALL
SELECT '_operator_global_tables:' || table_name, reason FROM _operator_global_tables";

/// Every category with the query that fills it, in report order.
const CATEGORIES: [(&str, &str); 15] = [
    ("extension", EXTENSIONS),
    ("type", TYPES),
    ("sequence", SEQUENCES),
    ("table", TABLES),
    ("column", COLUMNS),
    ("constraint", CONSTRAINTS),
    ("index", INDEXES),
    ("view", VIEWS),
    ("statistics", STATISTICS),
    ("function", FUNCTIONS),
    ("function_body", FUNCTION_BODIES),
    ("trigger", TRIGGERS),
    ("policy", POLICIES),
    ("grant", GRANTS),
    ("seed", SEEDS),
];

/// The names of the `events` partitions, which are folded into `events_pN`.
const PARTITION_NAMES: &str = "events_p(_past|_future|[0-9]{4}_[0-9]{2})";

/// Read the catalog of `pool` into a [`Snapshot`].
pub(crate) async fn snapshot(pool: &PgPool) -> Snapshot {
    let mut out = Snapshot::new();
    for (category, template) in CATEGORIES {
        let sql = expand_roles(template);
        // Two normalisations, applied to every category: the monthly `events` partitions
        // are folded into one name (they are created on a schedule, and each carries the same
        // definitions), and the migration ledger `_sqlx_migrations` is left out (only the
        // migrations create it).
        let wrapped = format!(
            "SELECT regexp_replace(q.o, '{PARTITION_NAMES}', 'events_pN', 'g'), \
                    string_agg(regexp_replace(q.d, '{PARTITION_NAMES}', 'events_pN', 'g'), \
                               ' ;; ' ORDER BY q.d) \
               FROM ({sql}) AS q(o, d) \
              WHERE q.o !~ '_sqlx_migrations' \
              GROUP BY 1"
        );
        let rows: Vec<(String, String)> = sqlx::query_as(AssertSqlSafe(wrapped))
            .fetch_all(pool)
            .await
            .unwrap_or_else(|error| panic!("read the {category} catalog: {error}"));
        for (object, definition) in rows {
            let definition = if category == "function_body" {
                normalise_body(&definition)
            } else {
                definition
            };
            let previous = out.insert((category.to_owned(), object.clone()), definition);
            assert!(
                previous.is_none(),
                "the {category} catalog returned {object} twice"
            );
        }
    }
    out
}

/// Replace every `ROLE(<oid expression>)` in `sql` with SQL that names the role, except that the
/// connecting role (the one that ran the migrations and owns every object) is shown as `<owner>`.
/// This keeps the snapshot, and the hashes in the known-drift file, independent of the role name.
fn expand_roles(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 256);
    let mut rest = sql;
    while let Some(start) = rest.find("ROLE(") {
        out.push_str(&rest[..start]);
        let args_start = start + "ROLE(".len();
        let mut depth = 1usize;
        let mut end = args_start;
        for (offset, c) in rest[args_start..].char_indices() {
            match c {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = args_start + offset;
                        break;
                    }
                }
                _ => {}
            }
        }
        assert!(depth == 0, "unbalanced ROLE( in a catalog query");
        let oid = &rest[args_start..end];
        out.push_str(&format!(
            "(CASE WHEN ({oid}) = (SELECT rl.oid FROM pg_roles rl WHERE rl.rolname = current_user) \
             THEN '<owner>' ELSE pg_get_userbyid({oid}) END)"
        ));
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Normalise a function body for comparison: whitespace outside string literals, quoted
/// identifiers and dollar-quoted text collapses to one space (and the ends are trimmed), and
/// nothing else changes. The contents of `'...'` (including `E'...'` with backslash escapes),
/// `"..."` and `$tag$...$tag$` stay byte-exact, so a changed message, pattern or setting name is a
/// difference. Comments stay (their whitespace collapses like code) and an apostrophe inside a
/// comment does not open a literal. The `public.` qualifier is NOT removed: the two builds'
/// bodies are compared as written.
pub(crate) fn normalise_body(source: &str) -> String {
    normalise_body_with(source, false)
}

/// True when `chars[i..]` starts a `public.` qualifier: not part of a longer identifier or a
/// qualified name.
fn at_public_qualifier(chars: &[char], i: usize) -> bool {
    let word: Vec<char> = "public.".chars().collect();
    i + word.len() <= chars.len()
        && chars[i..i + word.len()]
            .iter()
            .zip(&word)
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
        && (i == 0 || !(chars[i - 1].is_alphanumeric() || matches!(chars[i - 1], '_' | '.' | '$')))
}

/// [`normalise_body`], optionally also removing the `public.` qualifier from code and comments
/// (never from literals, quoted identifiers or dollar-quoted text).
fn normalise_body_with(source: &str, strip_public: bool) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut pending_space = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            pending_space = true;
            i += 1;
            continue;
        }
        if pending_space && !out.is_empty() {
            out.push(' ');
        }
        pending_space = false;
        let next = chars.get(i + 1).copied();
        match c {
            '-' if next == Some('-') => {
                // Line comment: whitespace collapses, the newline ends it.
                while i < chars.len() && chars[i] != '\n' {
                    if strip_public && at_public_qualifier(&chars, i) {
                        i += "public.".len();
                        continue;
                    }
                    if chars[i].is_whitespace() {
                        if !out.ends_with(' ') {
                            out.push(' ');
                        }
                    } else {
                        out.push(chars[i]);
                    }
                    i += 1;
                }
                pending_space = true;
            }
            '/' if next == Some('*') => {
                // Block comment: whitespace collapses.
                out.push_str("/*");
                i += 2;
                while i < chars.len() {
                    if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                        out.push_str("*/");
                        i += 2;
                        break;
                    }
                    if strip_public && at_public_qualifier(&chars, i) {
                        i += "public.".len();
                        continue;
                    }
                    if chars[i].is_whitespace() {
                        if !out.ends_with(' ') {
                            out.push(' ');
                        }
                    } else {
                        out.push(chars[i]);
                    }
                    i += 1;
                }
            }
            '\'' => {
                // An E'...' string treats a backslash as an escape.
                let escapes = i > 0
                    && matches!(chars[i - 1], 'e' | 'E')
                    && (i < 2 || !(chars[i - 2].is_alphanumeric() || chars[i - 2] == '_'));
                out.push('\'');
                i += 1;
                while i < chars.len() {
                    let ch = chars[i];
                    out.push(ch);
                    i += 1;
                    if escapes && ch == '\\' && i < chars.len() {
                        out.push(chars[i]);
                        i += 1;
                    } else if ch == '\'' {
                        if chars.get(i) == Some(&'\'') {
                            out.push('\'');
                            i += 1;
                        } else {
                            break;
                        }
                    }
                }
            }
            '"' => {
                out.push('"');
                i += 1;
                while i < chars.len() {
                    let ch = chars[i];
                    out.push(ch);
                    i += 1;
                    if ch == '"' {
                        if chars.get(i) == Some(&'"') {
                            out.push('"');
                            i += 1;
                        } else {
                            break;
                        }
                    }
                }
            }
            '$' => {
                // $tag$ ... $tag$ (the tag may be empty); $1 is a parameter, not a quote.
                let mut j = i + 1;
                while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_') {
                    j += 1;
                }
                let is_tag = j < chars.len()
                    && chars[j] == '$'
                    && !chars.get(i + 1).is_some_and(|d| d.is_ascii_digit());
                if is_tag {
                    let tag: Vec<char> = chars[i..=j].to_vec();
                    out.extend(&tag);
                    let body_start = j + 1;
                    let end = (body_start..chars.len())
                        .find(|&k| chars[k..].starts_with(&tag[..]))
                        .map_or(chars.len(), |k| k + tag.len());
                    out.extend(&chars[body_start..end]);
                    i = end;
                } else {
                    out.push('$');
                    i += 1;
                }
            }
            _ => {
                if strip_public && at_public_qualifier(&chars, i) {
                    i += "public.".len();
                } else {
                    out.push(c);
                    i += 1;
                }
            }
        }
    }
    out
}

/// Function bodies that differ between the builds only by the `public.` qualifier, which pgschema
/// removes when it re-emits a body. They are accepted as equal, and the parity test asserts the
/// exact list (see `ACCEPTED_QUALIFIER_ONLY`) so no other function can hide behind this.
pub(crate) fn qualifier_only_bodies(desired: &Snapshot, migrated: &Snapshot) -> Vec<String> {
    migrated
        .iter()
        .filter(|((category, _), _)| category == "function_body")
        .filter_map(|(key, migrated_body)| {
            let desired_body = desired.get(key)?;
            (desired_body != migrated_body
                && normalise_body_with(desired_body, true)
                    == normalise_body_with(migrated_body, true))
            .then(|| key.1.clone())
        })
        .collect()
}

/// Where two long strings first differ, with a little context from each side.
fn first_difference(left: &str, right: &str) -> String {
    let common = left
        .chars()
        .zip(right.chars())
        .take_while(|(l, r)| l == r)
        .count();
    let window = |text: &str| -> String {
        text.chars()
            .skip(common.saturating_sub(30))
            .take(110)
            .collect()
    };
    format!(
        "first difference at character {common}: desired ...{}... migrated ...{}...",
        window(left),
        window(right)
    )
}

/// A short, stable fingerprint of a definition: the first 16 hex characters of its SHA-256.
/// `-` stands for "this build does not have the object".
fn fingerprint(definition: Option<&str>) -> String {
    use sha2::{Digest, Sha256};
    match definition {
        None => "-".to_owned(),
        Some(text) => {
            let digest = Sha256::digest(text.as_bytes());
            digest
                .iter()
                .take(8)
                .map(|byte| format!("{byte:02x}"))
                .collect()
        }
    }
}

/// One difference between the two builds, keyed by category and object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Difference {
    pub(crate) category: String,
    pub(crate) object: String,
    /// Fingerprint of the definition in the pgschema build (`-` when it has none).
    pub(crate) desired_hash: String,
    /// Fingerprint of the definition in the migrated build (`-` when it has none).
    pub(crate) migrated_hash: String,
    /// The human line: what is missing, extra or different.
    pub(crate) line: String,
}

/// Compare the pgschema-built snapshot (`desired`) with the migration-built one (`migrated`).
/// Empty means they match.
pub(crate) fn differences(desired: &Snapshot, migrated: &Snapshot) -> Vec<Difference> {
    let mut found = Vec::new();
    let qualifier_only = qualifier_only_bodies(desired, migrated);
    for (key, migrated_definition) in migrated {
        if key.0 == "function_body" && qualifier_only.contains(&key.1) {
            continue;
        }
        let line = match desired.get(key) {
            None => format!(
                "MISSING from the pgschema build: {} {} = {}",
                key.0, key.1, migrated_definition
            ),
            Some(desired_definition) if desired_definition != migrated_definition => format!(
                "DIFFERS: {} {}: {}",
                key.0,
                key.1,
                first_difference(desired_definition, migrated_definition)
            ),
            Some(_) => continue,
        };
        found.push(Difference {
            category: key.0.clone(),
            object: key.1.clone(),
            desired_hash: fingerprint(desired.get(key).map(String::as_str)),
            migrated_hash: fingerprint(Some(migrated_definition)),
            line,
        });
    }
    for (key, desired_definition) in desired {
        if !migrated.contains_key(key) {
            found.push(Difference {
                category: key.0.clone(),
                object: key.1.clone(),
                desired_hash: fingerprint(Some(desired_definition)),
                migrated_hash: fingerprint(None),
                line: format!(
                    "EXTRA in the pgschema build: {} {} = {}",
                    key.0, key.1, desired_definition
                ),
            });
        }
    }
    found
}

/// The identifiers the Signal Story migrations create or alter, lower-cased: every table, index,
/// function, trigger, sequence, view, type, policy, statistics object and constraint named by a
/// `CREATE`, `CONSTRAINT` or `ALTER TABLE` statement in `sql` (the text of the migrations
/// numbered 1000 and above, comments included or not). Known drift may not name any of them.
pub(crate) fn created_names(sql: &str) -> BTreeSet<String> {
    let stripped: String = sql
        .lines()
        .map(|line| line.split_once("--").map_or(line, |(before, _)| before))
        .collect::<Vec<_>>()
        .join("\n");
    let words: Vec<String> = stripped
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    const KINDS: [&str; 9] = [
        "table",
        "index",
        "function",
        "trigger",
        "sequence",
        "view",
        "type",
        "policy",
        "statistics",
    ];
    const NOISE: [&str; 7] = [
        "if",
        "not",
        "exists",
        "only",
        "concurrently",
        "or",
        "replace",
    ];
    let mut names = BTreeSet::new();
    let mut i = 0;
    while i < words.len() {
        let is_create = words[i] == "create";
        let is_alter_table =
            words[i] == "alter" && words.get(i + 1).map(String::as_str) == Some("table");
        let is_constraint = words[i] == "constraint";
        if is_create || is_alter_table {
            // Skip the object kind and noise words, then take the next word as the name.
            let mut j = i + 1;
            let mut saw_kind = is_alter_table;
            if is_alter_table {
                j = i + 2;
            }
            while j < words.len() {
                let word = words[j].as_str();
                if KINDS.contains(&word) {
                    saw_kind = true;
                } else if NOISE.contains(&word) || word == "unique" || word == "temporary" {
                    // keep looking
                } else {
                    break;
                }
                j += 1;
            }
            if saw_kind && j < words.len() {
                names.insert(words[j].clone());
            }
            i = j.max(i + 1);
            continue;
        }
        if is_constraint && i + 1 < words.len() {
            names.insert(words[i + 1].clone());
        }
        i += 1;
    }
    names
}

/// True when the object carries a Signal Story identifier: a word that starts with `ss_` (the
/// tables and their indexes, constraints, triggers and functions, and the `ss_app` role) or a
/// name one of the Signal Story migrations created or altered (`protected`, from
/// [`created_names`]; for example `audit_log` and its constraints and indexes). Such an object can
/// never be listed as known drift.
fn mentions_signal_story(object: &str, protected: &BTreeSet<String>) -> bool {
    object
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map(str::to_ascii_lowercase)
        .any(|word| word.starts_with("ss_") || protected.contains(&word))
}

/// One known-drift entry: the fingerprints of both builds' definitions when it was recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KnownDrift {
    pub(crate) desired_hash: String,
    pub(crate) migrated_hash: String,
}

/// Parse the known-drift file: one `category TAB object TAB desired-hash TAB migrated-hash` per
/// line, `#` starts a comment line. Panics on a malformed line, a duplicate, or an entry that
/// names a Signal Story object (see [`mentions_signal_story`]), so the list cannot be used to
/// hide a Signal Story difference.
pub(crate) fn parse_known_drift(
    text: &str,
    protected: &BTreeSet<String>,
) -> BTreeMap<(String, String), KnownDrift> {
    let mut known = BTreeMap::new();
    for (number, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        assert!(
            fields.len() == 4,
            "known-drift line {} needs category, object, desired hash and migrated hash \
             separated by tabs: {line}",
            number + 1
        );
        assert!(
            !mentions_signal_story(fields[1], protected),
            "known-drift line {} names a Signal Story object, which must match: {line}",
            number + 1
        );
        let entry = KnownDrift {
            desired_hash: fields[2].to_owned(),
            migrated_hash: fields[3].to_owned(),
        };
        assert!(
            known
                .insert((fields[0].to_owned(), fields[1].to_owned()), entry)
                .is_none(),
            "known-drift line {} is listed twice: {line}",
            number + 1
        );
    }
    known
}

/// What a comparison with the known-drift list found.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Verdict {
    /// Differences that are not in the known-drift list, or listed ones whose definition has
    /// changed on either side since they were recorded: new or worse drift, which fails the test.
    pub(crate) unexpected: Vec<String>,
    /// Known-drift entries that no longer differ: remove them, which fails the test so the list
    /// only ever shrinks.
    pub(crate) stale: Vec<String>,
}

/// Split `found` into new drift and stale known-drift entries.
pub(crate) fn judge(
    found: &[Difference],
    known: &BTreeMap<(String, String), KnownDrift>,
) -> Verdict {
    let mut verdict = Verdict::default();
    let mut seen = BTreeSet::new();
    for difference in found {
        let key = (difference.category.clone(), difference.object.clone());
        match known.get(&key) {
            None => verdict.unexpected.push(difference.line.clone()),
            Some(recorded) => {
                seen.insert(key);
                if recorded.desired_hash != difference.desired_hash
                    || recorded.migrated_hash != difference.migrated_hash
                {
                    verdict.unexpected.push(format!(
                        "KNOWN DRIFT CHANGED (recorded desired {} migrated {}, now desired {} \
                         migrated {}): {}",
                        recorded.desired_hash,
                        recorded.migrated_hash,
                        difference.desired_hash,
                        difference.migrated_hash,
                        difference.line
                    ));
                }
            }
        }
    }
    for (category, object) in known.keys() {
        if !seen.contains(&(category.clone(), object.clone())) {
            verdict.stale.push(format!("{category}\t{object}"));
        }
    }
    verdict
}

/// The groups of the known-drift file, in order: a heading and the test that puts an entry in it.
/// The first group an entry matches wins; the last group takes everything else.
type DriftGroup = (&'static str, fn(&str, &str) -> bool);
const DRIFT_GROUPS: [DriftGroup; 8] = [
    (
        "NIP-RS and Buzz mesh event guards: five guard and purge functions, their bodies, their \
         triggers on events and event_mentions, and the EXECUTE grants that follow from the \
         functions existing. The migrations create them; schema.sql never gained them.",
        |_, object| {
            object.contains("nip_rs")
                || object.contains("event_mention_live")
                || object.contains("trg_event_mentions_require_live_event")
                || object.contains("buzz_mesh_status")
        },
    ),
    (
        "Operator-global registry rows (_operator_global_tables) that the migrations insert and \
         neither schema.sql nor the reconcile script converges.",
        |category, _| category == "seed",
    ),
    (
        "Multi-branch and cross-column CHECK constraints that pgschema parses away (the same cause \
         as the audit_log note in the reconcile script), keyed by definition because PostgreSQL \
         names them check, check1 and so on.",
        |category, object| category == "constraint" && object.contains(".check:"),
    ),
    (
        "events.search_tsv: schema.sql indexes every kind except a denylist, the migrations index \
         only an allowlist of kinds.",
        |_, object| object.contains("search_tsv"),
    ),
    (
        "events primary key column order (constraint, index, partitions) and the channels live \
         index shape: same uniqueness, different key order.",
        |_, object| {
            (object.starts_with("events") && object.contains("pkey"))
                || object.contains("idx_channels_id_live")
        },
    ),
    (
        "Missing tag GIN indexes on events and its partitions.",
        |_, object| object.contains("tags_gin") || object.contains("tags_idx"),
    ),
    (
        "Function bodies that differ only in comments.",
        |category, _| category == "function_body",
    ),
    (
        "Other: the pgcrypto extension (pgschema does not create it) and the run_status enum label \
         order.",
        |_, _| true,
    ),
];

/// The known-drift file text for `found`: the header, then the entries grouped under the headings
/// above and sorted within a group, each with both fingerprints. A maintainer regenerates the file
/// with one command (see the header) and reviews the diff.
pub(crate) fn render_known_drift(found: &[Difference]) -> String {
    let mut out = String::from(
        "# Known differences between a database built by `pgschema apply` plus the reconcile script and one\n\
         # built by running every migration, found when the full-catalog schema parity test was added.\n\
         # They predate Phase 4 and are listed so the test can fail on any NEW difference. The list may only\n\
         # shrink: the parity test fails on a line whose difference no longer exists, and it fails when the\n\
         # definition on either side of a listed object changes (the two hashes are the first 16 hex\n\
         # characters of the SHA-256 of the normalised definition in the pgschema build and in the\n\
         # migrated build; `-` means that build lacks the object). An object a Signal Story migration\n\
         # (1000 and above) created or altered can never be listed; the parser refuses it.\n\
         # Format: category TAB object TAB desired-hash TAB migrated-hash. Groups and order are generated.\n\
         # Regenerate (needs Postgres, rewrites this file, then review the diff):\n\
         #   BUZZ_SCHEMA_PARITY_WRITE_KNOWN_DRIFT=$PWD/crates/buzz-db/src/runtime/schema_parity_known_drift.txt \\\n\
         #     cargo test -p buzz-db --lib schema_parity -- --ignored\n",
    );
    let mut remaining: Vec<&Difference> = found.iter().collect();
    for (heading, belongs) in DRIFT_GROUPS {
        let (mut chosen, rest): (Vec<&Difference>, Vec<&Difference>) = remaining
            .into_iter()
            .partition(|d| belongs(&d.category, &d.object));
        remaining = rest;
        if chosen.is_empty() {
            continue;
        }
        chosen.sort_by(|a, b| (&a.category, &a.object).cmp(&(&b.category, &b.object)));
        out.push('\n');
        // Wrap the heading at about 100 columns.
        let mut line = String::from("#");
        for word in heading.split_whitespace() {
            if line.len() + 1 + word.len() > 100 {
                out.push_str(&line);
                out.push('\n');
                line = String::from("#");
            }
            line.push(' ');
            line.push_str(word);
        }
        out.push_str(&line);
        out.push('\n');
        for d in chosen {
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\n",
                d.category, d.object, d.desired_hash, d.migrated_hash
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(rows: &[(&str, &str, &str)]) -> Snapshot {
        rows.iter()
            .map(|(c, o, d)| ((c.to_string(), o.to_string()), d.to_string()))
            .collect()
    }

    fn none() -> BTreeSet<String> {
        BTreeSet::new()
    }

    /// A known-drift map that records the current state of `found`.
    fn recorded(found: &[Difference]) -> BTreeMap<(String, String), KnownDrift> {
        parse_known_drift(&render_known_drift(found), &none())
    }

    #[test]
    fn no_differences_for_equal_snapshots() {
        let a = snap(&[("table", "ss_posts", "kind=r"), ("index", "a.b", "def")]);
        assert!(differences(&a, &a.clone()).is_empty());
    }

    #[test]
    fn differences_name_missing_extra_and_changed_objects() {
        let desired = snap(&[
            ("table", "kept", "kind=r"),
            ("table", "only_desired", "kind=r"),
            ("grant", "relation:t:ss_app", "SELECT,INSERT"),
        ]);
        let migrated = snap(&[
            ("table", "kept", "kind=r"),
            ("table", "ss_posts", "kind=r"),
            ("grant", "relation:t:ss_app", "DELETE,SELECT"),
        ]);
        let found = differences(&desired, &migrated);
        assert_eq!(found.len(), 3, "{found:#?}");
        assert!(found
            .iter()
            .any(|d| d.line.starts_with("MISSING") && d.line.contains("table ss_posts")));
        assert!(found
            .iter()
            .any(|d| d.line.starts_with("EXTRA") && d.line.contains("table only_desired")));
        assert!(found
            .iter()
            .any(|d| d.line.starts_with("DIFFERS") && d.line.contains("grant relation:t:ss_app")));
    }

    #[test]
    fn first_difference_points_at_the_diverging_character() {
        let text = first_difference("abc def", "abc xyz");
        assert!(text.contains("character 4"), "{text}");
    }

    #[test]
    fn every_category_has_a_distinct_name() {
        let mut names: Vec<&str> = CATEGORIES.iter().map(|(name, _)| *name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), CATEGORIES.len());
    }

    #[test]
    fn judge_accepts_listed_drift_and_flags_new_drift() {
        let old = differences(&Snapshot::new(), &snap(&[("table", "old_gap", "a")]));
        let known = recorded(&old);
        let both = differences(
            &Snapshot::new(),
            &snap(&[("table", "old_gap", "a"), ("table", "new_gap", "a")]),
        );
        let verdict = judge(&both, &known);
        assert_eq!(verdict.unexpected.len(), 1, "{verdict:?}");
        assert!(verdict.unexpected[0].contains("new_gap"));
        assert!(verdict.stale.is_empty());
    }

    #[test]
    fn judge_flags_listed_drift_that_no_longer_exists() {
        let old = differences(&Snapshot::new(), &snap(&[("table", "fixed_since", "a")]));
        let known = recorded(&old);
        let verdict = judge(&differences(&Snapshot::new(), &Snapshot::new()), &known);
        assert!(verdict.unexpected.is_empty());
        assert_eq!(verdict.stale, vec!["table\tfixed_since".to_owned()]);
    }

    #[test]
    fn judge_fails_when_a_listed_object_drifts_further_on_either_side() {
        let function = ("function_body", "enqueue_push_match_job()");
        let recorded_state = differences(
            &snap(&[(function.0, function.1, "BEGIN a; END")]),
            &snap(&[(function.0, function.1, "BEGIN b; END")]),
        );
        let known = recorded(&recorded_state);

        // Unchanged: accepted.
        let verdict = judge(&recorded_state, &known);
        assert_eq!(verdict, Verdict::default());

        // The pgschema side changes (a kind added to the function): refused.
        let desired_moved = differences(
            &snap(&[(function.0, function.1, "BEGIN a; x := 99999; END")]),
            &snap(&[(function.0, function.1, "BEGIN b; END")]),
        );
        let verdict = judge(&desired_moved, &known);
        assert_eq!(verdict.unexpected.len(), 1, "{verdict:?}");
        assert!(verdict.unexpected[0].starts_with("KNOWN DRIFT CHANGED"));
        assert!(verdict.stale.is_empty());

        // The migrated side changes: refused too.
        let migrated_moved = differences(
            &snap(&[(function.0, function.1, "BEGIN a; END")]),
            &snap(&[(function.0, function.1, "BEGIN c; END")]),
        );
        let verdict = judge(&migrated_moved, &known);
        assert_eq!(verdict.unexpected.len(), 1, "{verdict:?}");
        assert!(verdict.unexpected[0].starts_with("KNOWN DRIFT CHANGED"));

        // A missing object that gains a definition on the pgschema side is a change as well.
        let was_missing = differences(&Snapshot::new(), &snap(&[("table", "t", "kind=r")]));
        let known_missing = recorded(&was_missing);
        let now_different = differences(
            &snap(&[("table", "t", "kind=p")]),
            &snap(&[("table", "t", "kind=r")]),
        );
        let verdict = judge(&now_different, &known_missing);
        assert!(verdict.unexpected[0].starts_with("KNOWN DRIFT CHANGED"));
    }

    #[test]
    fn created_names_reads_what_migrations_create_or_alter() {
        let sql = "
            -- CREATE TABLE in_a_comment (id int);
            CREATE TABLE IF NOT EXISTS widgets (id int, CONSTRAINT widgets_pk PRIMARY KEY (id));
            CREATE UNIQUE INDEX CONCURRENTLY IF NOT EXISTS widgets_name_idx ON gadgets (name);
            CREATE OR REPLACE FUNCTION widgets_guard() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN END $$;
            CREATE TRIGGER widgets_trg BEFORE UPDATE ON widgets FOR EACH ROW EXECUTE FUNCTION widgets_guard();
            ALTER TABLE audit_log ADD COLUMN actor_kind text;
            ALTER TABLE ONLY other ADD CONSTRAINT other_ck CHECK (true);
            CREATE STATISTICS widgets_stats (dependencies) ON a, b FROM widgets;
        ";
        let names = created_names(sql);
        for expected in [
            "widgets",
            "widgets_pk",
            "widgets_name_idx",
            "widgets_guard",
            "widgets_trg",
            "audit_log",
            "other",
            "other_ck",
            "widgets_stats",
        ] {
            assert!(names.contains(expected), "{expected} in {names:?}");
        }
        assert!(!names.contains("in_a_comment"), "{names:?}");
        assert!(!names.contains("if"), "{names:?}");
    }

    #[test]
    fn known_drift_file_parses_and_rejects_signal_story_objects() {
        let protected: BTreeSet<String> = ["audit_log", "audit_log_refuse_change", "stats_x"]
            .iter()
            .map(|n| n.to_string())
            .collect();
        let ok = parse_known_drift(
            "# why\ntable\tevents_pN\taaaa\tbbbb\n\nindex\tbusiness_x.idx\t-\tcccc\n",
            &protected,
        );
        assert_eq!(ok.len(), 2);
        assert_eq!(
            ok[&("table".to_owned(), "events_pN".to_owned())].desired_hash,
            "aaaa"
        );
        for bad in [
            "table\tss_posts\ta\tb\n",
            "grant\trelation:events:ss_app\ta\tb\n",
            "index\tss_golive.ss_golive_step_idx\ta\tb\n",
            // Not ss_ prefixed, but created or altered by a Signal Story migration.
            "column\taudit_log.actor_kind\ta\tb\n",
            "function\taudit_log_refuse_change()\ta\tb\n",
            // Malformed: no hashes, duplicates.
            "table\tevents_pN\n",
            "table\tx\ta\tb\ntable\tx\ta\tb\n",
        ] {
            let caught = std::panic::catch_unwind(|| parse_known_drift(bad, &protected));
            assert!(caught.is_err(), "{bad:?} must be refused");
        }
    }

    #[test]
    fn rendered_known_drift_round_trips_and_keeps_its_groups() {
        let found = differences(
            &Snapshot::new(),
            &snap(&[
                ("table", "b", "x"),
                ("index", "a.i", "x"),
                ("seed", "_operator_global_tables:t", "r"),
                ("function", "guard_nip_rs_watermark()", "f"),
            ]),
        );
        let text = render_known_drift(&found);
        assert!(
            text.contains("# NIP-RS and Buzz mesh event guards"),
            "{text}"
        );
        assert!(text.contains("# Operator-global registry rows"), "{text}");
        assert!(text.contains("# Other:"), "{text}");
        assert!(text.contains("schema_parity -- --ignored"), "{text}");
        let known = parse_known_drift(&text, &none());
        assert_eq!(known.len(), 4);
        // Regenerating from the same differences gives the same text.
        assert_eq!(render_known_drift(&found), text);
        assert_eq!(judge(&found, &known), Verdict::default());
    }

    #[test]
    fn body_normaliser_collapses_whitespace_only_outside_literals() {
        assert_eq!(
            normalise_body("  BEGIN\n\tIF  a   THEN b; END IF;\n"),
            "BEGIN IF a THEN b; END IF;"
        );
        // Literals are byte-exact: two spaces and one space are different messages.
        assert_ne!(
            normalise_body("RAISE EXCEPTION 'two  spaces';"),
            normalise_body("RAISE EXCEPTION 'two spaces';")
        );
        assert_eq!(
            normalise_body("x := 'it''s  here';  y := 1;"),
            "x := 'it''s  here'; y := 1;"
        );
        // Quoted identifiers and dollar-quoted text are exact too.
        assert_eq!(
            normalise_body("SELECT \"a  b\"   FROM t"),
            "SELECT \"a  b\" FROM t"
        );
        assert_eq!(
            normalise_body("EXECUTE $q$ select   1 $q$;   RETURN"),
            "EXECUTE $q$ select   1 $q$; RETURN"
        );
        assert_eq!(normalise_body("SELECT $1,   $2"), "SELECT $1, $2");
    }

    #[test]
    fn body_normaliser_handles_comments_and_escape_strings() {
        // An apostrophe in a comment must not open a literal: the double space after it is code.
        assert_eq!(
            normalise_body("-- don't  panic\nRETURN   NEW;"),
            "-- don't panic RETURN NEW;"
        );
        assert_eq!(normalise_body("/* a  'b */  x   y"), "/* a 'b */ x y");
        // E'...' with a backslash-escaped quote stays one literal.
        assert_eq!(normalise_body("v := E'a\\'  b';   w"), "v := E'a\\'  b'; w");
    }

    #[test]
    fn body_normaliser_keeps_the_public_qualifier() {
        assert_ne!(
            normalise_body("SELECT 1 FROM public.communities"),
            normalise_body("SELECT 1 FROM communities")
        );
    }

    #[test]
    fn role_expansion_names_the_connecting_role_as_owner() {
        let sql = expand_roles("SELECT ROLE(c.relowner), ROLE(unnest(p.polroles)) FROM t");
        assert!(
            sql.contains("THEN '<owner>' ELSE pg_get_userbyid(c.relowner) END"),
            "{sql}"
        );
        assert!(sql.contains("pg_get_userbyid(unnest(p.polroles))"), "{sql}");
        assert!(!sql.contains("ROLE("), "{sql}");
    }

    #[test]
    fn qualifier_only_bodies_ignore_public_in_code_and_comments_but_not_in_literals() {
        let migrated = snap(&[
            (
                "function_body",
                "f()",
                "-- uses `public.c`\nSELECT 1 FROM public.c WHERE x = 'public.a'",
            ),
            ("function_body", "g()", "SELECT 'public.a'"),
            ("function_body", "h()", "SELECT 1 FROM public.c"),
        ]);
        let desired = snap(&[
            (
                "function_body",
                "f()",
                "-- uses `c`\nSELECT 1 FROM c WHERE x = 'public.a'",
            ),
            // A literal changed along with the qualifier: a real difference.
            ("function_body", "g()", "SELECT 'a'"),
            ("function_body", "h()", "SELECT 1 FROM public.c"),
        ]);
        let only: Vec<String> = qualifier_only_bodies(&desired, &migrated);
        assert_eq!(only, vec!["f()".to_owned()]);
        let found = differences(&desired, &migrated);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(found[0].object == "g()");
    }
}
