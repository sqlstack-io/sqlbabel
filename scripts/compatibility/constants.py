"""Source receipt and checker vocabulary."""

ROWS: str = "rows"
MISSING: str = "missing"
EFFECT: str = "effect"
SOURCES: tuple[str, ...] = (ROWS, "types", "error", EFFECT, MISSING)
MATCH: str = "matching"
BOUNDED: str = "matching_within_ulps"
MET: str = "met"
EXCLUDED: str = "not_translatable"
ABSENT: str = "absent"
SNOWFLAKE: str = "snowflake"
STEPS: str = "steps"
CATALOGUE_STEPS: frozenset[str] = frozenset(
    {
        "snowflake.catalogue_database",
        "snowflake.catalogue_macro",
        "snowflake.catalogue_sequence",
        "snowflake.catalogue_stage",
        "snowflake.catalogue_table",
        "snowflake.catalogue_type",
        "snowflake.catalogue_variable",
    }
)
STEP_PROOF_RECEIPT: str = "receipt.json"
STEP_SITES: str = "sites.jsonl"
STEP_REFUSALS: str = "refusals.toml"
STEP_DEFINITIONS: str = "crates/sqlbabel-blocks/src/steps/_helpers"
STEP_LITERAL: str = ": Step = Step {"
BLOCK_SOURCES: str = "crates/sqlbabel-blocks/src"
STEP_ID: str = r'\bid:\s*"([^"]+)"(?:(?!\bid:\s*").)*?\bblock:\s*([A-Z][A-Z0-9_]*)\b'
BLOCK_ID: str = r'\bpub const ([A-Z][A-Z0-9_]*): &str = "(duckdb\.[a-z0-9_]+|[a-z0-9_]+_v[0-9]+)";'
SPELLING_BLOCKS: frozenset[str] = frozenset(
    {"duckdb.type", "duckdb.quoted_identifier", "duckdb.string_literal"}
)
HELPER_SETUP: tuple[str, ...] = (
    "CREATE SCHEMA IF NOT EXISTS sqlbabel",
    "CREATE OR REPLACE MACRO sqlbabel.",
)
NATIVE: str = "native"
STEPPED: str = "stepped"
EMULATED: str = "emulated"
SYNTAX_FORMAT: str = "sqlbabel-syntax-coverage-snapshot/1"
RESULTS_FORMAT: str = "sqlbabel-translation-results/1"
EXTERNAL_RECEIPT: str = "convert/snowflake/external_tables/receipts/observations.json"
EXTERNAL_DIGEST: str = "04174bd5021ecfc8fdb7899ac677f07ae79bf4759fd8bf15d461e5836a6077de"
NAMESPACE_RECEIPT: str = "convert/snowflake/namespaces/receipts/observations.json"
NAMESPACE_DIGEST: str = "e7b90ff45d28658c7c911c003accc7d5c3337bc64824c169d57a3ac31792e634"
UNMEASURED: str = "unmeasured"

NAMESPACE_SCRIPTS: dict[int, str] = {
    1: "Attach an in-memory database with a PUBLIC schema.",
    4: "Create a schema in the attached database.",
    10: "Copy each local table into an independent schema.",
    14: "Rebuild the schema under a fresh name and drop the original.",
    16: "Exchange two schemas by copying their tables through a fresh schema.",
    35: "Copy the attached database into a new in-memory database.",
    40: "Copy the database under a fresh name and detach the original.",
    42: "Exchange two attached databases through a fresh in-memory copy.",
    46: "Store a schema tag in a new local tag table.",
    48: "Remove the schema tag and read back NULL without inherited values.",
    50: "Store a database tag in a new local tag table.",
    52: "Remove the database tag and read back NULL.",
    54: "Drop a locally created schema and its tables.",
    56: "Detach a database created in this script.",
}
NAMESPACE_REFUSALS: dict[int, str] = {
    2: "DuckDB database listings lack Snowflake retention and database kind.",
    3: "The attached database has different built-in schemas and description columns.",
    5: "Schema listings lack Snowflake managed access and retention metadata.",
    6: "DuckDB cannot describe Snowflake schema objects with their source kinds.",
    19: "CREATE OR ALTER changes schema comments and retention on existing objects.",
    21: "DuckDB does not implement schema comments.",
    23: "DuckDB cannot clear a Snowflake schema comment.",
    25: "Managed access changes who can grant privileges on schema objects.",
    29: "CREATE OR ALTER changes database retention and comments in place.",
    31: "Attached databases have no adjustable data extension period.",
    33: "DuckDB cannot restore the inherited data extension period.",
}

MANAGED_RECEIPT: str = "convert/snowflake/managed_tables/receipts/observations.json"
MANAGED_DIGEST: str = "218f0fb27e639b9aa2b3e8c0b4365b87fa9eaff8b75f834348203efdc044c1cd"
TEMPLATE_RECEIPT: str = "convert/snowflake/managed_tables/receipts/numeric_template.json"
TEMPLATE_DIGEST: str = "7d54e5a0f11c6ffa1bd748c13b926d089de73110a663fe3125affae945e5ad52"
SCOPED_RECEIPT: str = "convert/snowflake/managed_tables/receipts/scoped_reads.json"
SCOPED_LIMITS: dict[str, str] = {
    "sf.ddl.show-primary-keys": "DuckDB does not install the informational key in this script.",
    "sf.ddl.show-dynamic-tables": "The snapshot has no scheduling state, lag or refresh mode.",
    "sf.ddl.alter-dynamic-table.suspend-resume": "There is no scheduler to suspend or resume.",
    "sf.ddl.alter-dynamic-table.set": "The snapshot has no target lag to set.",
    "sf.ddl.show-tables": (
        "The scoped script reports TABLE instead of TRANSIENT under catalogue_attributes. "
        "Strict conversion and exact replay refuse this projection."
    ),
}
SCOPED_DIGEST: str = "99f7b7b5e10400de3bbfcaa5cbaebbb025a981bdc8238d8e461402e3c3399c4e"
MANAGED_SCRIPTS: dict[int, str] = {
    3: "Materialize a downstream-only integer projection at creation without a scheduler.",
    9: "Refresh the entire snapshot explicitly. Base writes alone leave it unchanged.",
    11: "Set or clear the snapshot's table comment.",
    19: "Rename the local snapshot without rereading the base.",
    21: "Copy the current rows into an independent snapshot. Both forms cite the same clone.",
    24: "Drop a snapshot created by the script.",
    26: "Set a plain comment on one projected column.",
}
MANAGED_REFUSALS: dict[int, str] = {
    4: "A local snapshot has no scheduling state, refresh mode or clone flag to list.",
    5: "DuckDB column descriptions do not reproduce the dynamic table metadata.",
    15: "There is no local background scheduler to suspend or resume.",
    28: "Changing a lag requires a refresh policy that a snapshot does not implement.",
}
ROUTINE_RECEIPT: str = "convert/snowflake/routines/receipts/observations.json"
ROUTINE_DIGEST: str = "40d847d3c2471e903d5fb5b9a353f5329f1887cb9562ac1413779bc9154849a6"
ROUTINE_SCRIPTS: dict[int, str] = {
    1: "A SQL scalar macro adds a nonnegative integer to a NUMBER argument.",
    5: "A scalar macro can carry a plain comment.",
    7: "A scalar macro can clear its comment, not remote headers.",
    14: "Read a new tag assigned directly to the script's SQL scalar function.",
    16: "Removing the direct assignment returns NULL on the next tag read.",
    18: "Recreate a local macro under the new name and remove the old definition.",
    21: "Drop the macro only when its declared signature matches.",
    23: "A SQL table macro emits the argument and its offset with UNION ALL.",
    28: "A scalar multiplication macro can carry a comment without running JavaScript.",
    34: "Set a plain comment on a local decimal alias.",
    36: "Clear the comment on a local decimal alias.",
    38: "Drop the decimal alias created in this script.",
}
ROUTINE_REFUSALS: dict[int, str] = {
    3: "DuckDB macro metadata does not reproduce Snowflake function descriptions.",
    4: "The function listing includes Snowflake signatures, visibility and security flags.",
    9: "A macro cannot enforce secure function visibility.",
    11: "DuckDB has no matching security, log or trace settings to clear.",
    30: "JavaScript table function creation succeeded, but the read failed at step 31 "
    "(1044, 42P13). No table rows verified. Scalar multiplication is separate.",
    41: "DuckDB does not provide the same ordered sequence description.",
    42: "The listing exposes the next value and ordering without advancing the sequence.",
}

SESSION_RECEIPT: str = "convert/snowflake/sessions/receipts/observations.json"
LITERAL_EXECUTION: str = "sf.utility.execute-immediate.immediate"
SESSION_DIGEST: str = "8c983add53f6f05d79966f1eccbf76ae21c8edf3356562c8ff94324c41360856"
SESSION_REFUSALS: dict[int, str] = {
    1: "Changing the active Snowflake database also selects its default schema.",
    3: "The target must already have the corresponding database and schema.",
    5: "An empty source listing does not establish the user function metadata columns.",
    7: "WEEK_START changes the observed Sunday number from 0 to 5.",
    9: "Clearing WEEK_START restores the inherited Sunday number, here 0.",
    13: "Clearing both variables changes the session variable listing.",
    17: "The statement to execute depends on the current session variable value.",
}
RELATION_RECEIPT: str = "convert/snowflake/relations/receipts/observations.json"
RELATION_DIGEST: str = "d4b50a1034621b27bf225ffa58e0c55be5e637408d77f52027990849bc8d40f1"
RELATION_REFUSALS: dict[int, str] = {
    5: "DuckDB DESCRIBE does not return the recorded table comments and key flags.",
    6: "DuckDB DESCRIBE does not return the recorded view metadata columns.",
    7: "SHOW COLUMNS reports Snowflake type descriptions and nullability.",
    8: "SHOW PRIMARY KEYS includes the source key sequence and constraint metadata.",
    9: "Object listings distinguish Snowflake table and view kinds.",
    10: "Table listings include the transient kind and recorded row count.",
    11: "View listings expose secure and materialized flags.",
    13: "The assigned column tag must be readable through SYSTEM$GET_TAG.",
    15: "The assigned table tag must be readable through SYSTEM$GET_TAG.",
    17: "The assigned view tag must be readable through SYSTEM$GET_TAG.",
    20: "Dropping the masking policy would expose 7 instead of the observed 0.",
    23: "Clearing a table metric schedule requires the Snowflake scheduling service.",
    24: "Clearing a view metric schedule requires the Snowflake scheduling service.",
}
RESTORE_RECEIPT: str = "convert/snowflake/managed_tables/receipts/experiment_restores.json"
RESTORE_DIGEST: str = "2006b46883c90d99a8c493e5868152bc69649cd6e17bff39ff4d6cc8c0a5155f"
LIFECYCLE_RECEIPT: str = "convert/snowflake/managed_tables/receipts/plan_lifecycle.json"
LIFECYCLE_DIGEST: str = "28e88993db738c37aab285d4382e1abe7ee659f3d55fd9f6178ea45fb9355d19"
LIFECYCLE_LIMITS: dict[str, str] = {
    "sf.ddl.alter-table.add-storage-lifecycle-policy": (
        "Reading a local binding requires the empty table and false policy in the same script."
    ),
    "sf.ddl.alter-table.drop-storage-lifecycle-policy": (
        "Dropping a binding requires its prior assignment in the same script."
    ),
    "sf.ddl.alter-dynamic-table.storagelifecyclepolicyaction": (
        "Reading a binding requires the downstream snapshot and false policy in the same script."
    ),
    "sf.ddl.create-table.create-table-from-archive": (
        "Snowflake returned 3005 without an archive. A populated restore is unverified."
    ),
}
STAGE_RECEIPT: str = "convert/snowflake/stages/receipts/observations.json"
STAGE_DIGEST: str = "cce1c8680745a29d1493e3fd13bac81c38ef3df937bc057a005cda88fb633fdb"
STAGE_OBSERVATIONS: dict[str, str] = {
    "convert/snowflake/stages/receipts/projections.json": (
        "1c5a9aa01281dd790203ac6ae3048e7a95b55400a528bc2e3d068c1bf66f31aa"
    ),
    "convert/snowflake/stages/receipts/transfer.json": (
        "b456536899cdea334ef00633cde80d13f1029a37afd53c0897ef96c1c8940709"
    ),
}
STAGE_REFUSALS: dict[int, str] = {
    2: "DESCRIBE returns the properties of a named file format.",
    3: "SHOW FILE FORMATS enumerates formats in the source schema.",
    5: "Enabling the directory makes staged paths queryable after refresh.",
    6: "DESCRIBE exposes stage properties including directory settings.",
    7: "SHOW STAGES includes restored objects in the source schema.",
    9: "LIST enumerates files in the internal stage, outside the local inbox.",
    10: "Refresh must expose rows.csv through the stage directory.",
    13: "The directory supplies a file URL to copy under a new name.",
    18: "The source reads the assigned stage tag as local.",
    20: "Removing the tag changes the stage tag lookup to NULL.",
    25: "Restoring a dropped stage requires its retained history.",
    26: "Clearing the retention override requires a stage recovery policy.",
}
DRIVER_RECEIPT: str = "convert/snowflake/driver_binds/receipts/observations.json"
DRIVER_DIGEST: str = "082b99389bc4ed966204728327b5b2534951166b344116c0e7395e19a7209baf"
MODEL_RECEIPT: str = "convert/snowflake/models/receipts/observations.json"
MODEL_DIGEST: str = "f2dd2dff5314a6d5e6ddc58db67e2dbc726fca1c746cd394e24379c128c32e71"
METRIC_ASSOCIATIONS: dict[int, str] = {
    14: "sf.functions.dmf-accepted-values",
    15: "sf.functions.dmf-accepted-values-percent",
    16: "sf.functions.dmf-referential-integrity-count.table",
    17: "sf.functions.dmf-referential-integrity-count.table.syntax",
    18: "sf.functions.dmf-row-count-difference",
}
REFUSED: str = "refused"
REVIEW_SCOPES: tuple[str, ...] = ("full", "sample")
TRIAL_LIMITS: dict[str, str] = {
    "sf.ddl.alter-database.disable-failover": "No peer has promotion rights to revoke.",
    "sf.ddl.alter-database.disable-replication": "No replication relationship exists to disable.",
    "sf.ddl.alter-database.enable-failover-to-accounts": "Promotion needs a second account.",
    "sf.ddl.alter-database.enable-replication-to-accounts": "Replication needs a peer account.",
    "sf.ddl.alter-database.primary": "Promotion needs a secondary database.",
    "sf.ddl.alter-database.refresh": "Refresh needs a secondary and its remote primary.",
    "sf.ddl.create-database.create-database-as-replica": "A replica needs a remote primary.",
    "sf.ddl.create-hybrid-table.table": "Trial accounts cannot create hybrid tables.",
    "sf.ddl.create-hybrid-table.table-as": "The query needs a hybrid destination table.",
    "sf.ddl.create-hybrid-table.table-like": "The copy needs a hybrid destination table.",
    "sf.ddl.create-index": "A secondary index requires a hybrid table.",
    "sf.ddl.drop-index": "Removal requires an existing hybrid table index.",
}
SOURCE_ERROR: str = "error"
WINDOW_ERROR: str = "Snowflake rejected the window calls. Refusal does not reproduce the error."
CASE_REFUSALS: dict[str, str] = {
    "sf.functions.cbrt": (
        "Rounding can change equality. Accepting cbrt_rounding does not cover DECFLOAT."
    ),
    "sf.functions.datasketches-hll-combine": (
        "An estimate cannot replace the input sketches in a union."
    ),
    "sf.functions.hll-combine.hll-combine": (
        "The source merges overlapping states rather than adding their estimates."
    ),
    "sf.functions.hll-combine.hll-combine-over": (
        "The source merges sketch states within each partition."
    ),
    "sf.functions.hll-estimate.hll-estimate-over": WINDOW_ERROR,
    "sf.functions.hll-export.hll-export-over": WINDOW_ERROR,
    "sf.functions.hll-import.hll-import-over": WINDOW_ERROR,
}
BIGQUERY: str = "bigquery"
PAIR_CONTROL: str = "pair_control"
POLICY_REPORT: str = "policy_report"
WRITER_BINARY: str = "binary_sha256"
PAIR_NOTICES: tuple[tuple[set[str], set[str]], ...] = (
    ({"correlation_range"}, {"float_raise", "float_sum_order", "zero_sign_ties"}),
    ({"float_sum_order"}, {"float_raise"}),
)
CLICKHOUSE_FLOAT: str = "Float64"
SIGNED_NAN: str = "-nan"
NAN_TEXT: str = "nan"
ROUTE_PROFILES: dict[str, str] = {
    "bigquery": "bigquery-default-v1",
    "clickhouse": "clickhouse-utc-v1",
    "databricks": "dbx-default-v1",
}
PASSED: str = "passed"
GROUPED_PATH: str = "/grouped/"
ERROR: str = "error"
REFUSAL: str = "refusal"
ALLOWED: str = "allowed"
PRECISION_ONLY: str = "values_equal_different_precision_scale"
NUMERIC_RESULT_PRECISION: str = "numeric_result_precision"
DATABRICKS: str = "databricks"
CLICKHOUSE: str = "clickhouse"
THROW_IF: str = "throwIf("
STEP_CALL: str = "sqlbabel_step"
CAST_NODE: str = "CAST"
STAR_NODE: str = "STAR"
CTE_MAP: str = "cte_map"
FIXTURE_INPUT: str = "INPUT"
OUTPUT_ALIASES: tuple[str, ...] = ("_sqlbabel_output", "_SET")
OFFSET_TIMESTAMP: str = "TIMESTAMP_TZ"
TIMESTAMP_PROBES: tuple[str, ...] = ("'2020-01-31 23:45:00 -0800'", "'2021-06-17 02:05:09 +0530'")
DECIMAL_TYPE: str = "DECIMAL"
STEP_GUARD: str = r"'[^'\\]*#([0-9a-f]{12}):[^'\\]*'"
STEPPED_GUARDS: str = "stepped_guards"
REFERENCE: str = "reference"
UNPROVED: str = "unproved"
DIRECT_ONLY: str = "direct_only"
OBSERVED: str = "observed"
CONTRACT: str = "contract"
METADATA_HASH: str = "metadata_sha256"
ROUTE_MANIFEST: str = "d5fdc219341c4bb0d744bcd6d1a7e485ad5229ce05b16955c73bf88e34fb193e"
ROUTE_EFFECTS: str = "3f0327553a3a03ca46f28a4d93a2d4e992ea1cb53950c1d86da92f3727b3a852"
EFFECT_DONE: str = "done"
BEFORE: str = "before"
AFFECTED_ROWS: str = "affected_rows"
CATALOGUE_FIELDS: dict[str, tuple[str, ...]] = {
    "comments": ("NAME", "DESCRIPTION"),
    "constraints": ("NAME", "CONSTRAINT_TYPE", "ENFORCED"),
    "file_formats": ("NAME", "FILE_FORMAT_TYPE", "FIELD_DELIMITER", "SKIP_HEADER", "COMMENT"),
    "sequences": ("NAME", "START_VALUE", "INCREMENT", "NEXT_VALUE", "ORDERED", "COMMENT"),
    "stages": ("NAME", "STAGE_TYPE", "COMMENT"),
    "tables": ("NAME", "KIND"),
}
STAGE_ROWS: str = "stage_rows"
CATALOGUE_TYPES: tuple[str, str, str] = ("TEXT", "VARCHAR", "STRING")
ROUTE_REPLAY: str = "875488a03feae1dcb40570dafceb46aca1cf79b0f6014e66ebb6a565bec5c45c"
REPLAY_ENGINES: tuple[str, str] = ("v2.0.0", "2.0.1")
CLOSED_SETUP: str = "closed_setup"
LOAD_H3: str = "SET autoinstall_known_extensions = false; LOAD h3"
FROZEN_PERCENTILE: str = "f28f371438c4ac88435dab591cd461cc9b47957ee669ee1e53538d62616ccba3"
REVIEWED_PERCENTILE: str = "f4c1d15b3802f94d3a2095589ccb74dfda0e7e98c886f9b117ecbea20c58943c"
FROZEN_JSON: str = "977ced605f361ae9fd7a768bbb0b446693388bc21edfe786a2ec808f901821e0"
REVIEWED_JSON: str = "d0bce08a3ddfcfb880f0b22270cbdbd74a8c9f3b4b3583ce9d53bcc3c764fdb3"
FROZEN_NUMERIC_RANGE: str = "4f075d25e1542f75b759568b01508b70893d818eb1e913bb690d7c8b76dbfe27"
REVIEWED_NUMERIC_RANGE: str = "1f819250b3d80e2b0f8436b7a6bfdeba25a1015303c76aea3c9b3389622a6e34"
FROZEN_SORT: str = "48c4735ad69d575cea8a2520edc01fab4cb69c2f4ce19f5112c4acfbfdbf1717"
REVIEWED_SORT: str = "f666d27dea96eef9068bd30637ec9cb495ef99570882dc39b8fb592754d722ba"
VECTOR: str = "VECTOR"
APPENDED_ARRAY: str = "appended_array"
APPEND_USE: str = "fn:ARRAY_APPEND"
APPEND_CALL: str = "ARRAY_APPEND("
TO_ARRAY_USE: str = "fn:TO_ARRAY"
TO_ARRAY_CHECK: str = "WHEN json_type(q) = 'ARRAY' THEN q ELSE CAST(to_json([q]) AS JSON)"
MAP_CHECK: str = "map_concat(maps[1], maps[2])"
MAP_BUILT: str = "ELSE map_from_entries(pairs) END)[1]"
INTEGER_MAP: str = " AS MAP(VARCHAR, DECIMAL(38,0))"
RAISED: str = "raised"
WRAPPED_COLUMN: str = (
    r"CAST\(sqlbabel\.variant_json_text_v2\('#([a-f0-9]{12})', \"(\w+)\"\) AS JSON\) AS \"\2\""
)
FRACTIONAL_TYPE: str = r"DOUBLE|FLOAT|REAL|DECIMAL\(\d+,[1-9]"
MAP_OUTPUT: str = "VARIANT"
BOOLEAN: str = "BOOLEAN"
MAP_TYPES: tuple[str, str, str] = (MAP_OUTPUT, "JSON", "STRING")
OBJECT_OUTPUT: str = "OBJECT"
OBJECT_TYPES: tuple[str, str, str] = (OBJECT_OUTPUT, "JSON", "STRING")
JSON_EXPONENT_CALL: str = 'sqlbabel.json_exponent_v1("INPUT"."A")'
DECIMAL_QUOTIENT: str = "sqlbabel.decimal_quotient_v2("
JSON_INPUT: str = 'WITH "INPUT" AS ('
JSON_OBJECT_CALL: str = "json_object("
JSON_TEXT_CALL: str = "sqlbabel.variant_text_v2("
ARRAY_TEXT_OUTPUT: str = "CASE WHEN SUBSTRING(`INPUT`.`V`, 1, 1) = '[' THEN `INPUT`.`V` END"
JSON_ORDER: str = ' FROM "INPUT" ORDER BY "INPUT"."ORDINAL" ASC NULLS LAST'
JSON_OBJECT_CAST: str = "Failed to cast variant value to OBJECT"
JSON_TYPE_CALL: str = "json_type("
SLICE_CALL: str = "list_slice(e, "
SLICE_FILTER: str = "(e, i) -> i >= "
REMOVE_AT_CALL: str = "lambda item, i: i - 1 <> CASE WHEN q['p'] < 0"
REMOVE_AT_FILTER: str = "(e, i) -> i <> CASE WHEN "
SQL_SEPARATOR: str = ";"
FLOAT_VECTOR: str = "ARRAY<FLOAT>"
INT_VECTOR: str = "ARRAY<INT>"
VECTOR_NORM: str = "SQRT(AGGREGATE("
UNION_CHECK: str = "ARRAY_UNION_AGG needs arrays"
UNION_VALUES: str = "COLLECT_LIST("
UNIQUE_VALUES: str = "COLLECT_SET("
SORTED_OUTPUT: str = "TO_JSON(ARRAY_SORT("
ZIP_INPUT: str = "lambda inputs:"
ZIP_CALL: str = "ARRAYS_ZIP("
ENTRY_FIELDS: tuple[str, str] = ("key", "value")
NORM_CHECK: str = "VECTOR_NORMALIZE requires a nonzero norm"
VECTOR_LENGTH: str = "json_array_length(a) = 3 AND"
VECTOR_CHECK: str = "VECTOR requires the declared number"
ARRAY_ELEMENT: str = "X"
ARRAY_INPUTS: tuple[str, ...] = ("A", "B", "C")
MAX_VARIANCE_ROWS: int = 1000
VARIANCE_SUMS: int = 2
VARIANCE_INPUT: str = 'CASE WHEN "INPUT"."X" IS NULL THEN NULL'
FOLD_GUARD: str = "case_folding#"
GEOMETRY_GUARD: str = "sqlbabel:100256#"
WKB_PARSE_CODE: str = "100254"
SQL_QUOTES: str = "'\""
SQL_OPENERS: str = "(["
SQL_CLOSERS: str = ")]"
SQL_COMMA: str = ","
SQL_NULL: str = "NULL"
SQL_SELECT: str = "SELECT"
CASE_OPEN: str = "CASE"
CASE_CLOSE: str = "END"
CASE_ELSE: str = "ELSE"
CASE_RESULTS: tuple[str, ...] = ("THEN", CASE_ELSE)
IF_ARITY: int = 3
LAMBDA_ARITY: int = 2
FIDELITY_RAISES: int = 2
RAISED_NULL: str = r"""CAST\(CAST\('[^']*' AS INTEGER\) AS "NULL"\)"""
H3_CELL_LISTS: tuple[str, ...] = (
    "h3_polygon_wkt_to_cells",
    "h3_polygon_wkt_to_cells_experimental",
    "h3_grid_disk",
    "h3_compact_cells",
    "h3_uncompact_cells",
)
WEEKDAYS: tuple[str, ...] = ("mo", "tu", "we", "th", "fr", "sa", "su")
WEEKDAY_SITE: str = (
    r"w := lower\(left\(ltrim\('([A-Za-z ]*)'\), 2\)\)\)\], lambda (\w+): CASE WHEN \2\['d'\] "
    r"IS NULL OR \2\['w'\] IS NULL THEN NULL ELSE \2\['d'\] [+-] CAST\(1 \+ \(\(6 [+-] \(coalesce\("
    r"list_position\(\['mo','tu','we','th','fr','sa','su'\], \2\['w'\]\), CAST\(CAST\("
    r"'sqlbabel:100059#([a-f0-9]{12}): Weekday is not recognized'"
)
RADIUS_SITE: str = (
    r",(?:[0-9]+|CAST\([0-9]+ AS DECIMAL\([0-9]{1,2},0\)\))\]\],lambda (\w+): CASE WHEN "
    r"\1\[1\] IS NULL OR \1\[2\] IS NULL THEN NULL WHEN \1\[2\] <0 THEN CAST\(CAST\("
    r"'sqlbabel:100412#([a-f0-9]{12}): Negative H3 radius'"
)
MEMBERSHIP_GUARD: str = (
    r"\)\], lambda p: \(CASE WHEN p\['a'\] IS NULL OR p\['v'\] IS NULL THEN NULL "
    r"WHEN json_type\(p\['a'\]\) <> 'ARRAY' THEN CAST\(CAST\(CAST\('json_fidelity#([a-f0-9]{12}): "
    r"ARRAY_CONTAINS of a value other than an array' AS INTEGER\) AS \"NULL\"\) AS BOOLEAN\) "
    r"WHEN json_type\(p\['v'\]\) IN \('OBJECT', 'ARRAY', 'DOUBLE'\) OR "
    r"list_bool_or\(list_transform\(json_extract\(p\['a'\], '\$\[\*\]'\), lambda e: "
    r"json_type\(e\) = 'DOUBLE' AND NOT regexp_full_match\(CAST\(e AS VARCHAR\), "
    r"'-\?\[0-9\]\+\\\.\[0-9\]\*\[1-9\]'\)\)\) THEN CAST\(CAST\(CAST\('json_fidelity#\1: "
    r"ARRAY_CONTAINS comparing decimal or nested values' AS INTEGER\)"
)
CHECKED_MEMBER: str = (
    r"sqlbabel\.json_checked_v7\('#([a-f0-9]{12})', CAST\(CAST\(\"INPUT\"\.\"(\w+)\" AS VARCHAR\) "
    r"AS VARCHAR\), false, CAST\(\[\] AS VARCHAR\[\]\), \['\$'\]\)"
)
JSON_INTEGERS: range = range(-(2**63), 2**64)
MAP_INSERT_ARGS: int = 3
LITERAL_KEY: str = r"'([A-Za-z0-9]+)'"
LITERAL_WHOLE_KEY: str = (
    r"CAST\((?:CAST\((-?\d+) AS DECIMAL\(\d+,0\)\)|'(-?\d+)') AS DECIMAL\(38,0\)\)"
)
EXACT_DOUBLE_LIMIT: int = 2**53
TEXT_KEYS: str = "VARCHAR"
SORTED_KEYS_HEAD: str = "list_transform([CAST(list_transform([to_json(MAP_KEYS("
SORTED_KEYS_END: str = "END)[1] END))[1]"
CHECKED_MAP_TEXT: str = (
    r"list_transform\(\[list_filter\(\[(.*)\], lambda pair: pair\[1\] IS NOT NULL\)\], "
    r"lambda pairs: CASE WHEN list_unique\(list_transform\(pairs, lambda pair: pair\[1\]\)\) "
    r"< len\(pairs\) THEN CAST\(CAST\(CAST\('sqlbabel:100103#[a-f0-9]{12}: Duplicate field key' "
    r"AS INTEGER\) AS \"NULL\"\) AS MAP\((VARCHAR|DECIMAL\(38,0\)), "
    r"(?:VARCHAR|DECIMAL\(38,0\))\)\) ELSE map_from_entries\(pairs\) END\)\[1\]"
)
SORTED_KEYS_TAIL: str = (
    "))], lambda j: (CASE WHEN j IS NULL OR json_type(j) = 'NULL' THEN NULL WHEN "
    "json_type(j) <> 'ARRAY' THEN CAST(json_array(j) AS JSON) ELSE j END))[1] AS JSON)], "
    "lambda q: (CASE WHEN q IS NULL THEN NULL WHEN json_type(q) <> 'ARRAY' THEN "
    "CAST(CAST(CAST('sqlbabel:100098#?: argument is not an array' AS INTEGER) AS \"NULL\") "
    "AS JSON) ELSE list_transform([list_transform(json_extract(q, '$[*]'), lambda e: "
    "struct_pack(r := CASE json_type(e) WHEN 'BOOLEAN' THEN 0 WHEN 'UBIGINT' THEN 1 WHEN "
    "'BIGINT' THEN 1 WHEN 'DOUBLE' THEN 1 WHEN 'VARCHAR' THEN 2 WHEN 'OBJECT' THEN 3 "
    "WHEN 'ARRAY' THEN 4 WHEN 'NULL' THEN 5 END, b := CASE WHEN json_type(e) = 'BOOLEAN' "
    "THEN CAST(e AS BOOLEAN) END, n := CASE WHEN json_type(e) IN ('UBIGINT', 'BIGINT', "
    "'DOUBLE') THEN CAST(e AS DOUBLE) END, s := CASE WHEN json_type(e) = 'VARCHAR' THEN "
    "json_extract_string(e, '$') END, t := CAST(e AS VARCHAR)))], lambda k: CASE WHEN "
    "len(list_distinct(list_transform(list_filter(k, lambda x: x['r'] = 3), lambda x: "
    "x['t']))) > 1 OR len(list_distinct(list_transform(list_filter(k, lambda x: x['r'] = "
    "4), lambda x: x['t']))) > 1 OR len(list_distinct(list_transform(list_filter(k, "
    "lambda x: x['n'] IS NOT NULL), lambda x: x['n']))) <> "
    "len(list_distinct(list_transform(list_filter(k, lambda x: x['n'] IS NOT NULL), "
    "lambda x: x['t']))) THEN CAST(CAST(CAST('array_sort_order#?: ARRAY_SORT of objects, "
    'arrays or numbers whose order no recording shows\' AS INTEGER) AS "NULL") AS JSON) '
    "ELSE CAST(to_json(list_transform(list_sort(k), lambda x: CAST(x['t'] AS JSON))) AS "
    "JSON) END)[1] END))[1]"
)
MAP_ENTRY_FIELDS: int = 2
LIST_TRANSFORM: str = "list_transform"
FIRST_ITEM: str = "[1]"
SET_FLAG: str = "true"
UNION_ROWS: str = " UNION ALL "
INSERT_BODY: str = "], lambda entry: CASE WHEN entry[2] IS NULL THEN NULL "
MAP_INSERT_SITE: str = (
    r"list_transform\(\[\((?=.*?\)\], lambda entry: CASE WHEN entry\[2\] IS NULL THEN NULL "
    r"WHEN entry\[3\] IS NULL THEN CAST\(CAST\(CAST\("
    r"'sqlbabel:220002#([a-f0-9]{12}): NULL value in non-nullable map' AS INTEGER\) "
    r"AS \"NULL\"\) AS MAP\(VARCHAR, DECIMAL\(38,0\)\)\) WHEN NOT (true|false) AND "
    r"map_contains\(entry\[1\], entry\[2\]\) THEN CAST\(CAST\(CAST\("
    r"'sqlbabel:100103#([a-f0-9]{12}): )"
)
BASE64_LITERAL_SITE: str = (
    r"list_transform\(\['((?:[^'\\]|'')*)'\], lambda src: CASE WHEN src IS NOT NULL THEN coalesce\("
    r"list_transform\(\[replace\(src, chr\(10\), ''\)\], lambda base64_text: CASE WHEN "
    r"regexp_full_match\(base64_text, '([^']*)'\) THEN hex\(from_base64\(base64_text\)\) END\)"
    r"\[1\], CAST\(CAST\(CAST\('sqlbabel:100114#([a-f0-9]{12}): "
)
ADDRESS_HEAD: str = "list_transform([row(lower("
ADDRESS_ROW: str = (
    r"""\[row\(lower\((?:'((?:[^'\\]|'')*)'|"INPUT"\."(\w+)")\), """
    r"""(?:([0-9]+)|"INPUT"\."(\w+)")\)\]"""
)
ADDRESS_PATTERN: str = r"((?:[^'\\]|\\\.)*)"
ADDRESS_CASE: str = (
    r"CASE WHEN s IS NULL OR p\[2\] IS NULL THEN NULL WHEN regexp_full_match\(s, '"
    + ADDRESS_PATTERN
    + r"'\) THEN "
)
ADDRESS_SIX: str = (
    r"list_transform\(\[regexp_replace\(s, ':"
    + ADDRESS_PATTERN
    + r"\$', ':0:0'\)\], lambda h: (?P<case>CASE WHEN regexp_full_match\(h, '"
    + ADDRESS_PATTERN
    + r"'\) OR \(regexp_full_match\(h,'"
    + ADDRESS_PATTERN
    + r"'\) AND len\(regexp_extract_all\(h,'\[0-9a-f\]\+'\)\) < 8\) THEN .*)\)\[1\]"
)
ADDRESS_PREFIX: str = (
    r"WHEN p\[2\] NOT BETWEEN 0 AND ([0-9]+) THEN CAST\(CAST\("
    r"""'sqlbabel:937#([a-f0-9]{12}): Invalid IPADDRESS_TRUNC prefix' AS INTEGER\) AS "NULL"\)"""
)
ADDRESS_RAISE: str = (
    r"""CAST\(CAST\('sqlbabel:260026#([a-f0-9]{12}): Invalid IPADDRESS' AS INTEGER\) AS "NULL"\)"""
)
ADDRESS_GROUPS: int = 8
ADDRESS_ARMS: int = 3
ADDRESS_BINDING: str = "lambda p: "
ADDRESS_TEXT: str = "lambda s: "
ADDRESS_ITEM: str = "[p[1]]"
ADDRESS_PRINTABLE: str = r"[ -~]*"
ADDRESS_ROWS: str = " UNION ALL SELECT "
IPV4: int = 4
IPV6: int = 6
UNSET_FLAG_SITE: str = (
    r"WHEN NOT true AND ((?:(?!\bWHEN\b|\bTHEN\b).)*?) THEN CAST\(CAST\(CAST\("
    r"'sqlbabel:\d+#([a-f0-9]{12}):"
)
LITERAL_MAP: str = (
    r"list_filter\(\[([^\[\]]*)\], lambda pair: pair\[1\] IS NOT NULL\)\], lambda pairs: CASE WHEN "
    r"list_unique\(list_transform\(pairs, lambda pair: pair\[1\]\)\) < len\(pairs\) THEN "
    r"CAST\(CAST\(CAST\('sqlbabel:100103#([a-f0-9]{12}): Duplicate field key'"
)
BINARY_SHAPE_INPUT: str = 'hex("INPUT"."B")'
TEXT_SHAPE_INPUT: str = 'upper("INPUT"."V")'
FOLD_COMPARISON: str = " LIKE "
FOLD_INPUT: str = r"(?:'[\x20-\x26\x28-\x7e\n\xc0-\xde\xe0-\xff]*'|CAST\(NULL AS VARCHAR\))"
VARIANCE_GUARD: str = "float_sum_order#"
VARIANCE_SQUARES: str = "SUM(CAST(`X` AS DOUBLE) * CAST(`X` AS DOUBLE))"
CLOSED_TEXT_ELSE: str = "ELSE CAST(RAISE_ERROR('a text outside the closed input') AS "
CHECK_JSON_SITE: str = (
    r"list_transform\(\[(?:\"INPUT\"\.\"\w+\"|sqlbabel\.variant_text_v2\('#([a-f0-9]{12})', "
    r"to_json\(\"INPUT\"\.\"\w+\"\)\))\], lambda src: CASE\s+WHEN src IS NULL OR "
    r"regexp_full_match\(src, '\\s\*'\) THEN NULL\s+WHEN regexp_full_match\(src, "
    r"'\\s\*\\\[\(\\s\*-\?\[0-9\]\+\\s\*,\)\+\\s\*\\\]\\s\*'\) THEN NULL\s+WHEN "
    r"regexp_full_match\(src, '\\s\*\\\{\\s\*\"\[\^\"\\\\\]\*\"\\s\*:\\s\*\\\}\\s\*'\) "
    r"THEN TRUE\s+WHEN sqlbabel\.json_checked_v7\('#([a-f0-9]{12})', CAST\(src AS VARCHAR\), "
    r"true, CAST\(\[\] AS VARCHAR\[\]\), \['\$'\]\) IS NULL THEN TRUE END\)\[1\]"
)
PARSE_LAMBDAS: tuple[str, ...] = ("number_trimmed", "float_trimmed")
PARSE_INPUT: str = r"list_transform\(\[trim\((.*?), \(' ' \|\| chr\(9\)"
LITERAL_TEXT: str = r"'(?:[^']|'')*'"
THOUSANDS_DIVISION: str = (
    r"CASE WHEN CAST\(CAST\(1000 AS DECIMAL\(4,0\)\) AS DOUBLE\) = 0 THEN "
    r"CAST\(CAST\('sqlbabel:100051#([a-f0-9]{12}): Division by zero' AS INTEGER\)"
)
TWO_POINTS: str = (
    r"CASE WHEN len\(p\)<>1 OR len\(q\)<>1 THEN "
    r"CAST\(CAST\('sqlbabel:100344#([a-f0-9]{12}): Expected two points' AS INTEGER\)"
)
NULL_NUMBER_COLUMN: str = r', CAST\(NULL AS DECIMAL\(\d+,0\)\) AS "[A-Z]\w*"$'
CONSTANT_NUMBER: str = r"SELECT CAST\('-?\d+(?:\.\d+)?' AS DECIMAL\(\d+,\d+\)\) AS `\w+`"
MAX_ZIP_FIELDS: int = 9
VECTOR_BOUND: int = 65536
VECTOR_WIDTH: int = 3
CLOCK: str = "clock"
CHANGES: str = "changes"
CANDIDATE: str = "candidate"
TAG_READ: str = "sf.functions.system-get-tag"
EMPTY: str = "empty"
REJECTION: str = "rejection"
BAG: str = "Bag"
ORDERED: str = "Ordered"
FIXED: str = "FIXED"
NUMERIC: str = "NUMERIC"
BIGQUERY_NUMERIC: tuple[int, int] = (38, 9)
SHAPE_ONLY: str = "shape_only"
MATCHING_ERROR: str = "matching_error"
ERROR_STATES: tuple[str, ...] = ("22012", "22003", "22018")
RAISED_ERROR: str = (
    r"(?:\[USER_RAISED_EXCEPTION\] )?(sqlbabel:[0-9]+#[a-f0-9]{12}: [^\n]*?)"
    r"(?: SQLSTATE: P0001)?(?:\n|$)"
)
CLICKHOUSE_RAISED: str = (
    r"Code: 395\. DB::Exception: (sqlbabel:[0-9]+#[a-f0-9]{12}: [^\n:]*): while executing "
    r"'.*'\. \(FUNCTION_THROW_IF_VALUE_IS_NON_ZERO\) \(version [0-9.]+ \(official build\)\)"
)
BIGQUERY_ERRORS: tuple[tuple[str, str], ...] = (
    (r"division by zero: ", "22012"),
    (r"numeric overflow casting to ", "22003"),
    (r"Integer Overflow casting to ", "22003"),
    (r"double overflow: ", "22003"),
    (r"Floating point overflow in function: ", "22003"),
    (r"Bad (?:int64|double|numeric|bignumeric) value: ", "22018"),
)
DUCKDB_RAISED: str = (
    r"Conversion Error: Could not convert string '(sqlbabel:[0-9]+#[a-f0-9]{12}: [^\n]*?)' to "
)
DUCKDB_ERRORS: tuple[tuple[str, str], ...] = (
    (r"Invalid Input Error: Division by zero in expression ", "22012"),
    (r"Conversion Error: Casting value .* failed: value is out of range", "22003"),
    (
        r"Conversion Error: Type \S+ with value .* can't be cast because the value is out of range",
        "22003",
    ),
    (r"Out of Range Error: Overflow in ", "22003"),
    (r"Conversion Error: Could not convert string '.*' to ", "22018"),
)
ALLOW: str = "allow"
LOUD: str = "loud"
UTC_ASSUMPTION: str = "session_timezone_utc"
UTC_PROFILE: str = "utc-v1"
UTC: str = "UTC"
CURRENT_TIME: str = "current_time"
CASE_MAPPING: str = "case_mapping"
ALLOW_OPTION: str = "the allow option"
SQL: str = "sql"
REAL: str = "REAL"
BINARY: str = "BINARY"
ARRAY: str = "ARRAY"
DATABRICKS_ARRAY: tuple[str, str, str] = (ARRAY, "JSON", "STRING")
SOURCE_CONTEXT: str = "source_context"
SUPPLEMENT: str = "supplement"
TIME_TYPE: str = "TIME"
DATE_TYPE: str = "DATE"
CLICKHOUSE_DATE: str = "Date32"
CLOCK_INPUTS: tuple[str, str] = (TIME_TYPE, "TIME_NS")
CLOCK_OUTPUTS: set[tuple[str, str]] = {
    (BIGQUERY, "TIME"),
    (CLICKHOUSE, "Time64(6)"),
    (DATABRICKS, "TIME(6)"),
}
EXACT_TYPES: set[tuple[str, str, str]] = {
    ("REAL", "DOUBLE", "DOUBLE"),
    ("BINARY", "BLOB", "BINARY"),
    ("REAL", "DOUBLE", "FLOAT64"),
    ("BINARY", "BLOB", "BYTES"),
    ("TEXT", "VARCHAR", "STRING"),
    ("BOOLEAN", "BOOLEAN", "BOOLEAN"),
    ("BOOLEAN", "BOOLEAN", "BOOL"),
    ("DATE", "DATE", "DATE"),
    ("REAL", "DOUBLE", "Float64"),
    ("TEXT", "VARCHAR", "String"),
    ("BOOLEAN", "BOOLEAN", "Bool"),
    ("DATE", "DATE", "Date32"),
}
ROUTE_SAMPLE: dict[str, tuple[str, ...]] = {
    "decimal": (
        "comparison/numbers.toml#equal_across_scales",
        "comparison/predicates_batch2.toml#between_float_decimals",
        "conversion/to_float.toml#decimal_to_double",
    ),
    "null": (
        "comparison/null_safe.toml#distinct_from_text",
        "conditional/nvl.toml#ifnull_text",
        "generated/variant_typed/typed_values.toml#typed_decimal_object_typeof",
    ),
    "window": (
        "aggregate/aggregates_batch2.toml#booland_agg_window",
        "generated/hazards/min_max_float__window.toml#node_window_function_1_window_duplicates",
        "generated/hazards/sum_float__window.toml#node_window_function_1_0_float_large_integers",
    ),
    "timestamp": (
        "comparison/temporal_text_comparisons.toml#date_against_clock_text",
        "conversion/to_date.toml#timestamp_to_date",
        "generated/hazards/between__comparison.toml#node_between_5_0_timestamp_tz_hazards",
    ),
    "try": (
        "translation/functions/try-hex-decode-binary.toml#t002_invalid",
        "translation/functions/variance.variance.toml#t011_float_large_mean",
        "translation/functions/variance.variance.toml#t003_varchar",
    ),
    "group": (
        "aggregate/aggregates_batch2.toml#booland_agg_grouped",
        "translation/functions/covar-pop.covar-pop.toml#t007_decimal",
        "translation/functions/covar-samp.covar-samp.toml#t007_decimal",
    ),
}
