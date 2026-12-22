//! Paths and names of the result-matching measure's files.

/// The ClickHouse writer shares DuckDB inputs, with its own observations and strict baseline.
pub const CLICKHOUSE_TARGET: &str = "clickhouse";
/// The second DuckDB recording target keeps its own baseline and limits.
pub const DATABRICKS_TARGET: &str = "databricks";
/// The statements file format `sqlbabel verify` writes.
pub const STATEMENTS_FORMAT: &str = "sqlbabel-translation-statements/1";
/// The baseline's format name.
pub const BASELINE_FORMAT: &str = "sqlbabel-translation-results/1";
/// How statement constructs other than function calls link to forms, in the translation directory.
pub const LINKS_FILE: &str = "form-links.toml";
/// Forms DuckDB has no meaningful equivalent for, with their reasons.
pub const NOT_TRANSLATABLE_FILE: &str = "not-translatable.toml";
/// Forms documented to raise, in the translation directory.
pub const RAISING_FORMS_FILE: &str = "raising-forms.toml";
/// The type families of the first argument of function forms that share a name, in the translation directory; optional.
pub const ARGUMENT_TYPES_FILE: &str = "argument-types.toml";
/// The citations whose case reaches no form of its obligation yet, each counted unmet, in the translation directory; optional, and may only shrink.
pub const UNREACHED_CITATIONS_FILE: &str = "unreached-citations.toml";
/// The cases whose parsed calls fit none of their own form's argument counts, each as its form and case, in the translation directory; optional, written by `results --write-unfitted` and checked against the measure.
pub const UNFITTED_CASES_FILE: &str = "unfitted-cases.toml";
/// The comment `results --write-unfitted` heads `unfitted-cases.toml` with.
pub const UNFITTED_HEADER: &str = "# Cases whose parsed calls fit none of their own form's argument counts, as `syntax-coverage\n# results` finds them. Re-record with `results --write-unfitted`; the measure fails on any other\n# list. A generator gives these cases no citation.\n";
/// The link sign-offs left unsigned for now, each with its reason and the work that removes it, in the translation directory; optional, and may only shrink.
pub const UNSIGNED_SIGNOFFS_FILE: &str = "unsigned-signoffs.toml";
/// Recorded statements whose case moved to another key with the same content, each read by the results diff as one statement, in the translation directory; optional.
pub const MOVED_STATEMENTS_FILE: &str = "moved-statements.toml";
/// Recorded statement keys withdrawn for good, each with a reason a reviewer signs off; the results diff excuses dropping a signed one and refuses any statement reusing it; optional.
pub const RETIRED_STATEMENTS_FILE: &str = "retired-statements.toml";
/// The sign-off subject prefix of a retired statement, before its key.
pub const RETIRED_STATEMENT_SUBJECT: &str = "retired-statement:";
/// Forms whose state at the base was an over-credit, each moving to a fail-closed state at the head, with a reason a reviewer signs off; optional and interim, until the baseline records which statements credit each form.
pub const CORRECTED_FORMS_FILE: &str = "corrected-forms.toml";
/// The sign-off subject prefix of a raising form, before its form id: an entry of `raising-forms.toml` takes effect only signed off.
pub const RAISING_FORM_SUBJECT: &str = "raising-form:";
/// The sign-off subject prefix of a corrected form, before its form id.
pub const CORRECTED_FORM_SUBJECT: &str = "corrected-form:";
/// A measure rule's change, each entry naming the SHA-256s of the baselines before and after it and how many obligations and forms it moves, with a reason a reviewer signs off; optional.
pub const RULE_CHANGES_FILE: &str = "rule-changes.toml";
/// The sign-off subject prefix of a rule change, before its id.
pub const RULE_CHANGE_SUBJECT: &str = "rule-change:";
/// The reviewers' sign-offs of the links and the list.
pub const RESULTS_REVIEW_FILE: &str = "reviews/results.toml";
/// The committed outcomes the gate compares with.
pub const BASELINE_FILE: &str = "results-baseline.json";
/// The sign-off subject of `form-links.toml`.
pub const FORM_LINKS_SUBJECT: &str = "form-links";
/// The sign-off subject of the function-name index.
pub const FUNCTION_LINKS_SUBJECT: &str = "function-links";
/// The subjects a sign-off of the links binds: a missing or stale one fails the measure unless `unsigned-signoffs.toml` lists it.
pub const LINK_SUBJECTS: [&str; 2] = [FORM_LINKS_SUBJECT, FUNCTION_LINKS_SUBJECT];
/// The sign-off subject prefix of a not-translatable group.
pub const NOT_TRANSLATABLE_SUBJECT: &str = "not-translatable:";
/// Statements whose declared divergence raises where the source engine returned rows, each group with its reason; optional.
pub const DECLARED_REFUSALS_FILE: &str = "declared-refusals.toml";
/// Where an effect receipt's statement outcome names the SHA-256 of the rows it returned, in their file `<hash>.s<index>.arrow`.
pub const RETURNED_ARROW_POINTER: &str = "/returned/arrow_sha256";
/// The sign-off subject prefix of a declared-refusal group.
pub const DECLARED_REFUSAL_SUBJECT: &str = "declared-refusal:";
/// The sign-off subject prefix of a declared convert-refusal group.
pub const DECLARED_CONVERT_REFUSAL_SUBJECT: &str = "declared-convert-refusal:";
/// What starts the text a declared convert-refusal group's sign-off binds, so it never equals a divergence group's.
pub const CONVERT_REFUSAL_HASH_PREFIX: &str = "convert-refusal:";
/// The code prefix `sqlbabel verify` gives a statement whose declared divergence raised.
pub const DIVERGENCE_CODE_PREFIX: &str = "divergence:";
/// The construct key prefix of a function call.
pub const FUNCTION_PREFIX: &str = "fn:";
/// The grouping clause does not choose the signedness of an aggregate's output.
pub const GROUP_BY: &str = "clause:group_by";
/// The SQLSTATE of PostgreSQL's no-matching-function error, the only one a `[[no_overload]]` group may name.
pub const NO_OVERLOAD_SQLSTATE: &str = "42883";
/// The prefix of a cast target's key; a link holding one, and type keys alone, names a type's forms.
pub const CAST_PREFIX: &str = "cast:";
/// The type family a recorded call gives a bare NULL argument, which takes its type from the others.
pub const NULL_FAMILY: &str = "NULL";
/// The catalogue family of functions, whose call forms link by name.
pub const FUNCTIONS_FAMILY: &str = "functions";
/// Statement references listed per worklist entry.
pub const WORK_EXAMPLES: usize = 3;
/// Worklist entries printed as text; the JSON report holds them all.
pub const WORK_PRINTED: usize = 25;
/// Problems of one kind printed before the rest are counted.
pub const PROBLEMS_PRINTED: usize = 40;
/// Families whose forms a query-result receipt can measure, in the capture queue's order.
pub const QUERY_FAMILIES: [&str; 3] = ["functions", "expressions", "query"];
/// The key prefix of a plain function call, beside its `fn:` construct.
pub const CALL: &str = "call:";
/// The key prefix of a function call over a window.
pub const CALL_OVER: &str = "call_over:";
/// The key prefix of a function call with named arguments.
pub const CALL_NAMED: &str = "call_named:";
/// The key prefix of a function called without parentheses.
pub const CALL_BARE: &str = "call_bare:";
/// The key prefix of an aggregate call followed by `WITHIN GROUP`.
pub const CALL_WITHIN_GROUP: &str = "call_within_group:";
/// The key prefix of an aggregate call with `ORDER BY` among its arguments.
pub const CALL_ORDERED: &str = "call_ordered:";
/// The key prefix of a call with `SIMILAR` between its arguments.
pub const CALL_SIMILAR: &str = "call_similar:";
/// The key prefix of a call pairing keys with values by `VALUE` or `:`.
pub const CALL_KEY_VALUE: &str = "call_key_value:";
/// The call shape of a form whose named arguments are all optional: a plain call fits it, and so does one with named arguments. No statement key has it.
pub const CALL_OPTIONALLY_NAMED: &str = "call_optionally_named:";
/// Every call-shape prefix; these keys qualify a function's construct and link nothing alone.
pub const CALL_PREFIXES: [&str; 8] = [
    CALL,
    CALL_OVER,
    CALL_NAMED,
    CALL_BARE,
    CALL_WITHIN_GROUP,
    CALL_ORDERED,
    CALL_SIMILAR,
    CALL_KEY_VALUE,
];
/// The subfamilies of function form ids, as in `pg.functions.window.rank`, whose forms are window functions: their calls need `OVER`.
pub const WINDOW_SUBFAMILIES: [&str; 2] = ["window", "window-functions"];
/// The dot-separated parts of a function form id beyond its subfamily start at this count, as `pg.functions.window.rank` has four.
pub const SUBFAMILY_PARTS: usize = 3;
/// The refused construct of a refusal that names no construct: the whole statement.
pub const STATEMENT_REFUSAL: &str = "statement";
/// The directory of per-family obligation files, in the translation directory.
pub const OBLIGATIONS_DIR: &str = "obligations";
/// The prefix of every case an obligation cites, before the statement's reference.
pub const OBLIGATION_CASES_PREFIX: &str = "cases/";
/// The directory under the evidence cases holding translation cases.
pub const TRANSLATION_CASES: &str = "translation/";
/// Path parts a cited case may not have, besides an empty one: they could leave the cases root.
pub const RELATIVE_PATH_PARTS: [&str; 2] = [".", ".."];
/// The boundary kinds a boundary obligation may name.
pub const BOUNDARY_SUBKINDS: [&str; 7] = [
    "overflow",
    "magnitude",
    "rounding_scale",
    "empty_string",
    "negative",
    "timezone_dst",
    "leap_day",
];
/// Withdrawn obligation ids, in the translation directory.
pub const RETIRED_OBLIGATIONS_FILE: &str = "retired-obligations.toml";
/// The extension of each `<family>` obligation file.
pub const OBLIGATION_FILE_EXTENSION: &str = "toml";
/// Beside a suite's cases, its microsecond re-recordings, recorded twice, bound as receipts.
pub const MICROSECOND_RECEIPT_DIRS: [&str; 2] = ["microseconds/results", "microseconds/repeats"];
/// Beside a suite's cases, its recorded results, where each effect case's receipt is `<hash>.effect.json`.
pub const EFFECT_RESULTS_DIR: &str = "results";
/// The phases a probe is read in, which name its Arrow files `<hash>.p<index>.<phase>.arrow`.
pub const PROBE_PHASES: [&str; 2] = ["before", "after"];
/// The declared divergences whose raise shows a result depends on a row order the source engine leaves unspecified: an aggregate's order of rows, and a float accumulation's order of addition.
pub const ROW_ORDER_DIVERGENCES: [&str; 2] = ["aggregate_row_order", "float_sum_order"];

/// The keys of a policy divergence that let a DOUBLE result differ within ULPs.
pub const TOLERANCE_KEYS: [&str; 2] = ["float64_ulps", "float64_family_ulps"];
/// The file of signed-off groups of forms whose cases may all repeat one value across their argument columns.
pub const DISTINCT_EXEMPTIONS_FILE: &str = "distinct-argument-exemptions.toml";
/// The sign-off subject prefix of a distinct-argument exemption group.
pub const DISTINCT_EXEMPTION_SUBJECT: &str = "distinct-arguments:";
/// The suffix of the unmet requirement a form an estimate reaches carries until a recorded estimate differs within its bound.
pub const ESTIMATE_DIFFERS_SUFFIX: &str = ".estimate-differs";
/// The suffix of the unmet requirement a form without a distinct-argument case carries.
pub const DISTINCT_ARGUMENTS_SUFFIX: &str = ".distinct-arguments";
/// A case needs this many input columns before its rows can pass two different arguments.
pub const DISTINCT_COLUMNS: usize = 2;
/// The cell text of a NULL input value, compared without case.
pub const NULL_CELL: &str = "NULL";
/// How a cell casting its value starts, the keyword before its type, and the suffix naming a cell's type; the value compares without them.
pub const CAST_OPEN: &str = "CAST(";
pub const CAST_KEYWORD: &str = " AS ";
pub const TYPE_SUFFIX: &str = "::";
/// The characters besides letters and digits a type name after `::` may hold, as in `DECIMAL(10, 2)`.
pub const TYPE_NAME_PUNCTUATION: &str = " _(),";
