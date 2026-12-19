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
    46: "Schema tags require Snowflake tag metadata and lookup.",
    48: "DuckDB has no corresponding schema tag association to remove.",
    50: "Database tags require Snowflake tag metadata and lookup.",
    52: "DuckDB has no corresponding database tag association to remove.",
}

MANAGED_RECEIPT: str = "convert/snowflake/managed_tables/receipts/observations.json"
MANAGED_DIGEST: str = "218f0fb27e639b9aa2b3e8c0b4365b87fa9eaff8b75f834348203efdc044c1cd"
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
    14: "Macro comments do not implement Snowflake governance tags.",
    16: "Removing a comment would not remove the named tag assignment.",
    30: "JavaScript table function creation succeeded, but the read failed at step 31 "
    "(1044, 42P13). No table rows verified. Scalar multiplication is separate.",
    41: "DuckDB does not provide the same ordered sequence description.",
    42: "The listing exposes the next value and ordering without advancing the sequence.",
}
