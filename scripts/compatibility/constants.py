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
UNMEASURED: str = "unmeasured"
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
