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
//!   strictness, owner and `proconfig`) and `function_body` (the source with whitespace
//!   collapsed and the `public.` qualifier removed, which pgschema drops)
//! - `trigger` (full definition and enabled state), `policy` (row-level security policies)
//! - `grant` (table, view and sequence privileges, column privileges, function privileges, the
//!   schema's privileges and the default privileges, one line per grantee)
//! - `seed` (the rows the migrations insert: the community, the settings defaults and the
//!   operator-global table registry)
//!
//! The snapshot does not compare comments, ownership of the schema itself, or the data of any
//! other table.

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
                 'owner=' || pg_get_userbyid(c.relowner),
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
SELECT c.relname || '.' || CASE WHEN k.contype = 'c' AND k.conname ~ '_check[0-9]*$'
                                THEN 'check:' || regexp_replace(pg_get_constraintdef(k.oid), '\\s+', ' ', 'g')
                                ELSE k.conname END,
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
                 'owner=' || pg_get_userbyid(p.proowner),
                 'config=' || coalesce(p.proconfig::text, '-'))
  FROM pg_proc p
  JOIN pg_namespace n ON n.oid = p.pronamespace
  JOIN pg_language l ON l.oid = p.prolang
 WHERE n.nspname = 'public'
   AND NOT EXISTS (SELECT 1 FROM pg_depend d WHERE d.classid = 'pg_proc'::regclass
                      AND d.objid = p.oid AND d.deptype = 'e')";

const FUNCTION_BODIES: &str = "\
SELECT p.proname || '(' || pg_get_function_identity_arguments(p.oid) || ')',
       trim(regexp_replace(replace(coalesce(p.prosrc, ''), 'public.', ''), '\\s+', ' ', 'g'))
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
                         CASE WHEN r = 0 THEN 'public' ELSE pg_get_userbyid(r) END, ',' ORDER BY r)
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
                                              ELSE pg_get_userbyid(x.grantee) END,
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
                                                                ELSE pg_get_userbyid(x.grantee) END,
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
           || CASE WHEN x.grantee = 0 THEN 'PUBLIC' ELSE pg_get_userbyid(x.grantee) END,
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
SELECT 'schema:public:' || CASE WHEN x.grantee = 0 THEN 'PUBLIC' ELSE pg_get_userbyid(x.grantee) END,
       string_agg(x.privilege_type || CASE WHEN x.is_grantable THEN '*' ELSE '' END, ','
                  ORDER BY x.privilege_type)
  FROM pg_namespace n
  CROSS JOIN LATERAL aclexplode(coalesce(n.nspacl, acldefault('n'::\"char\", n.nspowner))) x
 WHERE n.nspname = 'public'
 GROUP BY x.grantee
UNION ALL
SELECT 'default:' || pg_get_userbyid(d.defaclrole) || ':' || d.defaclobjtype::text || ':'
           || coalesce(d.defaclnamespace::regnamespace::text, 'all-schemas') || ':'
           || CASE WHEN x.grantee = 0 THEN 'PUBLIC' ELSE pg_get_userbyid(x.grantee) END,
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
    for (category, sql) in CATEGORIES {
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
            let previous = out.insert((category.to_owned(), object.clone()), definition);
            assert!(
                previous.is_none(),
                "the {category} catalog returned {object} twice"
            );
        }
    }
    out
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

/// One difference between the two builds, keyed by category and object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Difference {
    pub(crate) category: String,
    pub(crate) object: String,
    /// The human line: what is missing, extra or different.
    pub(crate) line: String,
}

/// Compare the pgschema-built snapshot (`desired`) with the migration-built one (`migrated`).
/// Empty means they match.
pub(crate) fn differences(desired: &Snapshot, migrated: &Snapshot) -> Vec<Difference> {
    let mut found = Vec::new();
    for (key, migrated_definition) in migrated {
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
            line,
        });
    }
    for (key, desired_definition) in desired {
        if !migrated.contains_key(key) {
            found.push(Difference {
                category: key.0.clone(),
                object: key.1.clone(),
                line: format!(
                    "EXTRA in the pgschema build: {} {} = {}",
                    key.0, key.1, desired_definition
                ),
            });
        }
    }
    found
}

/// True when the object name carries a Signal Story identifier: a name that starts with `ss_`
/// (the tables and their indexes, constraints, triggers and functions) or the app role `ss_app`.
/// Such an object can never be listed as known drift.
fn mentions_signal_story(object: &str) -> bool {
    object
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .any(|word| word.starts_with("ss_"))
}

/// Parse the known-drift file: one `category<TAB>object` per line, `#` starts a comment line.
/// Panics on a malformed line or on an entry for a Signal Story object, so the list cannot be
/// used to hide a Signal Story difference.
pub(crate) fn parse_known_drift(text: &str) -> BTreeSet<(String, String)> {
    let mut known = BTreeSet::new();
    for (number, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let (category, object) = line
            .split_once('\t')
            .unwrap_or_else(|| panic!("known-drift line {} has no tab: {line}", number + 1));
        assert!(
            !mentions_signal_story(object),
            "known-drift line {} names a Signal Story object, which must match: {line}",
            number + 1
        );
        assert!(
            known.insert((category.to_owned(), object.to_owned())),
            "known-drift line {} is listed twice: {line}",
            number + 1
        );
    }
    known
}

/// What a comparison with the known-drift list found.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Verdict {
    /// Differences that are not in the known-drift list: new drift, which fails the test.
    pub(crate) unexpected: Vec<String>,
    /// Known-drift entries that no longer differ: remove them, which fails the test so the list
    /// only ever shrinks.
    pub(crate) stale: Vec<String>,
}

/// Split `found` into new drift and stale known-drift entries.
pub(crate) fn judge(found: &[Difference], known: &BTreeSet<(String, String)>) -> Verdict {
    let mut verdict = Verdict::default();
    let mut seen = BTreeSet::new();
    for difference in found {
        let key = (difference.category.clone(), difference.object.clone());
        if known.contains(&key) {
            seen.insert(key);
        } else {
            verdict.unexpected.push(difference.line.clone());
        }
    }
    for (category, object) in known {
        if !seen.contains(&(category.clone(), object.clone())) {
            verdict.stale.push(format!("{category}\t{object}"));
        }
    }
    verdict
}

/// The known-drift file text for `found`, sorted, for a maintainer to paste in after review.
pub(crate) fn render_known_drift(found: &[Difference]) -> String {
    let mut keys: Vec<String> = found
        .iter()
        .map(|d| format!("{}\t{}", d.category, d.object))
        .collect();
    keys.sort();
    keys.dedup();
    keys.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(rows: &[(&str, &str, &str)]) -> Snapshot {
        rows.iter()
            .map(|(c, o, d)| ((c.to_string(), o.to_string()), d.to_string()))
            .collect()
    }

    fn known(rows: &[(&str, &str)]) -> BTreeSet<(String, String)> {
        rows.iter()
            .map(|(c, o)| (c.to_string(), o.to_string()))
            .collect()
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
        let migrated = snap(&[("table", "old_gap", "a"), ("table", "new_gap", "a")]);
        let found = differences(&Snapshot::new(), &migrated);
        let verdict = judge(&found, &known(&[("table", "old_gap")]));
        assert_eq!(verdict.unexpected.len(), 1, "{verdict:?}");
        assert!(verdict.unexpected[0].contains("new_gap"));
        assert!(verdict.stale.is_empty());
    }

    #[test]
    fn judge_flags_listed_drift_that_no_longer_exists() {
        let found = differences(&Snapshot::new(), &Snapshot::new());
        let verdict = judge(&found, &known(&[("table", "fixed_since")]));
        assert!(verdict.unexpected.is_empty());
        assert_eq!(verdict.stale, vec!["table\tfixed_since".to_owned()]);
    }

    #[test]
    fn known_drift_file_parses_and_rejects_signal_story_objects() {
        let ok = parse_known_drift("# why\ntable\tevents_pN\n\nindex\tbusiness_x.idx\n");
        assert_eq!(ok.len(), 2);
        for bad in [
            "table\tss_posts\n",
            "grant\trelation:events:ss_app\n",
            "index\tss_golive.ss_golive_step_idx\n",
        ] {
            let caught = std::panic::catch_unwind(|| parse_known_drift(bad));
            assert!(caught.is_err(), "{bad:?} must be refused");
        }
    }

    #[test]
    fn rendered_known_drift_round_trips() {
        let migrated = snap(&[("table", "b", "x"), ("index", "a.i", "x")]);
        let found = differences(&Snapshot::new(), &migrated);
        let text = render_known_drift(&found);
        assert_eq!(
            parse_known_drift(&text),
            known(&[("table", "b"), ("index", "a.i")])
        );
    }
}
