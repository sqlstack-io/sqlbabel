//! The keys of the documented Databricks statement forms: the key a statement links to its forms by, and the `syntax:` key a refusal of the whole statement names, so the refusal counts against that form alone. Each key a refusal can name has a link of its own or a `[[no_form]]` entry in coverage/translation-databricks/form-links.toml.

use crate::databricks::conversion::constants::EXECUTE_IMMEDIATE;

/// The key of `CREATE CATALOG`, whose comment relies on SCRIPT_ONLY_METADATA.
pub const CREATE_CATALOG_KEY: &str = "stmt_create_catalog";
/// The key of `CREATE TABLE` defining its own columns, whose column comments rely on SCRIPT_ONLY_METADATA.
pub const CREATE_TABLE_KEY: &str = "stmt_create_table";
/// The key of `ALTER TABLE ... ADD COLUMN` of one bare column.
pub const ADD_COLUMN_KEY: &str = "stmt_alter_table_add_column";
/// The key of `ALTER TABLE ... ADD COLUMNS (...)`, a parenthesized list, a form apart.
pub const ADD_COLUMNS_KEY: &str = "stmt_alter_table_add_columns";
/// The key of `DROP {TEMPORARY | TEMP} TABLE`.
pub const DROP_TEMPORARY_TABLE_KEY: &str = "stmt_drop_temporary_table";
/// The key of `EXECUTE IMMEDIATE`, which a refusal of it names.
pub const EXECUTE_IMMEDIATE_KEY: &str = "stmt_execute_immediate";
/// The settings a `SET` names that are documented forms of their own, and the key of a SET of each: the spelling key that links the statement to its form, and the syntax a refusal of it names, so the refusal counts against that form alone.
pub const SETTING_KEYS: &[(&str, &str)] = &[
    ("TIME ZONE", "stmt_set_time_zone"),
    ("TIMEZONE", "stmt_set_timezone"),
    ("ANSI_MODE", "stmt_set_ansi_mode"),
    (
        "LEGACY_TIME_PARSER_POLICY",
        "stmt_set_legacy_time_parser_policy",
    ),
    (
        "MAX_FILE_PARTITION_BYTES",
        "stmt_set_max_file_partition_bytes",
    ),
    ("MAX_PARTITION_BYTES", "stmt_set_max_partition_bytes"),
    ("QUERY_TAGS", QUERY_TAGS_KEY),
    ("USE_CACHED_RESULT", "stmt_set_use_cached_result"),
    ("PATH", "stmt_set_path"),
    ("STATEMENT_TIMEOUT", "stmt_set_statement_timeout"),
    ("-v", "stmt_set_verbose"),
];
/// The key of `REFRESH FUNCTION`, which a refusal of it names.
pub const REFRESH_FUNCTION_KEY: &str = "stmt_refresh_function";
/// The statement key of ANALYZE TABLE, which a refusal of one whose table the case did not define names, so it counts against that statement's form alone.
pub const ANALYZE_TABLE_KEY: &str = "stmt_analyze_table";
/// The statement key of REFRESH TABLE, as `ANALYZE_TABLE_KEY`.
pub const REFRESH_TABLE_KEY: &str = "stmt_refresh_table";
/// The statement key of REPAIR TABLE, as `ANALYZE_TABLE_KEY`.
pub const REPAIR_TABLE_KEY: &str = "stmt_repair_table";
/// The key of a `PARTITION (...)` spec on an INSERT, which a refusal of it names.
pub const PARTITION_SPEC_KEY: &str = "stmt_partition_spec";
/// The `CREATE TABLE` properties that are forms of their own, by the parser's node, and their keys.
pub const TABLE_PROPERTY_KEYS: &[(&str, &str)] = &[
    ("partitioned_by_property", "stmt_partitioned_by"),
    ("cluster_by_columns_property", "stmt_cluster_by"),
    ("properties", "stmt_tblproperties"),
];
/// The `ALTER TABLE` actions by the parser's name, and their keys; adding, dropping and altering columns are keyed by their spelling.
pub const ALTER_TABLE_KEYS: &[(&str, &str)] = &[
    ("RenameColumn", "stmt_alter_table_rename_column"),
    ("RenameTable", "stmt_alter_table_rename_to"),
    ("SetTableProperties", "stmt_set_tblproperties"),
    ("UnsetTableProperties", "stmt_unset_tblproperties"),
    ("AddConstraint", ADD_CONSTRAINT_KEY),
    ("DropConstraint", "stmt_alter_table_drop_constraint"),
    ("AddPartition", "stmt_alter_table_add_partition"),
    ("DropPartition", "stmt_alter_table_drop_partition"),
];
/// The utility statements by the parser's kind, and their keys.
pub const UTILITY_KEYS: &[(&str, &str)] = &[
    ("CREATE TEMPORARY VIEW", TEMPORARY_VIEW_USING_KEY),
    ("CREATE OR REPLACE TEMPORARY VIEW", TEMPORARY_VIEW_USING_KEY),
    ("CREATE GLOBAL TEMPORARY VIEW", TEMPORARY_VIEW_USING_KEY),
    (
        "CREATE OR REPLACE GLOBAL TEMPORARY VIEW",
        TEMPORARY_VIEW_USING_KEY,
    ),
    ("BEGIN TRANSACTION", "stmt_begin"),
    ("BEGIN WORK", "stmt_begin"),
    ("COMMIT", "stmt_commit"),
    ("ROLLBACK", "stmt_rollback"),
    ("DROP TEMPORARY VARIABLE", "stmt_drop_variable"),
    (EXECUTE_IMMEDIATE, EXECUTE_IMMEDIATE_KEY),
    ("ANALYZE TABLE", "stmt_analyze_table"),
    ("REFRESH TABLE", "stmt_refresh_table"),
    ("REFRESH FUNCTION", REFRESH_FUNCTION_KEY),
    ("SET COLLATION", "stmt_set_collation"),
    ("ANALYZE TABLES", "stmt_analyze_tables"),
    ("ANALYZE TABLES COMPUTE STATISTICS", "stmt_analyze_tables"),
    ("CACHE SELECT", "stmt_cache_select"),
    ("CLEAR CACHE", "stmt_clear_cache"),
    ("REPAIR TABLE", REPAIR_TABLE_KEY),
    ("MSCK REPAIR TABLE", REPAIR_TABLE_KEY),
    ("DROP BLOOMFILTER INDEX ON", "stmt_drop_bloomfilter_index"),
    ("DROP TEMPORARY TABLE", DROP_TEMPORARY_TABLE_KEY),
    ("DROP TEMP TABLE", DROP_TEMPORARY_TABLE_KEY),
    ("DROP TEMPORARY FUNCTION", "stmt_drop_temporary_function"),
    ("CREATE MATERIALIZED VIEW", MATERIALIZED_VIEW_KEY),
    ("CREATE OR REPLACE MATERIALIZED VIEW", MATERIALIZED_VIEW_KEY),
    (
        "REFRESH MATERIALIZED VIEW",
        "stmt_refresh_materialized_view",
    ),
    ("ALTER MATERIALIZED VIEW", ALTER_MATERIALIZED_VIEW_KEY),
    ("CREATE CATALOG", CREATE_CATALOG_KEY),
    ("DROP CATALOG", "stmt_drop_catalog"),
    ("CREATE VOLUME", CREATE_VOLUME_KEY),
    ("CREATE EXTERNAL VOLUME", CREATE_VOLUME_KEY),
    ("ALTER VOLUME", "stmt_alter_volume"),
    ("DROP VOLUME", "stmt_drop_volume"),
    ("CREATE STREAMING TABLE", STREAMING_TABLE_KEY),
    ("CREATE OR REFRESH STREAMING TABLE", STREAMING_TABLE_KEY),
    ("ALTER STREAMING TABLE", ALTER_STREAMING_TABLE_KEY),
    ("UNDROP VOLUME WITH ID", UNDROP_VOLUME_KEY),
    ("REFRESH", "stmt_refresh_resource"),
    ("PUT", "stmt_put_into"),
    ("GET", "stmt_get"),
    ("REMOVE", "stmt_remove"),
    ("SHOW VOLUMES", "stmt_show_volumes"),
    ("SHOW VOLUMES DROPPED", "stmt_show_volumes_dropped"),
    ("LIST", "stmt_list"),
    ("SHOW POLICIES ON", "stmt_show_policies"),
    ("SHOW EFFECTIVE POLICIES ON", "stmt_show_policies"),
];
/// The key of `CREATE STREAMING TABLE` reading a query or a flow other than AUTO CDC.
pub const STREAMING_TABLE_KEY: &str = "stmt_create_streaming_table";
/// The key of `ALTER STREAMING TABLE` of its schedule or other properties.
pub const ALTER_STREAMING_TABLE_KEY: &str = "stmt_alter_streaming_table";
/// The key of `ALTER STREAMING TABLE ... ALTER COLUMN`, a column's comment or mask, a form apart.
pub const ALTER_STREAMING_TABLE_COLUMN_KEY: &str = "stmt_alter_streaming_table_column";
/// The key of `CREATE [EXTERNAL] VOLUME`.
pub const CREATE_VOLUME_KEY: &str = "stmt_create_volume";
/// The key of `UNDROP VOLUME`, by its ID or by name.
pub const UNDROP_VOLUME_KEY: &str = "stmt_undrop_volume";
/// The `UNDROP` statements by name, by the kind the parser reads: only a volume is told apart, as a table and a materialized view share one form.
pub const UNDROP_KEYS: &[(Option<&str>, &str)] = &[(Some("VOLUME"), UNDROP_VOLUME_KEY)];
/// The key of `COPY INTO ... WITH (CREDENTIAL ...)`, a form apart from `COPY INTO`.
pub const COPY_INTO_CREDENTIAL_KEY: &str = "stmt_copy_into_target_credential";
/// The key of `INSERT OVERWRITE DIRECTORY ... USING` a file format.
pub const INSERT_DIRECTORY_KEY: &str = "stmt_insert_overwrite_directory";
/// The key of `INSERT OVERWRITE DIRECTORY` in the Hive format: `ROW FORMAT` or `STORED AS`, no `USING`.
pub const INSERT_DIRECTORY_HIVE_KEY: &str = "stmt_insert_overwrite_directory_hive";
/// The key of `CREATE STREAMING TABLE ... FLOW AUTO CDC FROM` a source, a form apart.
pub const AUTO_CDC_KEY: &str = "stmt_create_streaming_table_auto_cdc";
/// The key of `CREATE STREAMING TABLE ... FLOW AUTO CDC [ONCE] FROM SNAPSHOT`, a form apart.
pub const AUTO_CDC_SNAPSHOT_KEY: &str = "stmt_create_streaming_table_auto_cdc_snapshot";
/// The key of `CREATE [OR REPLACE] [GLOBAL] TEMPORARY VIEW ... USING` a data source, which the parser keeps by its keywords; a temporary view `AS` a query is a `CREATE VIEW`.
pub const TEMPORARY_VIEW_USING_KEY: &str = "stmt_create_temporary_view_using";
/// The key of `CREATE MATERIALIZED VIEW`.
pub const MATERIALIZED_VIEW_KEY: &str = "stmt_create_materialized_view";
/// The key of `CREATE MATERIALIZED VIEW` with a `REFRESH POLICY`, a form apart.
pub const MATERIALIZED_VIEW_POLICY_KEY: &str = "stmt_create_materialized_view_refresh_policy";
/// The key of `ALTER MATERIALIZED VIEW` of its schedule or other properties.
pub const ALTER_MATERIALIZED_VIEW_KEY: &str = "stmt_alter_materialized_view";
/// The key of `ALTER MATERIALIZED VIEW ... ALTER COLUMN`, a column's comment or mask, a form apart.
pub const ALTER_MATERIALIZED_VIEW_COLUMN_KEY: &str = "stmt_alter_materialized_view_column";
/// The key of `CREATE FUNCTION name AS 'class'`, a function a class implements, a form apart from a SQL function.
pub const CREATE_FUNCTION_CLASS_KEY: &str = "stmt_create_function_class";
/// The schema statements' keys by the keyword the parser keeps for the schema, none written being `SCHEMA`: `CREATE`, `DROP` and `ALTER`.
pub const CREATE_SCHEMA_KEYS: &[(Option<&str>, &str)] = &[
    (None, "stmt_create_schema"),
    (Some("DATABASE"), "stmt_create_database"),
];
/// The keys of `DROP SCHEMA` and `DROP DATABASE`, as `CREATE_SCHEMA_KEYS`.
pub const DROP_SCHEMA_KEYS: &[(Option<&str>, &str)] = &[
    (None, "stmt_drop_schema"),
    (Some("DATABASE"), "stmt_drop_database"),
];
/// The keys of `ALTER SCHEMA` and `ALTER DATABASE`, by the object kind the parser reads.
pub const ALTER_SCHEMA_KEYS: &[(Option<&str>, &str)] = &[
    (Some("SCHEMA"), "stmt_alter_schema"),
    (Some("DATABASE"), "stmt_alter_database"),
];
/// The partition and column-mask actions an `ALTER TABLE` writes as a property, by the property's words, and their keys.
pub const PROPERTY_ACTION_KEYS: &[(&str, &str)] = &[
    ("RECOVER PARTITIONS", "stmt_alter_table_recover_partitions"),
    ("RENAME TO PARTITION", "stmt_alter_table_rename_partition"),
    ("COLUMN SET MASK", "stmt_alter_column_mask"),
    ("COLUMN DROP MASK", "stmt_alter_column_mask"),
];
/// The key of `ALTER TABLE ... PARTITION (...) SET LOCATION`; a table's own `SET LOCATION` has none.
pub const PARTITION_LOCATION_KEY: &str = "stmt_alter_table_partition_set_location";
/// The key of a bare `SET`, which lists the session's settings.
pub const SET_LIST_KEY: &str = "stmt_set_list";
/// The key of `SET QUERY_TAGS` without a value, which lists the session's tags.
pub const QUERY_TAGS_LIST_KEY: &str = "stmt_list_query_tags";
/// The key of `SET QUERY_TAGS` with a value.
pub const QUERY_TAGS_KEY: &str = "stmt_set_query_tags";
/// The key of a `CREATE TABLE` stored in a Hive format, which a refusal of it names.
pub const HIVE_FORMAT_KEY: &str = "stmt_create_table_hive_format";
/// The key of a table's constraint, which a refusal of one other than an informational primary key names.
pub const TABLE_CONSTRAINT_KEY: &str = "stmt_table_constraint";
/// The key of a table's constraint written `ENABLE NOVALIDATE`, a form apart.
pub const TABLE_CONSTRAINT_NOVALIDATE_KEY: &str = "stmt_table_constraint_novalidate";
/// The key of `ALTER TABLE ... ADD` of a constraint, which a refusal of it names.
pub const ADD_CONSTRAINT_KEY: &str = "stmt_alter_table_add_constraint";
/// The key of `ALTER TABLE ... ADD` of a constraint written `ENABLE NOVALIDATE`, a form apart.
pub const ADD_CONSTRAINT_NOVALIDATE_KEY: &str = "stmt_alter_table_add_constraint_novalidate";
/// The key of a column's own constraint, such as `REFERENCES`, which a refusal of it names.
pub const COLUMN_CONSTRAINT_KEY: &str = "stmt_column_constraint";
/// The `SHOW` statements by what the parser reads they list, and their keys.
pub const SHOW_KEYS: &[(Option<&str>, &str)] = &[
    (Some("CATALOGS"), "stmt_show_catalogs"),
    (Some("COLUMNS"), "stmt_show_columns"),
    (Some("CREATE TABLE"), "stmt_show_create_table"),
    (Some("DATABASES"), "stmt_show_databases"),
    (Some("FUNCTIONS"), "stmt_show_functions"),
    (Some("USER FUNCTIONS"), "stmt_show_functions"),
    (Some("SCHEMAS"), "stmt_show_schemas"),
    (Some("TABLE EXTENDED"), "stmt_show_table"),
    (Some("TABLES"), "stmt_show_tables"),
    (Some("VIEWS"), "stmt_show_views"),
];
/// The `DESCRIBE` statements by the object kind the parser reads, and their keys; none written is a table.
pub const DESCRIBE_KEYS: &[(Option<&str>, &str)] = &[
    (None, "stmt_describe_table"),
    (Some("TABLE"), "stmt_describe_table"),
    (Some("QUERY"), "stmt_describe_query"),
    (Some("FUNCTION"), "stmt_describe_function"),
    (Some("SCHEMA"), "stmt_describe_schema"),
    (Some("DATABASE"), "stmt_describe_database"),
    (Some("CATALOG"), "stmt_describe_catalog"),
    (Some("VOLUME"), "stmt_describe_volume"),
];
/// The `USE` statements by the kind the parser reads, and their keys; none written is a schema, and `SET CATALOG` reads as `USE CATALOG`.
pub const USE_KEYS: &[(Option<&str>, &str)] = &[
    (None, "stmt_use_schema"),
    (Some("Schema"), "stmt_use_schema"),
    (Some("Database"), "stmt_use_database"),
    (Some("Catalog"), "stmt_use_catalog"),
];
/// The key of `BEGIN ATOMIC ... END`.
pub const BEGIN_ATOMIC_KEY: &str = "stmt_begin_atomic";
/// The key of a compound `BEGIN [ NOT ATOMIC ] ... END`.
pub const COMPOUND_STATEMENT_KEY: &str = "stmt_compound_statement";
/// The key of `CREATE OR REPLACE TABLE ... CLONE`.
pub const REPLACE_TABLE_CLONE_KEY: &str = "stmt_replace_table_clone";
/// The key of `CREATE TABLE ... CLONE`.
pub const CREATE_TABLE_CLONE_KEY: &str = "stmt_create_table_clone";
/// The key of `CREATE TABLE ... LIKE`.
pub const CREATE_TABLE_LIKE_KEY: &str = "stmt_create_table_like";
/// The key of `ALTER TABLE ... DROP COLUMNS (...)`, a parenthesized list.
pub const DROP_COLUMNS_KEY: &str = "stmt_alter_table_drop_columns";
/// The key of `ALTER TABLE ... DROP COLUMN` of one bare column.
pub const DROP_COLUMN_KEY: &str = "stmt_alter_table_drop_column";
/// The key of `ALTER TABLE ... CHANGE COLUMN`.
pub const CHANGE_COLUMN_KEY: &str = "stmt_alter_table_change_column";
/// The key of `ALTER TABLE ... ALTER COLUMN`.
pub const ALTER_COLUMN_KEY: &str = "stmt_alter_table_alter_column";
/// The key of `INSERT ... REPLACE ON`.
pub const INSERT_REPLACE_ON_KEY: &str = "stmt_insert_replace_on";
/// The key of `INSERT ... REPLACE USING`.
pub const INSERT_REPLACE_USING_KEY: &str = "stmt_insert_replace_using";
/// The key of `INSERT OVERWRITE`.
pub const INSERT_OVERWRITE_KEY: &str = "stmt_insert_overwrite";
/// The key of `INSERT ... BY NAME`.
pub const INSERT_BY_NAME_KEY: &str = "stmt_insert_by_name";
/// The key of `INSERT ... VALUES` with `DEFAULT` in a value's place.
pub const INSERT_VALUES_DEFAULT_KEY: &str = "stmt_insert_values_default";
/// The key of a plain `INSERT INTO`.
pub const INSERT_INTO_KEY: &str = "stmt_insert_into";
/// The key of `SET VAR (...) = (query)`, session variables set from a query.
pub const SET_VARIABLE_QUERY_KEY: &str = "stmt_set_variable_query";
/// The key of `SET VAR name = value`.
pub const SET_VARIABLE_KEY: &str = "stmt_set_variable";
/// Every key above that is no table's: the statement keys one constant names.
pub const OWN_KEYS: [&str; 48] = [
    CREATE_CATALOG_KEY,
    CREATE_TABLE_KEY,
    ADD_COLUMN_KEY,
    ADD_COLUMNS_KEY,
    DROP_TEMPORARY_TABLE_KEY,
    EXECUTE_IMMEDIATE_KEY,
    REFRESH_FUNCTION_KEY,
    ANALYZE_TABLE_KEY,
    REFRESH_TABLE_KEY,
    REPAIR_TABLE_KEY,
    PARTITION_SPEC_KEY,
    MATERIALIZED_VIEW_KEY,
    MATERIALIZED_VIEW_POLICY_KEY,
    ALTER_MATERIALIZED_VIEW_COLUMN_KEY,
    CREATE_FUNCTION_CLASS_KEY,
    AUTO_CDC_KEY,
    AUTO_CDC_SNAPSHOT_KEY,
    PARTITION_LOCATION_KEY,
    SET_LIST_KEY,
    QUERY_TAGS_LIST_KEY,
    QUERY_TAGS_KEY,
    HIVE_FORMAT_KEY,
    TABLE_CONSTRAINT_KEY,
    TABLE_CONSTRAINT_NOVALIDATE_KEY,
    ADD_CONSTRAINT_KEY,
    ADD_CONSTRAINT_NOVALIDATE_KEY,
    COLUMN_CONSTRAINT_KEY,
    BEGIN_ATOMIC_KEY,
    COMPOUND_STATEMENT_KEY,
    REPLACE_TABLE_CLONE_KEY,
    CREATE_TABLE_CLONE_KEY,
    CREATE_TABLE_LIKE_KEY,
    DROP_COLUMNS_KEY,
    DROP_COLUMN_KEY,
    CHANGE_COLUMN_KEY,
    ALTER_COLUMN_KEY,
    INSERT_REPLACE_ON_KEY,
    INSERT_REPLACE_USING_KEY,
    INSERT_OVERWRITE_KEY,
    INSERT_BY_NAME_KEY,
    INSERT_VALUES_DEFAULT_KEY,
    INSERT_INTO_KEY,
    SET_VARIABLE_QUERY_KEY,
    SET_VARIABLE_KEY,
    ALTER_STREAMING_TABLE_COLUMN_KEY,
    COPY_INTO_CREDENTIAL_KEY,
    INSERT_DIRECTORY_KEY,
    INSERT_DIRECTORY_HIVE_KEY,
];
