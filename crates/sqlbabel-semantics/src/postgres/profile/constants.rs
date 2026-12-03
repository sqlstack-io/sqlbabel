//! The values PostgreSQL's profile and lineage rules read.

/// PostgreSQL's system columns, which every stored table has and no star expands.
pub(crate) const POSTGRES_SYSTEM_COLUMNS: [&str; 6] =
    ["tableoid", "xmin", "cmin", "xmax", "cmax", "ctid"];

/// The pseudo-types PostgreSQL 18.6 refuses NULL a cast to (receipts: anyenum, internal).
pub(crate) const NULL_REFUSING_PSEUDO_TYPES: [&str; 2] = ["anyenum", "internal"];

/// The GROUP BY clauses the parser writes as unquoted calls of these names, whose arguments are grouping keys.
pub(crate) const GROUPING_SET_CLAUSES: [&str; 3] = ["ROLLUP", "CUBE", "GROUPING SETS"];
/// The schema of PostgreSQL's built-in types, which a type name may name.
pub(crate) const CATALOG_SCHEMA: &str = "pg_catalog";
/// The polymorphic pseudo-types, which an SQL routine with an unquoted body cannot take as input (IsPolymorphicType, functioncmds.c).
pub(crate) const POLYMORPHIC_TYPES: [&str; 11] = [
    "anyelement",
    "anyarray",
    "anynonarray",
    "anyenum",
    "anyrange",
    "anymultirange",
    "anycompatible",
    "anycompatiblearray",
    "anycompatiblenonarray",
    "anycompatiblerange",
    "anycompatiblemultirange",
];

/// VACUUM's options in PostgreSQL 18.6 (vacuum.c).
pub(crate) const VACUUM_OPTIONS: &[&str] = &[
    "analyze",
    "buffer_usage_limit",
    "disable_page_skipping",
    "freeze",
    "full",
    "index_cleanup",
    "only_database_stats",
    "parallel",
    "process_main",
    "process_toast",
    "skip_database_stats",
    "skip_locked",
    "truncate",
    "verbose",
];

/// ANALYZE's options in PostgreSQL 18.6 (vacuum.c).
pub(crate) const ANALYZE_OPTIONS: &[&str] = &["buffer_usage_limit", "skip_locked", "verbose"];

/// CLUSTER's options in PostgreSQL 18.6 (cluster.c).
pub(crate) const CLUSTER_OPTIONS: &[&str] = &["verbose"];

/// REINDEX's options in PostgreSQL 18.6 (indexcmds.c).
pub(crate) const REINDEX_OPTIONS: &[&str] = &["concurrently", "tablespace", "verbose"];

/// Publication parameters in PostgreSQL 18.6 (publicationcmds.c).
pub(crate) const PUBLICATION_PARAMETERS: &[&str] = &[
    "publish",
    "publish_generated_columns",
    "publish_via_partition_root",
];

/// Subscription parameters any subscription command reads in PostgreSQL 18.6 (subscriptioncmds.c).
pub(crate) const SUBSCRIPTION_PARAMETERS: &[&str] = &[
    "binary",
    "connect",
    "copy_data",
    "create_slot",
    "disable_on_error",
    "enabled",
    "failover",
    "lsn",
    "origin",
    "password_required",
    "refresh",
    "run_as_owner",
    "slot_name",
    "streaming",
    "synchronous_commit",
    "two_phase",
];

/// CREATE COLLATION's parameters in PostgreSQL 18.6 (collationcmds.c).
pub(crate) const COLLATION_PARAMETERS: &[&str] = &[
    "deterministic",
    "from",
    "lc_collate",
    "lc_ctype",
    "locale",
    "provider",
    "rules",
    "version",
];

/// The collation providers PostgreSQL 18.6 knows.
pub(crate) const COLLATION_PROVIDERS: &[&str] = &["builtin", "icu", "libc"];

/// The ALTER SUBSCRIPTION actions whose first operand lists publication names, not options.
pub(crate) const PUBLICATION_LIST_ACTIONS: &[&str] =
    &["ADD PUBLICATION", "DROP PUBLICATION", "SET PUBLICATION"];

/// The action of ALTER OPERATOR ... SET ( ... ).
pub(crate) const SET_ACTION: &str = "SET";

/// The schema of the session's temporary objects; `pg_temp_N` names one backend's.
pub(crate) const TEMP_SCHEMA: &str = "pg_temp";

/// CREATE TYPE's source word for a composite type.
pub(crate) const COMPOSITE_SOURCE: &str = "AS";

/// The field name of `t.*`.
pub(crate) const ALL_COLUMNS: &str = "*";

/// The keyword call that carries FORMAT JSON and its ENCODING.
pub(crate) const FORMAT_JSON: &str = "FORMAT JSON";

/// The largest select-list position PostgreSQL reads as a position: an integer constant fits int4.
pub(crate) const LARGEST_POSITION: usize = 2_147_483_647;

/// The trim functions PostgreSQL gives bytea only with the bytes to trim, as `TRIM` of bytea reads too.
pub(crate) const BYTEA_TRIM_FUNCTIONS: [&str; 3] = ["btrim", "ltrim", "rtrim"];
