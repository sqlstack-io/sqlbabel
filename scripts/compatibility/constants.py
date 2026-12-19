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
